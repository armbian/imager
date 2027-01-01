// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Platform-specific block device detection.

pub(crate) mod target;
mod types;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "windows")]
mod windows;

pub(crate) use target::{device_changed_error, invalid_path_error};
pub use target::{select_flash_target, FlashTarget, TargetRefusal};
pub use types::BlockDevice;

#[cfg(target_os = "macos")]
pub use macos::get_block_devices;

#[cfg(target_os = "linux")]
pub use linux::get_block_devices;

#[cfg(target_os = "windows")]
pub(crate) use target::{device_in_use_error, device_read_only_error};
#[cfg(target_os = "windows")]
pub(crate) use types::{
    clear_read_only_partitions, parse_disk_geometry_ex, DiskExtent, DRIVE_LAYOUT_HEADER_SIZE,
    PARTITION_ENTRY_SIZE,
};

#[cfg(target_os = "windows")]
pub use windows::get_block_devices;
#[cfg(target_os = "windows")]
pub(crate) use windows::{disk_number_of, opened_disk_is_write_protected, volume_extents};
