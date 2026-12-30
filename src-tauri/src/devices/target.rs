// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Backend validation of the device the frontend asks to write to.

use super::BlockDevice;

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
    pub fn check_unchanged(&self, now: &Self) -> Result<(), String> {
        if self == now {
            return Ok(());
        }
        Err(format!(
            "{TAG_CHANGED} the disk was {self:?} when it was confirmed and is now {now:?}"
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

pub(crate) const TAG_INVALID_PATH: &str = "[DEVICE_INVALID_PATH]";
pub(crate) const TAG_NOT_FOUND: &str = "[DEVICE_NOT_FOUND]";
pub(crate) const TAG_CHANGED: &str = "[DEVICE_CHANGED]";
pub(crate) const TAG_READ_ONLY: &str = "[DEVICE_READ_ONLY]";
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const TAG_IN_USE: &str = "[DEVICE_IN_USE]";
pub(crate) const TAG_SYSTEM_BLOCKED: &str = "[DEVICE_SYSTEM_BLOCKED]";

/// Why a requested target was refused, as the tagged string the frontend maps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetRefusal {
    /// The only refusal worth a rescan.
    NotFound(String),
    Refused(String),
}

impl TargetRefusal {
    pub fn into_message(self) -> String {
        match self {
            Self::NotFound(msg) | Self::Refused(msg) => msg,
        }
    }
}

pub(crate) fn device_not_found_error(path: &str) -> String {
    format!("{TAG_NOT_FOUND} {path:?} is not a detected device")
}

/// Shared by the scan check and the writers' post-open size checks.
pub(crate) fn device_changed_error(path: &str, expected: u64, actual: u64) -> String {
    format!("{TAG_CHANGED} {path:?} is now {actual} bytes, {expected} bytes were selected")
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn device_in_use_error(disk_number: u32, detail: &str) -> String {
    format!("{TAG_IN_USE} disk {disk_number}: {detail}")
}

/// Write guards for a device already matched by path: size, write protection, system disk.
pub(crate) fn check_target(
    dev: &BlockDevice,
    expected_size: u64,
    allow_system: bool,
) -> Result<(), String> {
    let path = &dev.path;
    if expected_size == 0 {
        return Err(format!(
            "{TAG_INVALID_PATH} {path:?}: no device size was selected"
        ));
    }
    if dev.size != expected_size {
        return Err(device_changed_error(path, expected_size, dev.size));
    }
    if dev.is_read_only {
        return Err(format!("{TAG_READ_ONLY} {path:?} is write-protected"));
    }
    if dev.is_system && !allow_system {
        return Err(format!(
            "{TAG_SYSTEM_BLOCKED} {path:?} is a system disk and system devices are not allowed"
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
        return Err(TargetRefusal::Refused(format!(
            "{TAG_INVALID_PATH} {path:?}: not a whole-disk device path"
        )));
    }

    let matches: Vec<&BlockDevice> = devices.iter().filter(|d| d.path == path).collect();
    let device = match matches.as_slice() {
        [] => return Err(TargetRefusal::NotFound(device_not_found_error(path))),
        [device] => *device,
        many => {
            return Err(TargetRefusal::Refused(format!(
                "{TAG_INVALID_PATH} {path:?} matches {} detected devices",
                many.len()
            )))
        }
    };

    check_target(device, expected_size, allow_system).map_err(TargetRefusal::Refused)?;

    Ok(FlashTarget(DiskIdentity::of(device)))
}

#[cfg(test)]
#[path = "../../../tests/backend/devices/target.rs"]
mod tests;
