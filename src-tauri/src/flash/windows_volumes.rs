// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Finds, locks and dismounts the volumes of the disk about to be written.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE, MAX_PATH,
};
use windows_sys::Win32::Storage::FileSystem::{
    FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetVolumeInformationByHandleW,
    FILE_DEVICE_DISK, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, FSCTL_UNLOCK_VOLUME, IOCTL_STORAGE_GET_DEVICE_NUMBER,
    STORAGE_DEVICE_NUMBER,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use super::{refused_lock_stops_write, FlashState};
use crate::config::flash::{LOCK_RETRY_INTERVAL_MS, LOCK_TIMEOUT_MS};
use crate::devices::{device_in_use_error, volume_extents, DiskExtent};
use crate::{log_info, log_warn};

const MODULE: &str = "flash::windows";

/// File system name Windows gives a volume it cannot recognise.
const UNFORMATTED: &str = "RAW";

struct Volume {
    /// `\\?\Volume{guid}`, without the trailing backslash CreateFile refuses.
    path: String,
    extents: Vec<DiskExtent>,
}

struct LockedVolume {
    path: String,
    handle: File,
}

/// Volumes held locked until dropped, so Windows cannot mount them during the write.
#[derive(Default)]
pub(super) struct VolumeLocks {
    held: Vec<LockedVolume>,
}

impl VolumeLocks {
    /// Locks and dismounts every volume of the disk not held yet, or stops before anything is written.
    pub(super) fn acquire(
        &mut self,
        disk_number: u32,
        write_len: u64,
        state: &FlashState,
    ) -> Result<(), String> {
        let mut volumes = volumes_on_disk(disk_number)?;
        volumes.retain(|v| !self.held.iter().any(|held| held.path == v.path));

        if let Some(shared) = volumes
            .iter()
            .find(|v| v.extents.iter().any(|e| e.disk_number != disk_number))
        {
            return Err(device_in_use_error(
                disk_number,
                &format!("{} also uses another disk", shared.path),
            ));
        }

        // Every lock before the first dismount: a refusal must leave the other volumes usable.
        let mut locked = Vec::new();
        for volume in volumes {
            let must_lock = refused_lock_stops_write(
                has_file_system(&volume.path),
                volume.extents.iter().map(|e| e.starting_offset).min(),
                write_len,
            );
            match lock(&volume.path, must_lock, state)? {
                Ok(handle) => locked.push((
                    LockedVolume {
                        path: volume.path,
                        handle,
                    },
                    must_lock,
                )),
                Err(code) if must_lock => {
                    return Err(device_in_use_error(
                        disk_number,
                        &format!("locking {} failed: error {code}", volume.path),
                    ));
                }
                Err(code) => log_warn!(
                    MODULE,
                    "Writing without a lock on {}, outside the write or without a file system: error {}",
                    volume.path,
                    code
                ),
            }
        }

        for (volume, must_lock) in locked {
            let dismounted = control(&volume.handle, FSCTL_DISMOUNT_VOLUME);
            log_info!(MODULE, "Locked {}, dismount: {:?}", volume.path, dismounted);
            let failure = dismounted
                .err()
                .filter(|_| must_lock)
                .map(|code| format!("dismounting {} failed: error {code}", volume.path));
            self.held.push(volume);
            if let Some(detail) = failure {
                return Err(device_in_use_error(disk_number, &detail));
            }
        }

        log_info!(MODULE, "Holding {} volume lock(s)", self.held.len());
        Ok(())
    }
}

impl Drop for VolumeLocks {
    fn drop(&mut self) {
        for volume in self.held.drain(..) {
            // Off-thread so a stuck volume can't block the flash from returning.
            std::thread::spawn(move || {
                let _ = control(&volume.handle, FSCTL_UNLOCK_VOLUME);
            });
        }
    }
}

struct VolumeSearch(HANDLE);

impl Drop for VolumeSearch {
    fn drop(&mut self) {
        unsafe { FindVolumeClose(self.0) };
    }
}

fn volume_paths() -> Result<Vec<String>, String> {
    let mut name = [0u16; MAX_PATH as usize];
    let search = unsafe { FindFirstVolumeW(name.as_mut_ptr(), MAX_PATH) };
    if search == INVALID_HANDLE_VALUE {
        return Err(format!("Failed to list volumes: error {}", unsafe {
            GetLastError()
        }));
    }
    let search = VolumeSearch(search);

    let mut paths = Vec::new();
    loop {
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let path = String::from_utf16_lossy(&name[..len]);
        paths.push(path.trim_end_matches('\\').to_string());

        if unsafe { FindNextVolumeW(search.0, name.as_mut_ptr(), MAX_PATH) } == 0 {
            return match unsafe { GetLastError() } {
                ERROR_NO_MORE_FILES => Ok(paths),
                code => Err(format!("Failed to list every volume: error {code}")),
            };
        }
    }
}

fn volumes_on_disk(disk_number: u32) -> Result<Vec<Volume>, String> {
    let mut found = Vec::new();
    for path in volume_paths()? {
        let extents = open_volume(&path, Access::Query).and_then(|volume| {
            volume_extents(volume.as_raw_handle())
                .or_else(|code| whole_disk_extent(&volume).map(|e| vec![e]).ok_or(code))
        });
        match extents {
            Ok(extents) if extents.iter().any(|e| e.disk_number == disk_number) => {
                found.push(Volume { path, extents });
            }
            Ok(_) => {}
            // Its disk is unknown, and an empty card reader elsewhere must not stop every flash.
            Err(code) => log_warn!(MODULE, "Skipping {}: error {}", path, code),
        }
    }
    Ok(found)
}

/// For a volume that hides its extents: taken as starting where the disk does, so a file system on it must be locked.
fn whole_disk_extent(volume: &File) -> Option<DiskExtent> {
    let mut device: STORAGE_DEVICE_NUMBER = unsafe { std::mem::zeroed() };
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            std::ptr::null(),
            0,
            std::ptr::addr_of_mut!(device).cast(),
            std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    // A CD drive can carry the same number as a disk.
    (ok != 0 && device.DeviceType == FILE_DEVICE_DISK).then_some(DiskExtent {
        disk_number: device.DeviceNumber,
        starting_offset: 0,
    })
}

enum Access {
    /// No read access: a volume opened this way can still be locked.
    Query,
    Read,
    ReadWrite,
}

fn open_volume(path: &str, access: Access) -> Result<File, u32> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    match access {
        Access::Query => options.access_mode(0),
        Access::Read => &mut options,
        Access::ReadWrite => options.write(true),
    };
    options
        .open(path)
        .map_err(|e| e.raw_os_error().unwrap_or_default() as u32)
}

fn control(volume: &File, code: u32) -> Result<(), u32> {
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            code,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(unsafe { GetLastError() })
    } else {
        Ok(())
    }
}

/// Asked on an open volume: by path, an unformatted volume in use fails with a misleading error.
fn has_file_system(path: &str) -> bool {
    let Ok(volume) = open_volume(path, Access::Read) else {
        return true;
    };
    let mut name = [0u16; MAX_PATH as usize];
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            volume.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            name.as_mut_ptr(),
            MAX_PATH,
        )
    };
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    ok == 0 || String::from_utf16_lossy(&name[..len]) != UNFORMATTED
}

/// The outer error is a cancel, the inner one the Windows code of the last refusal.
fn lock(path: &str, wait: bool, state: &FlashState) -> Result<Result<File, u32>, String> {
    let timeout = if wait { LOCK_TIMEOUT_MS } else { 0 };
    let deadline = Instant::now() + Duration::from_millis(timeout);
    loop {
        state.ensure_not_cancelled()?;
        let attempt = open_volume(path, Access::ReadWrite)
            .and_then(|volume| control(&volume, FSCTL_LOCK_VOLUME).map(|()| volume));
        if attempt.is_ok() || Instant::now() >= deadline {
            return Ok(attempt);
        }
        std::thread::sleep(Duration::from_millis(LOCK_RETRY_INTERVAL_MS));
    }
}
