// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! What Windows says about one physical disk.

use std::ffi::c_void;
use std::fs::File;
use std::mem;
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_DEVICE_DISK, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Ioctl::{
    IOCTL_DISK_IS_WRITABLE, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_GET_HOTPLUG_INFO,
    STORAGE_DEVICE_NUMBER,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use crate::devices::types::{is_write_protected, normalize_bus_type};

const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D1400;

const DEFAULT_DISK_MODEL: &str = "Physical Drive";

const STORAGE_DEVICE_PROPERTY: u32 = 0;
const PROPERTY_STANDARD_QUERY: u32 = 0;

// STORAGE_DEVICE_DESCRIPTOR layout
const MIN_DESCRIPTOR_SIZE: u32 = 33;
const DESCRIPTOR_REMOVABLE_MEDIA_OFFSET: usize = 10;
const DESCRIPTOR_PRODUCT_ID_OFFSET: usize = 16;
const DESCRIPTOR_BUS_TYPE_OFFSET: usize = 28;

// STORAGE_HOTPLUG_INFO layout, read as raw bytes: windows-sys types its BOOLEANs as Rust bool
const HOTPLUG_INFO_SIZE: usize = 8;
const HOTPLUG_MEDIA_REMOVABLE_OFFSET: usize = 4;
const HOTPLUG_MEDIA_HOTPLUG_OFFSET: usize = 5;
const HOTPLUG_DEVICE_HOTPLUG_OFFSET: usize = 6;

#[repr(C)]
#[derive(Debug, Clone)]
struct STORAGE_PROPERTY_QUERY {
    property_id: u32,
    query_type: u32,
    additional_parameters: [u8; 1],
}

pub(super) fn to_utf16(path: &str) -> Vec<u16> {
    path.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(super) fn try_open_device(path_utf16: &[u16]) -> Result<HANDLE, u32> {
    try_open_with_access(path_utf16, GENERIC_READ)
}

pub(super) fn try_open_with_access(path_utf16: &[u16], desired_access: u32) -> Result<HANDLE, u32> {
    let handle = unsafe {
        CreateFileW(
            path_utf16.as_ptr(),
            desired_access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            HANDLE::default(),
        )
    };

    if handle == INVALID_HANDLE_VALUE {
        Err(unsafe { GetLastError() })
    } else {
        Ok(handle)
    }
}

/// Number of the disk behind a handle; a CD drive can carry the same number, so it gets none.
pub(crate) fn disk_number_of(handle: HANDLE) -> Option<u32> {
    let mut device: STORAGE_DEVICE_NUMBER = unsafe { mem::zeroed() };
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            std::ptr::null(),
            0,
            std::ptr::addr_of_mut!(device).cast(),
            mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && device.DeviceType == FILE_DEVICE_DISK).then_some(device.DeviceNumber)
}

pub(super) fn query_disk_writability(handle: HANDLE) -> Result<(), u32> {
    let mut bytes_returned = 0;
    let result = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_DISK_IS_WRITABLE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned,
            std::ptr::null_mut(),
        )
    };
    if result == 0 {
        return Err(unsafe { GetLastError() });
    }
    Ok(())
}

pub(crate) fn opened_disk_is_write_protected(device: &File) -> bool {
    is_write_protected(query_disk_writability(device.as_raw_handle()))
}

pub(super) struct DeviceDescriptor {
    pub(super) model: String,
    pub(super) bus_code: Option<u8>,
    pub(super) bus_type: Option<String>,
    pub(super) removable_media_byte: Option<u8>,
}

impl DeviceDescriptor {
    fn unread() -> Self {
        Self {
            model: DEFAULT_DISK_MODEL.to_string(),
            bus_code: None,
            bus_type: None,
            removable_media_byte: None,
        }
    }

    pub(super) fn is_read(&self) -> bool {
        self.bus_code.is_some()
    }
}

pub(super) fn query_device_properties(disk_number: i32) -> DeviceDescriptor {
    let device_path = format!("\\\\.\\PhysicalDrive{}", disk_number);
    let device_path_utf16 = to_utf16(&device_path);

    let handle = match try_open_device(&device_path_utf16) {
        Ok(h) => h,
        Err(_) => return DeviceDescriptor::unread(),
    };

    let query = STORAGE_PROPERTY_QUERY {
        property_id: STORAGE_DEVICE_PROPERTY,
        query_type: PROPERTY_STANDARD_QUERY,
        additional_parameters: [0],
    };

    let mut buffer = [0u8; 2048];
    let mut bytes_returned = 0u32;

    let result = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            &query as *const _ as *mut c_void,
            mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buffer.as_mut_ptr() as *mut c_void,
            buffer.len() as u32,
            &mut bytes_returned,
            std::ptr::null_mut(),
        )
    };

    unsafe { CloseHandle(handle) };

    if result == 0 || bytes_returned < MIN_DESCRIPTOR_SIZE {
        return DeviceDescriptor::unread();
    }

    let bus_code = buffer[DESCRIPTOR_BUS_TYPE_OFFSET];
    let bus_type = bus_type_to_string(bus_code).and_then(normalize_bus_type);

    let product_id_offset = u32::from_le_bytes([
        buffer[DESCRIPTOR_PRODUCT_ID_OFFSET],
        buffer[DESCRIPTOR_PRODUCT_ID_OFFSET + 1],
        buffer[DESCRIPTOR_PRODUCT_ID_OFFSET + 2],
        buffer[DESCRIPTOR_PRODUCT_ID_OFFSET + 3],
    ]) as usize;
    let model = extract_ascii_string(&buffer, product_id_offset);
    let model = if model.is_empty() {
        DEFAULT_DISK_MODEL.to_string()
    } else {
        model
    };

    DeviceDescriptor {
        model,
        bus_code: Some(bus_code),
        bus_type,
        removable_media_byte: Some(buffer[DESCRIPTOR_REMOVABLE_MEDIA_OFFSET]),
    }
}

fn bus_type_to_string(bus_type_enum: u8) -> Option<&'static str> {
    const BUS_TYPE_MAP: &[(&str, u8)] = &[
        ("Unknown", 0x00),
        ("SCSI", 0x01),
        ("ATAPI", 0x02),
        ("ATA", 0x03),
        ("1394", 0x04),
        ("SSA", 0x05),
        ("Fibre", 0x06),
        ("USB", 0x07),
        ("RAID", 0x08),
        ("iSCSI", 0x09),
        ("SAS", 0x0A),
        ("SATA", 0x0B),
        ("SD", 0x0C),
        ("MMC", 0x0D),
        ("Virtual", 0x0E),
        ("FileBacked", 0x0F),
        ("Spaces", 0x10),
        ("NVMe", 0x11),
        ("SCM", 0x12),
        ("UFS", 0x13),
        ("NVMe-oF", 0x14),
    ];

    BUS_TYPE_MAP
        .iter()
        .find(|(_, code)| *code == bus_type_enum)
        .map(|(name, _)| *name)
}

fn extract_ascii_string(buffer: &[u8], offset: usize) -> String {
    if offset == 0 || offset >= buffer.len() {
        return DEFAULT_DISK_MODEL.to_string();
    }

    let end = buffer[offset..]
        .iter()
        .position(|&b| b == 0)
        .map(|pos| offset + pos)
        .unwrap_or(buffer.len());

    if end > offset {
        String::from_utf8_lossy(&buffer[offset..end])
            .trim()
            .to_string()
    } else {
        DEFAULT_DISK_MODEL.to_string()
    }
}

// Log-only: these flags must not feed the classification.
pub(super) fn query_hotplug_flags(handle: HANDLE) -> Option<[bool; 3]> {
    let mut buffer = [0u8; HOTPLUG_INFO_SIZE];
    let mut bytes_returned = 0u32;

    let result = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_HOTPLUG_INFO,
            std::ptr::null(),
            0,
            buffer.as_mut_ptr() as *mut c_void,
            buffer.len() as u32,
            &mut bytes_returned,
            std::ptr::null_mut(),
        )
    };

    if result == 0 || (bytes_returned as usize) < HOTPLUG_INFO_SIZE {
        return None;
    }

    Some([
        buffer[HOTPLUG_MEDIA_REMOVABLE_OFFSET] != 0,
        buffer[HOTPLUG_MEDIA_HOTPLUG_OFFSET] != 0,
        buffer[HOTPLUG_DEVICE_HOTPLUG_OFFSET] != 0,
    ])
}

pub(super) fn format_hotplug_flags(flags: Option<[bool; 3]>) -> String {
    match flags {
        Some([media_removable, media_hotplug, device_hotplug]) => format!(
            "hotplug_media_removable={media_removable}, hotplug_media_hotplug={media_hotplug}, \
             hotplug_device_hotplug={device_hotplug}"
        ),
        None => "hotplug_media_removable=unknown, hotplug_media_hotplug=unknown, \
                 hotplug_device_hotplug=unknown"
            .to_string(),
    }
}
