// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Bootable ISO images mark their partitions read-only, and then Windows refuses to write over them.

use std::fs::File;
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Ioctl::{
    IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_DISK_SET_DRIVE_LAYOUT_EX,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use crate::devices::{
    clear_read_only_partitions, device_in_use_error, DRIVE_LAYOUT_HEADER_SIZE, PARTITION_ENTRY_SIZE,
};
use crate::errors::AppError;
use crate::{log_error, log_info, log_warn};

const MODULE: &str = "flash::windows";

const MAX_PARTITIONS: usize = 128;

/// Clears the mark where the image will go. Only the partition table is rewritten, so stopping here loses no files.
pub(super) fn clear_read_only(
    device: &File,
    disk_number: u32,
    write_len: u64,
) -> Result<(), AppError> {
    let mut layout = vec![0u8; DRIVE_LAYOUT_HEADER_SIZE + MAX_PARTITIONS * PARTITION_ENTRY_SIZE];
    let mut returned = 0u32;
    let read = unsafe {
        DeviceIoControl(
            device.as_raw_handle(),
            IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
            std::ptr::null(),
            0,
            layout.as_mut_ptr().cast(),
            layout.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if read == 0 {
        let code = unsafe { GetLastError() };
        log_warn!(MODULE, "Partition table not readable: error {}", code);
        return Ok(());
    }

    layout.truncate(returned as usize);
    let marked = clear_read_only_partitions(&mut layout, write_len);
    if marked == 0 {
        return Ok(());
    }

    let written = unsafe {
        DeviceIoControl(
            device.as_raw_handle(),
            IOCTL_DISK_SET_DRIVE_LAYOUT_EX,
            layout.as_ptr().cast(),
            layout.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if written == 0 {
        let code = unsafe { GetLastError() };
        log_error!(MODULE, "Read-only partitions not cleared: error {}", code);
        return Err(device_in_use_error(
            disk_number,
            &format!("read-only partitions not cleared, error {code}"),
        ));
    }
    log_info!(
        MODULE,
        "Cleared the read-only mark of {} partition(s)",
        marked
    );
    Ok(())
}
