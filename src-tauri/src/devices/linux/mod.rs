// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Linux device detection via lsblk.

mod disk;
mod system;

use std::process::Command;

use disk::read_disk;
use system::get_system_disks;

use super::types::BlockDevice;
use crate::errors::{AppError, ErrorCode};
use crate::log_error;

fn scan_failed(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Unknown, why)
}

pub fn get_block_devices() -> Result<Vec<BlockDevice>, AppError> {
    // JSON output parses reliably even when model names contain spaces.
    let output = Command::new("lsblk")
        .args(["-dpJo", "NAME,SIZE,MODEL,RM,HOTPLUG,TRAN", "-b"])
        .output()
        .map_err(|e| {
            log_error!("devices", "Failed to run lsblk: {}", e);
            scan_failed(e).context("Failed to run lsblk")
        })?;

    if !output.status.success() {
        log_error!(
            "devices",
            "lsblk command failed with status: {:?}",
            output.status
        );
        return Err(scan_failed("lsblk command failed"));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let system_disks = get_system_disks();

    let json: serde_json::Value = serde_json::from_str(&stdout)
        .map_err(|e| scan_failed(e).context("Failed to parse lsblk JSON"))?;

    let blockdevices = json["blockdevices"]
        .as_array()
        .ok_or_else(|| scan_failed("Invalid lsblk JSON structure"))?;

    Ok(blockdevices
        .iter()
        .filter_map(|dev| read_disk(dev, &system_disks))
        .collect())
}
