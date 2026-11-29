// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Windows-specific flash implementation. Requires Administrator for raw disk access.

use super::gpt::DeviceGeometry;
use super::verify::{read_failed_err, verify_with, ImageStream};
use super::{reject_simulated, AlignedBuf, FlashResult, FlashState};
use crate::config;
use crate::devices::{device_changed_error, FlashTarget};
use crate::utils::{bytes_to_gb, ProgressTracker};
use crate::{log_debug, log_error, log_info, log_warn};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const MODULE: &str = "flash::windows";

#[cfg(target_os = "windows")]
use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;
#[cfg(target_os = "windows")]
use std::os::windows::io::FromRawHandle;

#[cfg(target_os = "windows")]
const FILE_FLAG_NO_BUFFERING: u32 = 0x20000000;
#[cfg(target_os = "windows")]
const FILE_FLAG_WRITE_THROUGH: u32 = 0x80000000;

/// Flashes an image to a block device. Requires Administrator privileges.
pub async fn flash_image(
    image_path: &Path,
    target: &FlashTarget,
    state: Arc<FlashState>,
    verify: bool,
) -> Result<FlashResult, String> {
    reject_simulated(target.path())?;
    let device_path = target.path();
    state.reset_progress();

    log_info!(
        MODULE,
        "Starting flash: {} -> {}",
        image_path.display(),
        device_path
    );

    let disk_number = extract_disk_number(device_path)?;

    log_info!(MODULE, "Locking volumes on disk {}...", disk_number);
    let _volume_locks = lock_disk_volumes(disk_number)?;
    std::thread::sleep(std::time::Duration::from_millis(
        config::flash::UNMOUNT_DELAY_MS,
    ));

    // Opened after the volume lock: a handle on the target's own volume would make the lock fail.
    let (mut image_file, image_size) = super::open_image(image_path)?;

    state.total_bytes.store(image_size, Ordering::SeqCst);

    log_info!(
        MODULE,
        "Image size: {} bytes ({:.2} GB)",
        image_size,
        bytes_to_gb(image_size)
    );

    log_debug!(MODULE, "Opening device for writing...");
    let mut device = open_device_for_write(device_path)?;

    let chunk_size = config::flash::CHUNK_SIZE;
    let (opened_size, sector_size) = opened_device_geometry(&device)
        .and_then(|(size, sector)| Ok((size, super::validate_sector_size(sector, chunk_size)?)))
        .map_err(|e| {
            log_error!(MODULE, "Refusing to write {}: {}", device_path, e);
            e
        })?;
    if opened_size != target.size() {
        let e = device_changed_error(device_path, target.size(), opened_size);
        log_error!(MODULE, "Refusing to write {}: {}", device_path, e);
        return Err(e);
    }
    log_info!(MODULE, "Device sector size: {} bytes", sector_size);
    let mut image_stream = verify.then(|| {
        ImageStream::new(
            image_size,
            DeviceGeometry {
                size: opened_size,
                sector_size: sector_size as u64,
            },
        )
    });

    let mut buffer = vec![0u8; chunk_size];
    let mut written: u64 = 0;
    // The device was checked against image_size, so never read past it.
    let mut image_reader = Read::by_ref(&mut image_file).take(image_size);

    let mut tracker = ProgressTracker::new(
        "Write",
        MODULE,
        image_size,
        config::logging::WRITE_LOG_INTERVAL_MB,
    );

    log_info!(MODULE, "Writing image to device...");

    loop {
        if state.is_cancelled.load(Ordering::SeqCst) {
            log_info!(MODULE, "Flash cancelled by user");
            return Err(super::cancelled_err());
        }

        let bytes_read = super::fill_chunk(&mut image_reader, &mut buffer).map_err(|e| {
            log_error!(MODULE, "Failed to read image: {}", e);
            format!("Failed to read image: {}", e)
        })?;

        if bytes_read == 0 {
            break;
        }

        // disk.sys rejects any PhysicalDrive I/O that is not a whole number of sectors.
        let at_eof = bytes_read < buffer.len();
        let to_write = if at_eof {
            let padded = super::padded_len(bytes_read, sector_size);
            buffer[bytes_read..padded].fill(0);
            if padded != bytes_read {
                log_debug!(
                    MODULE,
                    "Padding final write from {} to {} bytes (sector alignment)",
                    bytes_read,
                    padded
                );
            }
            padded
        } else {
            bytes_read
        };

        let write_end = written.saturating_add(to_write as u64);
        if let Err(e) = super::check_capacity(write_end, opened_size) {
            log_error!(
                MODULE,
                "Refusing to write past the end of {}: {}",
                device_path,
                e
            );
            return Err(e);
        }

        device.write_all(&buffer[..to_write]).map_err(|e| {
            log_error!(
                MODULE,
                "Failed to write to device at byte {}: {}",
                written,
                e
            );
            super::write_failed_err(written, e)
        })?;

        if let Some(stream) = &mut image_stream {
            stream.update(&buffer[..bytes_read]);
        }
        written += bytes_read as u64;
        state.written_bytes.store(written, Ordering::SeqCst);

        tracker.update(bytes_read as u64);

        if at_eof {
            break;
        }
    }

    if written != image_size {
        let e = super::image_length_changed_err(written, image_size);
        log_error!(MODULE, "Image changed during the write: {}", e);
        return Err(e);
    }

    log_debug!(MODULE, "Flushing write cache...");
    device
        .flush()
        .map_err(|e| super::write_failed_err(written, e))?;
    flush_device_buffers(&device).map_err(|e| super::write_failed_err(written, e))?;

    tracker.finish();

    let result = if let Some(stream) = image_stream {
        log_info!(MODULE, "Starting verification...");
        drop(device);
        std::thread::sleep(std::time::Duration::from_millis(
            config::flash::UNMOUNT_DELAY_MS,
        ));
        let mut reader = open_device_for_read(device_path)?;
        let (read_size, read_sector) = opened_device_geometry(&reader)?;
        if read_size != opened_size {
            return Err(device_changed_error(device_path, opened_size, read_size));
        }
        if read_sector != sector_size as u64 {
            return Err(read_failed_err(
                0,
                "Device sector size changed between write and read-back",
            ));
        }
        let mut buffer = AlignedBuf::new(chunk_size, config::flash::MAX_SECTOR_SIZE)
            .map_err(|e| read_failed_err(0, e))?;
        verify_with(
            stream.finish()?,
            &state,
            &mut buffer,
            sector_size,
            |_, buf| match reader.read(buf) {
                Ok(count) if count == buf.len() => Ok(()),
                Ok(_) => Err(std::io::ErrorKind::UnexpectedEof.into()),
                Err(e) => Err(e),
            },
        )?
        .native_result()
    } else {
        FlashResult::default()
    };

    log_info!(MODULE, "Flash complete, releasing volume locks...");
    Ok(result)
}

/// Extracts the disk number from a device path (e.g., `\\.\PhysicalDrive1` -> `1`).
fn extract_disk_number(device_path: &str) -> Result<u32, String> {
    let prefix = r"\\.\PhysicalDrive";
    if !device_path.starts_with(prefix) {
        return Err(format!(
            "Invalid device path: {}. Expected: {}<number>",
            device_path, prefix
        ));
    }

    device_path[prefix.len()..]
        .parse::<u32>()
        .map_err(|e| format!("Failed to parse disk number: {}", e))
}

/// RAII container for locked volume handles.
#[cfg(target_os = "windows")]
struct VolumeLocks {
    handles: Vec<*mut std::ffi::c_void>,
}

#[cfg(target_os = "windows")]
impl Drop for VolumeLocks {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Ioctl::FSCTL_UNLOCK_VOLUME;
        use windows_sys::Win32::System::IO::DeviceIoControl;

        log_info!(MODULE, "Releasing {} volume lock(s)...", self.handles.len());

        for handle in self.handles.drain(..) {
            unsafe {
                let mut bytes_ret = 0;
                DeviceIoControl(
                    handle,
                    FSCTL_UNLOCK_VOLUME,
                    std::ptr::null(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    &mut bytes_ret,
                    std::ptr::null_mut(),
                );
                CloseHandle(handle);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
struct VolumeLocks;

/// Locks and dismounts all volumes on the disk via `FindFirst/NextVolume` + `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS`.
/// Handles are kept open to prevent Windows from remounting during the operation.
#[cfg(target_os = "windows")]
fn lock_disk_volumes(disk_number: u32) -> Result<VolumeLocks, String> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, MAX_PATH,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    #[repr(C)]
    struct DiskExtent {
        disk_number: u32,
        starting_offset: i64,
        extent_length: i64,
    }

    #[repr(C)]
    struct VolumeDiskExtents {
        number_of_disk_extents: u32,
        extents: [DiskExtent; 1],
    }

    const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x00560000;

    let mut locked_handles = Vec::new();
    log_info!(MODULE, "Enumerating volumes on disk {}", disk_number);

    unsafe {
        let mut volume_name: [u16; MAX_PATH as usize] = [0; MAX_PATH as usize];

        let find_handle = FindFirstVolumeW(volume_name.as_mut_ptr(), MAX_PATH);
        if find_handle.is_null() {
            log_warn!(MODULE, "FindFirstVolumeW failed: {}", GetLastError());
            return Ok(VolumeLocks {
                handles: locked_handles,
            });
        }

        loop {
            let vol_len = volume_name
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(volume_name.len());
            let vol_str = String::from_utf16_lossy(&volume_name[..vol_len]);

            // CreateFile wants the volume path without the trailing backslash.
            let vol_path: Vec<u16> = if vol_len > 0 && volume_name[vol_len - 1] == b'\\' as u16 {
                volume_name[..vol_len - 1]
                    .iter()
                    .copied()
                    .chain(std::iter::once(0))
                    .collect()
            } else {
                volume_name[..vol_len]
                    .iter()
                    .copied()
                    .chain(std::iter::once(0))
                    .collect()
            };

            let vol_handle = CreateFileW(
                vol_path.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );

            if vol_handle != INVALID_HANDLE_VALUE && !vol_handle.is_null() {
                let mut disk_extents: VolumeDiskExtents = std::mem::zeroed();
                let mut bytes_returned: u32 = 0;

                let result = DeviceIoControl(
                    vol_handle,
                    IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                    std::ptr::null(),
                    0,
                    &mut disk_extents as *mut _ as *mut _,
                    std::mem::size_of::<VolumeDiskExtents>() as u32,
                    &mut bytes_returned,
                    std::ptr::null_mut(),
                );

                CloseHandle(vol_handle);

                if result != 0
                    && disk_extents.number_of_disk_extents > 0
                    && disk_extents.extents[0].disk_number == disk_number
                {
                    log_debug!(MODULE, "Found volume on disk {}: {}", disk_number, vol_str);

                    let lock_handle = CreateFileW(
                        vol_path.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        std::ptr::null(),
                        OPEN_EXISTING,
                        0,
                        std::ptr::null_mut(),
                    );

                    if lock_handle != INVALID_HANDLE_VALUE && !lock_handle.is_null() {
                        let mut bytes_ret: u32 = 0;

                        let lock_ok = DeviceIoControl(
                            lock_handle,
                            FSCTL_LOCK_VOLUME,
                            std::ptr::null(),
                            0,
                            std::ptr::null_mut(),
                            0,
                            &mut bytes_ret,
                            std::ptr::null_mut(),
                        );

                        if lock_ok != 0 {
                            DeviceIoControl(
                                lock_handle,
                                FSCTL_DISMOUNT_VOLUME,
                                std::ptr::null(),
                                0,
                                std::ptr::null_mut(),
                                0,
                                &mut bytes_ret,
                                std::ptr::null_mut(),
                            );
                            log_info!(MODULE, "Locked volume: {}", vol_str);
                            locked_handles.push(lock_handle);
                        } else {
                            log_warn!(MODULE, "Cannot lock {}: error {}", vol_str, GetLastError());
                            CloseHandle(lock_handle);
                        }
                    }
                }
            }

            if FindNextVolumeW(find_handle, volume_name.as_mut_ptr(), MAX_PATH) == 0 {
                break;
            }
        }

        FindVolumeClose(find_handle);
    }

    log_info!(MODULE, "Holding {} volume lock(s)", locked_handles.len());
    Ok(VolumeLocks {
        handles: locked_handles,
    })
}

#[cfg(not(target_os = "windows"))]
fn lock_disk_volumes(_disk_number: u32) -> Result<VolumeLocks, String> {
    Ok(VolumeLocks)
}

/// Flushes all pending writes to the physical device.
#[cfg(target_os = "windows")]
fn flush_device_buffers(device: &std::fs::File) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::FlushFileBuffers;

    unsafe {
        let handle = device.as_raw_handle();
        let result = FlushFileBuffers(handle as *mut _);

        if result == 0 {
            let error_code = windows_sys::Win32::Foundation::GetLastError();
            log_error!(MODULE, "FlushFileBuffers failed: error {}", error_code);
            return Err(format!("Failed to flush buffers: error {}", error_code));
        }
    }

    log_debug!(MODULE, "Buffers flushed successfully");
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn flush_device_buffers(_device: &std::fs::File) -> Result<(), String> {
    Ok(())
}

/// Size and logical sector size of the opened disk, from the same IOCTL device detection uses.
#[cfg(target_os = "windows")]
fn opened_device_geometry(device: &std::fs::File) -> Result<(u64, u64), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Ioctl::{DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX};
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let mut buffer = [0u8; 256];
    let mut bytes_returned: u32 = 0;

    let result = unsafe {
        DeviceIoControl(
            device.as_raw_handle() as *mut _,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            std::ptr::null(),
            0,
            buffer.as_mut_ptr() as *mut _,
            buffer.len() as u32,
            &mut bytes_returned,
            std::ptr::null_mut(),
        )
    };
    if result == 0 {
        let error_code = unsafe { GetLastError() };
        return Err(format!("Failed to read device size: error {}", error_code));
    }

    let geometry = unsafe { std::ptr::read_unaligned(buffer.as_ptr() as *const DISK_GEOMETRY_EX) };
    let size = u64::try_from(geometry.DiskSize)
        .map_err(|_| "Device reported a negative size".to_string())?;
    Ok((size, u64::from(geometry.Geometry.BytesPerSector)))
}

/// Opens device for writing with write-through caching.
#[cfg(target_os = "windows")]
fn open_device_for_write(device_path: &str) -> Result<std::fs::File, String> {
    use windows_sys::Win32::Foundation::{
        GetLastError, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    log_debug!(MODULE, "Opening {} for writing", device_path);

    let wide_path: Vec<u16> = OsStr::new(device_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let handle = CreateFileW(
            wide_path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_WRITE_THROUGH,
            std::ptr::null_mut(),
        );

        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            let error_code = GetLastError();
            let msg = match error_code {
                5 => "Access denied. Run as Administrator.".to_string(),
                32 => "Device in use by another process.".to_string(),
                33 => "Device is locked.".to_string(),
                _ => format!("Error code {}", error_code),
            };
            return Err(format!("Failed to open {}: {}", device_path, msg));
        }

        log_debug!(MODULE, "Device opened for writing");
        Ok(std::fs::File::from_raw_handle(handle as *mut _))
    }
}

#[cfg(not(target_os = "windows"))]
fn open_device_for_write(device_path: &str) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new()
        .write(true)
        .read(true)
        .open(device_path)
        .map_err(|e| format!("Failed to open device: {}", e))
}

/// Opens device for reading with cache bypass for verification.
#[cfg(target_os = "windows")]
fn open_device_for_read(device_path: &str) -> Result<std::fs::File, String> {
    use windows_sys::Win32::Foundation::{GetLastError, GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    log_debug!(MODULE, "Opening {} for reading", device_path);

    let wide_path: Vec<u16> = OsStr::new(device_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let handle = CreateFileW(
            wide_path.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_NO_BUFFERING,
            std::ptr::null_mut(),
        );

        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            let error_code = GetLastError();
            return Err(format!(
                "Failed to open {} for reading: error {}",
                device_path, error_code
            ));
        }

        log_debug!(MODULE, "Device opened for reading");
        Ok(std::fs::File::from_raw_handle(handle as *mut _))
    }
}

#[cfg(not(target_os = "windows"))]
fn open_device_for_read(device_path: &str) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new()
        .read(true)
        .open(device_path)
        .map_err(|e| format!("Failed to open device: {}", e))
}
