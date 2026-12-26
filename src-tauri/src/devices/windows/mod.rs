// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Windows device detection using native Win32 APIs

mod disk;
mod emmc;
mod system;
mod volumes;

pub(crate) use disk::{disk_number_of, opened_disk_is_write_protected};
pub(crate) use volumes::volume_extents;

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Ioctl::{
    RemovableMedia, DISK_GEOMETRY, DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use disk::{
    format_hotplug_flags, query_device_properties, query_disk_writability, query_hotplug_flags,
    to_utf16, try_open_device, DeviceDescriptor,
};
use emmc::is_emmc;
use system::windows_disk_numbers;
use volumes::get_drive_letters_for_disk;

use super::types::{
    classify_windows_disk, is_write_protected, parse_disk_geometry_ex, BlockDevice,
    WindowsDiskSignals, DISK_GEOMETRY_BYTES_PER_SECTOR_OFFSET, DISK_GEOMETRY_EX_MIN_SIZE,
    DISK_GEOMETRY_EX_SIZE_OFFSET, DISK_GEOMETRY_MEDIA_TYPE_OFFSET,
};
use crate::config::devices::WINDOWS_GEOMETRY_BUFFER_SIZE;
use crate::utils::format_size;
use crate::{log_error, log_info, log_warn};

/// Bus shown for an eMMC, so the interface does not call it an SD card.
const EMMC_BUS: &str = "MMC";

// The byte parsers in types.rs must match the windows-sys layouts.
const _: () = {
    use std::mem::offset_of;
    use windows_sys::Win32::Foundation::ERROR_WRITE_PROTECT;
    use windows_sys::Win32::System::Ioctl::{
        DRIVE_LAYOUT_INFORMATION_EX, GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY, PARTITION_INFORMATION_EX,
        PARTITION_INFORMATION_GPT, PARTITION_STYLE_GPT,
    };

    use crate::devices::types;

    assert!(offset_of!(DISK_GEOMETRY_EX, Geometry) == 0);
    assert!(offset_of!(DISK_GEOMETRY, MediaType) == DISK_GEOMETRY_MEDIA_TYPE_OFFSET);
    assert!(offset_of!(DISK_GEOMETRY, BytesPerSector) == DISK_GEOMETRY_BYTES_PER_SECTOR_OFFSET);
    assert!(offset_of!(DISK_GEOMETRY_EX, DiskSize) == DISK_GEOMETRY_EX_SIZE_OFFSET);
    assert!(offset_of!(DISK_GEOMETRY_EX, Data) == DISK_GEOMETRY_EX_MIN_SIZE);
    assert!(types::ERROR_WRITE_PROTECT == ERROR_WRITE_PROTECT);

    type Layout = DRIVE_LAYOUT_INFORMATION_EX;
    type Partition = PARTITION_INFORMATION_EX;
    const GPT: usize = offset_of!(Partition, Anonymous);
    assert!(offset_of!(Layout, PartitionCount) == types::DRIVE_LAYOUT_COUNT_OFFSET);
    assert!(offset_of!(Layout, PartitionEntry) == types::DRIVE_LAYOUT_HEADER_SIZE);
    assert!(size_of::<Partition>() == types::PARTITION_ENTRY_SIZE);
    assert!(offset_of!(Partition, StartingOffset) == types::PARTITION_START_OFFSET);
    assert!(offset_of!(Partition, RewritePartition) == types::PARTITION_REWRITE_OFFSET);
    assert!(
        GPT + offset_of!(PARTITION_INFORMATION_GPT, PartitionType)
            == types::PARTITION_GPT_TYPE_OFFSET
    );
    assert!(
        GPT + offset_of!(PARTITION_INFORMATION_GPT, Attributes)
            == types::PARTITION_GPT_ATTRIBUTES_OFFSET
    );
    assert!(types::PARTITION_STYLE_GPT == PARTITION_STYLE_GPT as u32);
    assert!(types::GPT_READ_ONLY == GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY);
};

static LAST_CLASSIFICATION_LOG: Mutex<Option<String>> = Mutex::new(None);

pub fn get_block_devices() -> Result<Vec<BlockDevice>, String> {
    #[cfg(target_os = "windows")]
    {
        let mut devices = Vec::new();
        let mut classification_lines = Vec::new();
        let mut consecutive_errors = 0;
        const MAX_CONSECUTIVE_ERRORS: usize = 4;

        let system_disks = windows_disk_numbers();

        for disk_number in 0..32 {
            let device_path = format!("\\\\.\\PhysicalDrive{}", disk_number);
            let device_path_utf16 = to_utf16(&device_path);

            let handle = match try_open_device(&device_path_utf16) {
                Ok(h) if h != INVALID_HANDLE_VALUE => {
                    consecutive_errors = 0;
                    h
                }
                Err(1 | 2 | 5 | 21) => {
                    consecutive_errors += 1;
                    if consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                        break;
                    }
                    continue;
                }
                Err(err) => {
                    log_error!("devices", "Failed to open {}: error {}", device_path, err);
                    consecutive_errors += 1;
                    continue;
                }
                _ => continue,
            };

            let mut geometry_bytes = [0u8; WINDOWS_GEOMETRY_BUFFER_SIZE];
            let mut bytes_returned = 0u32;

            let result = unsafe {
                DeviceIoControl(
                    handle,
                    IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
                    std::ptr::null_mut(),
                    0,
                    geometry_bytes.as_mut_ptr() as *mut c_void,
                    geometry_bytes.len() as u32,
                    &mut bytes_returned,
                    std::ptr::null_mut(),
                )
            };

            if result == 0 {
                let err = unsafe { GetLastError() };
                unsafe { CloseHandle(handle) };
                // 1/2/5/21 are normal for absent or locked drives; skip quietly.
                if err == 1 || err == 2 || err == 5 || err == 21 {
                    continue;
                }
                log_error!(
                    "devices",
                    "DeviceIoControl failed for {}: error {}",
                    device_path,
                    err
                );
                continue;
            }

            let Some((media_type, size, _)) =
                parse_disk_geometry_ex(&geometry_bytes, bytes_returned)
            else {
                unsafe { CloseHandle(handle) };
                continue;
            };

            if size == 0 {
                unsafe { CloseHandle(handle) };
                continue;
            }

            let writability = query_disk_writability(handle);
            let hotplug_flags = query_hotplug_flags(handle);

            unsafe { CloseHandle(handle) };

            let is_read_only = is_write_protected(writability);

            let descriptor = query_device_properties(disk_number);
            let emmc_lookup =
                (descriptor.bus_type.as_deref() == Some("SD")).then(|| is_emmc(disk_number as u32));
            let emmc = emmc_lookup.as_ref().and_then(|r| r.as_ref().ok().copied());
            let drive_letters = get_drive_letters_for_disk(disk_number);

            let has_c_drive = drive_letters
                .as_ref()
                .is_some_and(|letters| letters.iter().any(|l| l == "C:"));
            let on_windows_disk = system_disks
                .as_ref()
                .is_ok_and(|disks| u32::try_from(disk_number).is_ok_and(|n| disks.contains(&n)));

            let class = classify_windows_disk(&WindowsDiskSignals {
                bus_type: descriptor.bus_type.as_deref(),
                is_emmc: emmc,
                descriptor_read: descriptor.is_read(),
                media_is_removable: media_type == RemovableMedia,
                on_windows_disk,
                system_lookup_ok: system_disks.is_ok(),
                has_c_drive,
            });

            classification_lines.push(format!(
                "Disk {disk_number} \"{}\": bus={:?} ({:?}), emmc={emmc_lookup:?}, geometry_media_type={media_type}, \
                 descriptor_removable={:?}, {}, writability={writability:?}, \
                 read_only={is_read_only}, \
                 on_windows_disk={on_windows_disk}, has_c_drive={has_c_drive}, \
                 is_removable={}, is_system={}",
                descriptor.model,
                descriptor.bus_code,
                descriptor.bus_type,
                descriptor.removable_media_byte,
                format_hotplug_flags(hotplug_flags),
                class.is_removable,
                class.is_system,
            ));

            let DeviceDescriptor {
                model, bus_type, ..
            } = descriptor;
            let bus_type = if emmc == Some(true) {
                Some(EMMC_BUS.to_string())
            } else {
                bus_type
            };

            let name = match &drive_letters {
                Some(letters) => format!("Disk {} ({})", disk_number, letters.join(", ")),
                None => format!("Disk {}", disk_number),
            };

            devices.push(BlockDevice {
                path: device_path,
                name,
                size,
                size_formatted: format_size(size),
                model,
                is_removable: class.is_removable,
                is_system: class.is_system,
                bus_type,
                is_read_only,
            });
        }

        log_classification_if_changed(&system_disks, &classification_lines);

        Ok(devices)
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("Windows device enumeration is only available on Windows".to_string())
    }
}

// Logs only when the device set changes: the scan runs every 2 s.
fn log_classification_if_changed(system_disks: &Result<BTreeSet<u32>, String>, lines: &[String]) {
    let header = match system_disks {
        Ok(disks) => format!("System disk set (Windows directory): {disks:?}"),
        Err(e) => format!("System disk lookup failed, removable-media flag ignored this scan: {e}"),
    };
    let signature = format!("{header}\n{}", lines.join("\n"));

    let mut last = LAST_CLASSIFICATION_LOG
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if last.as_deref() == Some(signature.as_str()) {
        return;
    }

    match system_disks {
        Ok(_) => log_info!("devices", "{header}"),
        Err(_) => log_warn!("devices", "{header}"),
    }
    for line in lines {
        log_info!("devices", "{line}");
    }
    *last = Some(signature);
}
