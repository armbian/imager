// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Which disks the running system lives on.

use std::collections::BTreeSet;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, MAX_PATH};
use windows_sys::Win32::Storage::FileSystem::{
    GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;

use super::disk::try_open_with_access;
use super::volumes::volume_extents;

pub(super) fn windows_disk_numbers() -> Result<BTreeSet<u32>, String> {
    let mut windows_dir = [0u16; MAX_PATH as usize];
    let len = unsafe { GetSystemWindowsDirectoryW(windows_dir.as_mut_ptr(), MAX_PATH) };
    if len == 0 || len >= MAX_PATH {
        return Err(format!(
            "GetSystemWindowsDirectoryW failed: returned {len}, error {}",
            unsafe { GetLastError() }
        ));
    }

    let mut volume_root = [0u16; MAX_PATH as usize];
    if unsafe { GetVolumePathNameW(windows_dir.as_ptr(), volume_root.as_mut_ptr(), MAX_PATH) } == 0
    {
        return Err(format!("GetVolumePathNameW failed: error {}", unsafe {
            GetLastError()
        }));
    }

    let mut volume_name = [0u16; MAX_PATH as usize];
    if unsafe {
        GetVolumeNameForVolumeMountPointW(volume_root.as_ptr(), volume_name.as_mut_ptr(), MAX_PATH)
    } == 0
    {
        return Err(format!(
            "GetVolumeNameForVolumeMountPointW failed: error {}",
            unsafe { GetLastError() }
        ));
    }

    // The volume GUID path opens only without its trailing backslash.
    let mut volume_path = utf16_until_nul(&volume_name).to_vec();
    while volume_path.last() == Some(&u16::from(b'\\')) {
        volume_path.pop();
    }
    let volume_display = String::from_utf16_lossy(&volume_path);
    volume_path.push(0);

    // Access 0 is enough for the extents query and needs no admin rights.
    let handle = try_open_with_access(&volume_path, 0)
        .map_err(|e| format!("Opening system volume {volume_display} failed: error {e}"))?;
    let extents = volume_extents(handle);
    unsafe { CloseHandle(handle) };

    let disks: BTreeSet<u32> = extents
        .map_err(|e| format!("Reading extents of {volume_display} failed: error {e}"))?
        .into_iter()
        .map(|e| e.disk_number)
        .collect();
    if disks.is_empty() {
        return Err(format!(
            "System volume {volume_display} reported no disk extents"
        ));
    }
    Ok(disks)
}

fn utf16_until_nul(buffer: &[u16]) -> &[u16] {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    &buffer[..end]
}
