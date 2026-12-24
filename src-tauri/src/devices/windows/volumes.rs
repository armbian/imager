// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Which disks the volumes and drive letters live on.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_MORE_DATA, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS;
use windows_sys::Win32::System::IO::DeviceIoControl;

use super::disk::{to_utf16, try_open_with_access};
use crate::devices::types::{
    parse_disk_extents, DiskExtent, DISK_EXTENTS_HEADER_SIZE, DISK_EXTENT_SIZE,
};
use crate::log_error;

const DISK_EXTENTS_INITIAL_CAPACITY: usize = 42;
const DISK_EXTENTS_MAX_CAPACITY: usize = 1024;

extern "system" {
    fn GetLogicalDrives() -> u32;
}

// Retries with a larger buffer on ERROR_MORE_DATA, up to a cap.
pub(crate) fn volume_extents(handle: HANDLE) -> Result<Vec<DiskExtent>, u32> {
    let mut capacity = DISK_EXTENTS_INITIAL_CAPACITY;

    loop {
        let mut buffer = vec![0u8; DISK_EXTENTS_HEADER_SIZE + capacity * DISK_EXTENT_SIZE];
        let mut bytes_returned = 0u32;

        let result = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                std::ptr::null_mut(),
                0,
                buffer.as_mut_ptr() as *mut c_void,
                buffer.len() as u32,
                &mut bytes_returned,
                std::ptr::null_mut(),
            )
        };

        if result != 0 {
            return Ok(parse_disk_extents(&buffer, bytes_returned));
        }

        let err = unsafe { GetLastError() };
        if err != ERROR_MORE_DATA {
            return Err(err);
        }

        // On ERROR_MORE_DATA the header still carries the full extent count.
        let needed = u32::from_le_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;
        if needed <= capacity || needed > DISK_EXTENTS_MAX_CAPACITY {
            return Err(err);
        }
        capacity = needed;
    }
}

pub(super) fn get_drive_letters_for_disk(disk_number: i32) -> Option<Vec<String>> {
    let drives_mask = unsafe { GetLogicalDrives() };
    if drives_mask == 0 {
        log_error!("devices", "GetLogicalDrives failed: {}", unsafe {
            GetLastError()
        });
        return None;
    }

    let mut drive_letters = Vec::new();

    for i in 0..26 {
        if (drives_mask & (1 << i)) == 0 {
            continue;
        }

        let letter_char = (b'A' + i) as char;
        let drive_path = format!(r"\\?\{}:", letter_char);
        let drive_path_utf16 = to_utf16(&drive_path);

        // Access 0: a readable handle here makes the writer's volume lock fail.
        let handle = match try_open_with_access(&drive_path_utf16, 0) {
            Ok(h) if h != INVALID_HANDLE_VALUE => h,
            _ => continue,
        };

        let extents = volume_extents(handle);
        unsafe { CloseHandle(handle) };

        if extents.is_ok_and(|all| all.iter().any(|e| e.disk_number as i32 == disk_number)) {
            drive_letters.push(format!("{}:", letter_char));
        }
    }

    if drive_letters.is_empty() {
        None
    } else {
        Some(drive_letters)
    }
}
