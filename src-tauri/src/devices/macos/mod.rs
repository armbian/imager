// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! macOS device detection via the native DiskArbitration framework.

mod bindings;
mod disk;
mod system;

use std::sync::{Mutex, OnceLock};

use core_foundation::base::TCFType;
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};

use bindings as da;
use disk::process_disk;
use system::get_system_disk;

use super::types::BlockDevice;
use crate::errors::{AppError, ErrorCode};
use crate::log_error;

static SYSTEM_DISK: OnceLock<Option<String>> = OnceLock::new();

extern "C" fn disk_appeared_callback(disk: da::DADiskRef, context: *mut std::ffi::c_void) {
    unsafe {
        let devices = &*(context as *const Mutex<Vec<BlockDevice>>);
        if let Some(device) = process_disk(disk) {
            if let Ok(mut list) = devices.lock() {
                list.push(device);
            }
        }
    }
}

pub fn get_block_devices() -> Result<Vec<BlockDevice>, AppError> {
    let session = da::SafeSession::new().ok_or_else(|| {
        log_error!("devices", "Failed to create DiskArbitration session");
        AppError::new(
            ErrorCode::Unknown,
            "Failed to create DiskArbitration session",
        )
    })?;

    let devices: Mutex<Vec<BlockDevice>> = Mutex::new(Vec::new());

    unsafe {
        let run_loop = CFRunLoop::get_current();

        da::DASessionScheduleWithRunLoop(
            session.0,
            run_loop.as_concrete_TypeRef(),
            kCFRunLoopDefaultMode,
        );

        da::DARegisterDiskAppearedCallback(
            session.0,
            std::ptr::null(),
            disk_appeared_callback,
            &devices as *const Mutex<Vec<BlockDevice>> as *mut std::ffi::c_void,
        );

        // Spin the run loop briefly so all disk-appeared callbacks fire.
        CFRunLoop::run_in_mode(
            kCFRunLoopDefaultMode,
            std::time::Duration::from_millis(50),
            false,
        );

        da::DASessionUnscheduleFromRunLoop(
            session.0,
            run_loop.as_concrete_TypeRef(),
            kCFRunLoopDefaultMode,
        );
    }

    let mut result = devices.into_inner().map_err(|e| {
        log_error!("devices", "Failed to collect devices: {}", e);
        AppError::new(ErrorCode::Unknown, e).context("Failed to collect devices")
    })?;

    let system_disk = SYSTEM_DISK.get_or_init(get_system_disk);
    if let Some(ref sys_disk) = system_disk {
        for device in &mut result {
            if device.name == *sys_disk || device.name == "disk0" {
                device.is_system = true;
            }
        }
    }

    Ok(result)
}
