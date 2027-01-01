// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Backend validation of the device the frontend asks to write to.

use super::BlockDevice;
use crate::errors::{AppError, ErrorCode};

/// What tells one disk from another between two scans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskIdentity {
    path: String,
    size: u64,
    model: String,
    is_system: bool,
}

impl DiskIdentity {
    pub fn of(device: &BlockDevice) -> Self {
        Self {
            path: device.path.clone(),
            size: device.size,
            model: device.model.clone(),
            is_system: device.is_system,
        }
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Refuses another disk under the same path, and one the system has started to use meanwhile.
    pub fn check_unchanged(&self, now: &Self) -> Result<(), AppError> {
        if self == now {
            return Ok(());
        }
        Err(AppError::new(
            ErrorCode::DeviceChanged,
            format!("the disk was {self:?} when it was confirmed and is now {now:?}"),
        ))
    }
}

/// A block device that passed `select_flash_target`; writers accept nothing else.
#[derive(Debug)]
pub struct FlashTarget(DiskIdentity);

impl FlashTarget {
    pub fn path(&self) -> &str {
        &self.0.path
    }

    pub fn size(&self) -> u64 {
        self.0.size
    }
}

impl AsRef<DiskIdentity> for FlashTarget {
    fn as_ref(&self) -> &DiskIdentity {
        &self.0
    }
}

/// Why a requested target was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetRefusal {
    /// The only refusal worth a rescan.
    NotFound(AppError),
    Refused(AppError),
}

impl TargetRefusal {
    pub fn into_error(self) -> AppError {
        match self {
            Self::NotFound(e) | Self::Refused(e) => e,
        }
    }
}

pub(crate) fn device_not_found_error(path: &str) -> AppError {
    AppError::new(
        ErrorCode::DeviceNotFound,
        format!("{path:?} is not a detected device"),
    )
}

/// Shared by the scan check and the writers' post-open size checks.
pub(crate) fn device_changed_error(path: &str, expected: u64, actual: u64) -> AppError {
    AppError::new(
        ErrorCode::DeviceChanged,
        format!("{path:?} is now {actual} bytes, {expected} bytes were selected"),
    )
}

pub(crate) fn device_read_only_error(path: &str) -> AppError {
    AppError::new(
        ErrorCode::DeviceReadOnly,
        format!("{path:?} is write-protected"),
    )
}

pub(crate) fn invalid_path_error(detail: String) -> AppError {
    AppError::new(ErrorCode::DeviceInvalidPath, detail)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn device_in_use_error(disk_number: u32, detail: &str) -> AppError {
    AppError::new(
        ErrorCode::DeviceInUse,
        format!("disk {disk_number}: {detail}"),
    )
}

/// Write guards for a device already matched by path: size, write protection, system disk.
pub(crate) fn check_target(
    dev: &BlockDevice,
    expected_size: u64,
    allow_system: bool,
) -> Result<(), AppError> {
    let path = &dev.path;
    if expected_size == 0 {
        return Err(invalid_path_error(format!(
            "{path:?}: no device size was selected"
        )));
    }
    if dev.size != expected_size {
        return Err(device_changed_error(path, expected_size, dev.size));
    }
    if dev.is_read_only {
        return Err(device_read_only_error(path));
    }
    if dev.is_system && !allow_system {
        return Err(AppError::new(
            ErrorCode::DeviceSystemBlocked,
            format!("{path:?} is a system disk and system devices are not allowed"),
        ));
    }
    Ok(())
}

fn is_canonical_decimal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_linux_device_path(path: &str) -> bool {
    path.strip_prefix("/dev/")
        .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric()))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn is_macos_device_path(path: &str) -> bool {
    path.strip_prefix("/dev/disk")
        .is_some_and(is_canonical_decimal)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_windows_device_path(path: &str) -> bool {
    path.strip_prefix(r"\\.\PhysicalDrive")
        .is_some_and(is_canonical_decimal)
}

fn is_device_path_form(path: &str) -> bool {
    #[cfg(target_os = "linux")]
    return is_linux_device_path(path);
    #[cfg(target_os = "macos")]
    return is_macos_device_path(path);
    #[cfg(target_os = "windows")]
    return is_windows_device_path(path);
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return {
        let _ = path;
        false
    };
}

/// Match `path` byte-for-byte against a fresh scan and apply the write guards.
pub fn select_flash_target(
    path: &str,
    expected_size: u64,
    devices: &[BlockDevice],
    allow_system: bool,
) -> Result<FlashTarget, TargetRefusal> {
    if !is_device_path_form(path) {
        return Err(TargetRefusal::Refused(invalid_path_error(format!(
            "{path:?}: not a whole-disk device path"
        ))));
    }

    let matches: Vec<&BlockDevice> = devices.iter().filter(|d| d.path == path).collect();
    let device = match matches.as_slice() {
        [] => return Err(TargetRefusal::NotFound(device_not_found_error(path))),
        [device] => *device,
        many => {
            return Err(TargetRefusal::Refused(invalid_path_error(format!(
                "{path:?} matches {} detected devices",
                many.len()
            ))))
        }
    };

    check_target(device, expected_size, allow_system).map_err(TargetRefusal::Refused)?;

    Ok(FlashTarget(DiskIdentity::of(device)))
}

#[cfg(test)]
#[path = "../../../tests/backend/devices/target.rs"]
mod tests;
