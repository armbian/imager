// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Device types and shared helpers for block device representation.

use std::mem;

use serde::{Deserialize, Serialize};

/// Represents a block device (disk) on the system
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockDevice {
    /// Device path (e.g., /dev/sda, /dev/disk2, \\.\PhysicalDrive1)
    pub path: String,
    /// Device name (e.g., sda, disk2)
    pub name: String,
    /// Size in bytes
    pub size: u64,
    /// Human-readable size (e.g., "32 GB")
    pub size_formatted: String,
    /// Device model/name
    pub model: String,
    /// Whether the device is removable (USB, SD card)
    pub is_removable: bool,
    /// Whether this is a system disk (contains OS)
    pub is_system: bool,
    /// Bus type (e.g., "USB", "SD", "SATA", "NVMe", "SAS")
    pub bus_type: Option<String>,
    /// Whether the device is read-only (e.g., SD card with write-protect lock)
    pub is_read_only: bool,
}

/// Normalize a platform transport/protocol string into a canonical bus type; None if empty.
pub fn normalize_bus_type(transport: &str) -> Option<String> {
    if transport.is_empty() {
        return None;
    }

    let upper = transport.to_uppercase();

    if upper.contains("SECURE DIGITAL") || upper == "SD" || upper == "MMC" {
        Some("SD".to_string())
    } else if upper.contains("USB") {
        Some("USB".to_string())
    } else if upper.contains("NVME") {
        Some("NVMe".to_string())
    } else if upper.contains("SATA") || upper == "ATA" || upper == "ATAPI" {
        Some("SATA".to_string())
    } else if upper.contains("SAS") {
        Some("SAS".to_string())
    } else {
        Some(transport.to_string())
    }
}

/// Detect an SD card from a model/media name by matching SDXC/SDHC/SD Card markers.
#[allow(dead_code)]
pub fn detect_sd_from_name(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    if lower.contains("sdxc") || lower.contains("sdhc") || lower.contains("sd card") {
        Some("SD".to_string())
    } else {
        None
    }
}

/// Normalized bus types on which a built-in card reader can report removable media.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const REMOVABLE_MEDIA_BUSES: &[&str] = &["Unknown", "SCSI", "SATA", "RAID"];

/// Signals gathered for one Windows physical disk.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
pub struct WindowsDiskSignals<'a> {
    pub bus_type: Option<&'a str>,
    /// Read only on the SD bus; None when Windows does not say, and then the disk is not a card.
    pub is_emmc: Option<bool>,
    pub descriptor_read: bool,
    pub media_is_removable: bool,
    pub on_windows_disk: bool,
    pub system_lookup_ok: bool,
    pub has_c_drive: bool,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskClass {
    pub is_removable: bool,
    pub is_system: bool,
}

/// Decide removable/system for a Windows disk; anything not proven removable is system.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn classify_windows_disk(s: &WindowsDiskSignals) -> DiskClass {
    let is_usb = s.bus_type == Some("USB");
    // Without firmware data Windows calls a soldered eMMC removable, so the flag alone is not enough.
    let is_sd_card = s.bus_type == Some("SD") && s.is_emmc == Some(false) && s.media_is_removable;
    // None is a bus code newer than our table: fail closed.
    let bus_trusts_media_flag = s
        .bus_type
        .is_some_and(|bus| REMOVABLE_MEDIA_BUSES.contains(&bus));
    let removable_media_counts =
        s.descriptor_read && s.media_is_removable && bus_trusts_media_flag && s.system_lookup_ok;

    let is_removable = is_usb || is_sd_card || removable_media_counts;
    let is_system = !is_removable || s.on_windows_disk || s.has_c_drive;

    DiskClass {
        is_removable,
        is_system,
    }
}

// Compatible IDs matched by sdstor.inf, the Windows SD storage driver.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const SD_CARD_ID: &str = r"SD\CLASS_STORAGE";
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const MMC_ID: &str = r"SD\CLASS_MMC";

/// Tell an eMMC from an SD card by its NUL-separated compatible IDs; None when they name neither.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn emmc_from_compatible_ids(ids: &[u16]) -> Option<bool> {
    let lists = |wanted: &str| {
        ids.split(|&c| c == 0)
            .any(|id| String::from_utf16_lossy(id).eq_ignore_ascii_case(wanted))
    };
    if lists(MMC_ID) {
        Some(true)
    } else {
        lists(SD_CARD_ID).then_some(false)
    }
}

// VOLUME_DISK_EXTENTS layout
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DISK_EXTENTS_HEADER_SIZE: usize = 8; // u32 count + 4 padding
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DISK_EXTENT_SIZE: usize = 24; // DISK_EXTENT: u32 + pad + u64 + u64

const DISK_EXTENT_START_OFFSET: usize = 8;

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskExtent {
    pub disk_number: u32,
    pub starting_offset: u64,
}

// Count is clamped to the returned bytes: multi-extent volumes would read out of bounds (#136).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn parse_disk_extents(buffer: &[u8], bytes_returned: u32) -> Vec<DiskExtent> {
    if buffer.len() < DISK_EXTENTS_HEADER_SIZE {
        return Vec::new();
    }
    let count = read_u32_le(buffer, 0) as usize;
    let usable = (bytes_returned as usize).min(buffer.len());
    let count = count.min(usable.saturating_sub(DISK_EXTENTS_HEADER_SIZE) / DISK_EXTENT_SIZE);

    (0..count)
        .map(|j| {
            let extent = DISK_EXTENTS_HEADER_SIZE + j * DISK_EXTENT_SIZE;
            DiskExtent {
                disk_number: read_u32_le(buffer, extent),
                starting_offset: read_u64_le(buffer, extent + DISK_EXTENT_START_OFFSET),
            }
        })
        .collect()
}

// DRIVE_LAYOUT_INFORMATION_EX layout, pinned to windows-sys in windows/mod.rs
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DRIVE_LAYOUT_COUNT_OFFSET: usize = 4;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DRIVE_LAYOUT_HEADER_SIZE: usize = 48;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const PARTITION_ENTRY_SIZE: usize = 144;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const PARTITION_START_OFFSET: usize = 8;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const PARTITION_REWRITE_OFFSET: usize = 28;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const PARTITION_GPT_TYPE_OFFSET: usize = 32;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const PARTITION_GPT_ATTRIBUTES_OFFSET: usize = 64;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const PARTITION_STYLE_GPT: u32 = 1;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const GPT_READ_ONLY: u64 = 1 << 60;

// Bit 60 means read-only only for this type: ebd0a0a2-b9e5-4433-87c0-68b6b72699c7.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const GPT_BASIC_DATA_TYPE: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];

/// Clear the read-only mark of the partitions the write reaches; returns how many had it.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn clear_read_only_partitions(layout: &mut [u8], write_len: u64) -> usize {
    if layout.len() < DRIVE_LAYOUT_HEADER_SIZE || read_u32_le(layout, 0) != PARTITION_STYLE_GPT {
        return 0;
    }
    let count = read_u32_le(layout, DRIVE_LAYOUT_COUNT_OFFSET) as usize;

    let (entries, _) = layout[DRIVE_LAYOUT_HEADER_SIZE..].as_chunks_mut::<PARTITION_ENTRY_SIZE>();

    // Sent back to Windows whole, so a reply cut short must stay untouched.
    let Some(entries) = entries.get_mut(..count) else {
        return 0;
    };

    let mut cleared = 0;
    for entry in entries {
        let attributes = read_u64_le(entry, PARTITION_GPT_ATTRIBUTES_OFFSET);
        let is_basic_data = entry[PARTITION_GPT_TYPE_OFFSET..].starts_with(&GPT_BASIC_DATA_TYPE);
        let is_reached = read_u64_le(entry, PARTITION_START_OFFSET) < write_len;
        if !is_basic_data || !is_reached || attributes & GPT_READ_ONLY == 0 {
            continue;
        }
        entry[PARTITION_GPT_ATTRIBUTES_OFFSET..][..mem::size_of::<u64>()]
            .copy_from_slice(&(attributes & !GPT_READ_ONLY).to_le_bytes());
        entry[PARTITION_REWRITE_OFFSET] = 1;
        cleared += 1;
    }
    cleared
}

// Callers bound-check the offset first.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn read_u32_le(buffer: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buffer[offset],
        buffer[offset + 1],
        buffer[offset + 2],
        buffer[offset + 3],
    ])
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn read_i32_le(buffer: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        buffer[offset],
        buffer[offset + 1],
        buffer[offset + 2],
        buffer[offset + 3],
    ])
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn read_u64_le(buffer: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        buffer[offset],
        buffer[offset + 1],
        buffer[offset + 2],
        buffer[offset + 3],
        buffer[offset + 4],
        buffer[offset + 5],
        buffer[offset + 6],
        buffer[offset + 7],
    ])
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const ERROR_WRITE_PROTECT: u32 = 19;

/// Any other failure says nothing about the lock, so the disk stays selectable.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn is_write_protected(writability: Result<(), u32>) -> bool {
    writability == Err(ERROR_WRITE_PROTECT)
}

// DISK_GEOMETRY_EX layout, pinned to windows-sys in windows.rs
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DISK_GEOMETRY_MEDIA_TYPE_OFFSET: usize = 8;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DISK_GEOMETRY_BYTES_PER_SECTOR_OFFSET: usize = 20;
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DISK_GEOMETRY_EX_SIZE_OFFSET: usize = 24;
// Ends at DiskSize, before optional partition and detection data.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const DISK_GEOMETRY_EX_MIN_SIZE: usize = DISK_GEOMETRY_EX_SIZE_OFFSET + mem::size_of::<u64>();

/// Read (MediaType, DiskSize, BytesPerSector) from an IOCTL_DISK_GET_DRIVE_GEOMETRY_EX reply.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn parse_disk_geometry_ex(
    buffer: &[u8],
    bytes_returned: u32,
) -> Option<(i32, u64, u32)> {
    let usable = (bytes_returned as usize).min(buffer.len());
    if usable < DISK_GEOMETRY_EX_MIN_SIZE {
        return None;
    }
    let media_type = read_i32_le(buffer, DISK_GEOMETRY_MEDIA_TYPE_OFFSET);
    let size = read_u64_le(buffer, DISK_GEOMETRY_EX_SIZE_OFFSET);
    let sector_size = read_u32_le(buffer, DISK_GEOMETRY_BYTES_PER_SECTOR_OFFSET);
    Some((media_type, size, sector_size))
}

#[cfg(test)]
#[path = "../../../tests/backend/devices/types.rs"]
mod tests;
