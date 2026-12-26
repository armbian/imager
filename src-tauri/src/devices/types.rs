// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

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
mod tests {
    use super::*;

    fn signals(bus_type: Option<&str>, media_is_removable: bool) -> WindowsDiskSignals<'_> {
        WindowsDiskSignals {
            bus_type,
            is_emmc: (bus_type == Some("SD")).then_some(false),
            descriptor_read: true,
            media_is_removable,
            on_windows_disk: false,
            system_lookup_ok: true,
            has_c_drive: false,
        }
    }

    const REMOVABLE: DiskClass = DiskClass {
        is_removable: true,
        is_system: false,
    };
    const INTERNAL: DiskClass = DiskClass {
        is_removable: false,
        is_system: true,
    };

    #[test]
    fn pcie_reader_on_unknown_bus_is_removable() {
        assert_eq!(
            classify_windows_disk(&signals(Some("Unknown"), true)),
            REMOVABLE
        );
    }

    #[test]
    fn unmapped_bus_fails_closed_unlike_unknown_bus() {
        assert_eq!(classify_windows_disk(&signals(None, true)), INTERNAL);
        assert_eq!(classify_windows_disk(&signals(None, false)), INTERNAL);
        assert_eq!(
            classify_windows_disk(&signals(Some("Unknown"), true)),
            REMOVABLE
        );
    }

    #[test]
    fn unknown_bus_fixed_media_is_system() {
        assert_eq!(
            classify_windows_disk(&signals(Some("Unknown"), false)),
            INTERNAL
        );
    }

    #[test]
    fn nvme_is_system_whatever_the_media_flag() {
        assert_eq!(
            classify_windows_disk(&signals(Some("NVMe"), false)),
            INTERNAL
        );
        assert_eq!(
            classify_windows_disk(&signals(Some("NVMe"), true)),
            INTERNAL
        );
    }

    #[test]
    fn buses_outside_the_allowlist_ignore_the_media_flag() {
        for bus in [
            "UFS",
            "SAS",
            "Spaces",
            "Virtual",
            "FileBacked",
            "iSCSI",
            "Fibre",
            "SCM",
            "1394",
            "SSA",
            "SomethingNew",
        ] {
            assert_eq!(
                classify_windows_disk(&signals(Some(bus), true)),
                INTERNAL,
                "{bus}"
            );
        }
    }

    #[test]
    fn usb_fixed_media_stays_selectable() {
        assert_eq!(
            classify_windows_disk(&signals(Some("USB"), false)),
            DiskClass {
                is_removable: true,
                is_system: false,
            }
        );
    }

    #[test]
    fn usb_hosting_windows_is_system() {
        let s = WindowsDiskSignals {
            on_windows_disk: true,
            ..signals(Some("USB"), false)
        };
        assert!(classify_windows_disk(&s).is_system);
    }

    #[test]
    fn sd_card_is_removable() {
        assert_eq!(classify_windows_disk(&signals(Some("SD"), true)), REMOVABLE);
    }

    #[test]
    fn sd_bus_fixed_media_is_system() {
        assert_eq!(classify_windows_disk(&signals(Some("SD"), false)), INTERNAL);
    }

    #[test]
    fn emmc_or_unknown_class_on_sd_bus_is_system_whatever_the_media_flag() {
        for is_emmc in [Some(true), None] {
            for media_is_removable in [true, false] {
                let s = WindowsDiskSignals {
                    is_emmc,
                    ..signals(Some("SD"), media_is_removable)
                };
                assert_eq!(classify_windows_disk(&s), INTERNAL, "{is_emmc:?}");
            }
        }
    }

    #[test]
    fn only_a_named_sd_class_is_a_card() {
        for (ids, expected) in [
            ("SD\\CLASS_MMC\0\0", Some(true)),
            ("SD\\CLASS_STORAGE\0sd\\class_mmc\0\0", Some(true)),
            ("SD\\CLASS_STORAGE\0\0", Some(false)),
            ("PCI\\OTHER\0sd\\class_storage\0\0", Some(false)),
            ("SD\\CLASS_STORAGE2\0\0", None),
            ("PCI\\VEN_10EC&CC_0805\0\0", None),
            ("\0\0", None),
            ("", None),
        ] {
            let utf16: Vec<u16> = ids.encode_utf16().collect();
            assert_eq!(emmc_from_compatible_ids(&utf16), expected, "{ids:?}");
        }
    }

    #[test]
    fn c_drive_overrides_sd_bus() {
        let s = WindowsDiskSignals {
            has_c_drive: true,
            ..signals(Some("SD"), true)
        };
        assert!(classify_windows_disk(&s).is_system);
    }

    #[test]
    fn windows_disk_overrides_sd_bus() {
        let s = WindowsDiskSignals {
            on_windows_disk: true,
            ..signals(Some("SD"), true)
        };
        assert!(classify_windows_disk(&s).is_system);
    }

    #[test]
    fn c_drive_overrides_removable_media() {
        let s = WindowsDiskSignals {
            has_c_drive: true,
            ..signals(Some("Unknown"), true)
        };
        assert!(classify_windows_disk(&s).is_system);
    }

    #[test]
    fn raid_fixed_media_is_system() {
        assert_eq!(
            classify_windows_disk(&signals(Some("RAID"), false)),
            INTERNAL
        );
    }

    #[test]
    fn failed_system_lookup_disables_the_media_flag() {
        for bus in [Some("Unknown"), None, Some("SCSI")] {
            let s = WindowsDiskSignals {
                system_lookup_ok: false,
                ..signals(bus, true)
            };
            assert_eq!(classify_windows_disk(&s), INTERNAL, "{bus:?}");
        }
    }

    #[test]
    fn failed_system_lookup_keeps_usb_and_sd_rules() {
        for (bus, media_is_removable) in [("USB", false), ("SD", true)] {
            let s = WindowsDiskSignals {
                system_lookup_ok: false,
                ..signals(Some(bus), media_is_removable)
            };
            assert_eq!(classify_windows_disk(&s), REMOVABLE, "{bus}");
        }
    }

    #[test]
    fn unread_descriptor_is_system_even_with_removable_media() {
        let s = WindowsDiskSignals {
            descriptor_read: false,
            ..signals(None, true)
        };
        assert_eq!(classify_windows_disk(&s), INTERNAL);
    }

    #[test]
    fn sata_with_removable_media_is_removable() {
        assert_eq!(
            classify_windows_disk(&signals(Some("SATA"), true)),
            REMOVABLE
        );
    }

    #[test]
    fn allowlist_matches_normalized_bus_names() {
        for raw in ["Unknown", "SCSI", "ATA", "ATAPI", "SATA", "RAID"] {
            let normalized = normalize_bus_type(raw).expect("non-empty");
            assert!(
                REMOVABLE_MEDIA_BUSES.contains(&normalized.as_str()),
                "{raw} -> {normalized}"
            );
        }
        for raw in [
            "NVMe", "NVMe-oF", "UFS", "SAS", "USB", "SD", "MMC", "Spaces", "Virtual",
        ] {
            let normalized = normalize_bus_type(raw).expect("non-empty");
            assert!(
                !REMOVABLE_MEDIA_BUSES.contains(&normalized.as_str()),
                "{raw} -> {normalized}"
            );
        }
    }

    #[test]
    fn allowlisted_bus_hosting_windows_is_system() {
        let s = WindowsDiskSignals {
            on_windows_disk: true,
            ..signals(Some("Unknown"), true)
        };
        assert!(classify_windows_disk(&s).is_system);
    }

    #[test]
    fn usb_with_c_drive_is_system() {
        let s = WindowsDiskSignals {
            has_c_drive: true,
            ..signals(Some("USB"), false)
        };
        assert!(classify_windows_disk(&s).is_system);
    }

    fn extents_buffer(count: u32, extents: &[(u32, u64)]) -> Vec<u8> {
        let mut buffer = vec![0u8; DISK_EXTENTS_HEADER_SIZE + extents.len() * DISK_EXTENT_SIZE];
        buffer[..4].copy_from_slice(&count.to_le_bytes());
        for (j, (disk, start)) in extents.iter().enumerate() {
            let base = DISK_EXTENTS_HEADER_SIZE + j * DISK_EXTENT_SIZE;
            buffer[base..base + 4].copy_from_slice(&disk.to_le_bytes());
            buffer[base + 8..base + 16].copy_from_slice(&start.to_le_bytes());
        }
        buffer
    }

    fn parsed(buffer: &[u8], returned: u32) -> Vec<(u32, u64)> {
        parse_disk_extents(buffer, returned)
            .iter()
            .map(|e| (e.disk_number, e.starting_offset))
            .collect()
    }

    #[test]
    fn every_extent_returns_its_disk_and_start() {
        for extents in [
            vec![(2, 1_048_576)],
            vec![(0, 16_777_216), (4, 0), (7, 5_000_000_000)],
        ] {
            let buffer = extents_buffer(extents.len() as u32, &extents);
            assert_eq!(parsed(&buffer, buffer.len() as u32), extents);
        }
    }

    #[test]
    fn count_beyond_returned_bytes_is_clamped() {
        let buffer = extents_buffer(5, &[(1, 10), (2, 20), (3, 30)]);
        assert_eq!(
            parsed(&buffer, buffer.len() as u32),
            vec![(1, 10), (2, 20), (3, 30)]
        );
        let partial = (DISK_EXTENTS_HEADER_SIZE + DISK_EXTENT_SIZE + DISK_EXTENT_SIZE / 2) as u32;
        assert_eq!(parsed(&buffer, partial), vec![(1, 10)]);
    }

    #[test]
    fn empty_or_short_extents_buffer_returns_nothing() {
        assert!(parsed(&[], 0).is_empty());
        assert!(parsed(&[1, 0, 0, 0], 4).is_empty());
        let header_only = extents_buffer(3, &[]);
        assert!(parsed(&header_only, header_only.len() as u32).is_empty());
    }

    const GIB: u64 = 1 << 30;
    const OTHER_ATTRIBUTES: u64 = 1;

    fn layout_buffer(style: u32, partitions: &[([u8; 16], u64, u64)]) -> Vec<u8> {
        let mut layout =
            vec![0u8; DRIVE_LAYOUT_HEADER_SIZE + partitions.len() * PARTITION_ENTRY_SIZE];
        layout[..4].copy_from_slice(&style.to_le_bytes());
        layout[DRIVE_LAYOUT_COUNT_OFFSET..][..4]
            .copy_from_slice(&(partitions.len() as u32).to_le_bytes());
        for (i, (kind, start, attributes)) in partitions.iter().enumerate() {
            let entry = &mut layout[DRIVE_LAYOUT_HEADER_SIZE + i * PARTITION_ENTRY_SIZE..];
            entry[PARTITION_START_OFFSET..][..8].copy_from_slice(&start.to_le_bytes());
            entry[PARTITION_GPT_TYPE_OFFSET..][..16].copy_from_slice(kind);
            entry[PARTITION_GPT_ATTRIBUTES_OFFSET..][..8]
                .copy_from_slice(&attributes.to_le_bytes());
        }
        layout
    }

    #[test]
    fn read_only_mark_is_cleared_only_where_the_write_goes() {
        let locked = GPT_READ_ONLY | OTHER_ATTRIBUTES;
        let mut layout = layout_buffer(
            PARTITION_STYLE_GPT,
            &[
                (GPT_BASIC_DATA_TYPE, 32_768, locked),
                (GPT_BASIC_DATA_TYPE, 65_536, OTHER_ATTRIBUTES),
                ([7; 16], 131_072, locked),
                (GPT_BASIC_DATA_TYPE, GIB, locked),
            ],
        );
        let before = layout.clone();
        assert_eq!(clear_read_only_partitions(&mut layout, GIB), 1);

        let first = &layout[DRIVE_LAYOUT_HEADER_SIZE..][..PARTITION_ENTRY_SIZE];
        assert_eq!(
            read_u64_le(first, PARTITION_GPT_ATTRIBUTES_OFFSET),
            OTHER_ATTRIBUTES
        );
        assert_eq!(first[PARTITION_REWRITE_OFFSET], 1);
        let rest = DRIVE_LAYOUT_HEADER_SIZE + PARTITION_ENTRY_SIZE;
        assert_eq!(layout[rest..], before[rest..]);
        assert_eq!(clear_read_only_partitions(&mut layout, GIB), 0);
    }

    #[test]
    fn layouts_without_gpt_or_cut_short_are_left_alone() {
        let entry = (GPT_BASIC_DATA_TYPE, 0, GPT_READ_ONLY);
        let mbr = layout_buffer(0, &[entry]);
        let full = layout_buffer(PARTITION_STYLE_GPT, &[entry, entry]);
        for source in [&mbr[..], &full[..full.len() - 1], &full[..20], &[]] {
            let mut layout = source.to_vec();
            assert_eq!(clear_read_only_partitions(&mut layout, GIB), 0);
            assert_eq!(layout, source);
        }
    }

    #[test]
    fn only_an_explicit_write_protect_answer_locks_a_disk() {
        assert!(is_write_protected(Err(ERROR_WRITE_PROTECT)));
        for writability in [Ok(()), Err(1), Err(5), Err(21), Err(50), Err(1117)] {
            assert!(!is_write_protected(writability), "{writability:?}");
        }
    }

    fn geometry_buffer(len: usize, media_type: i32, size: u64, sector_size: u32) -> Vec<u8> {
        let mut buffer = vec![0xAAu8; len];
        let mt = DISK_GEOMETRY_MEDIA_TYPE_OFFSET;
        let ss = DISK_GEOMETRY_BYTES_PER_SECTOR_OFFSET;
        let sz = DISK_GEOMETRY_EX_SIZE_OFFSET;
        if len >= DISK_GEOMETRY_EX_MIN_SIZE {
            buffer[mt..mt + mem::size_of::<i32>()].copy_from_slice(&media_type.to_le_bytes());
            buffer[ss..ss + mem::size_of::<u32>()].copy_from_slice(&sector_size.to_le_bytes());
            buffer[sz..sz + mem::size_of::<u64>()].copy_from_slice(&size.to_le_bytes());
        }
        buffer
    }

    const REMOVABLE_MEDIA_TYPE: i32 = 11;
    const CARD_SIZE: u64 = 63_864_569_856;
    const SECTOR_SIZE: u32 = 512;

    #[test]
    fn geometry_shorter_than_disk_size_end_is_none() {
        let buffer = geometry_buffer(256, REMOVABLE_MEDIA_TYPE, CARD_SIZE, SECTOR_SIZE);
        assert_eq!(DISK_GEOMETRY_EX_MIN_SIZE, 32);
        for len in 0..DISK_GEOMETRY_EX_MIN_SIZE {
            assert_eq!(parse_disk_geometry_ex(&buffer, len as u32), None, "{len}");
            assert_eq!(
                parse_disk_geometry_ex(&buffer[..len], u32::MAX),
                None,
                "{len}"
            );
        }
    }

    #[test]
    fn geometry_of_exactly_32_bytes_parses_without_tail() {
        let buffer = geometry_buffer(256, REMOVABLE_MEDIA_TYPE, CARD_SIZE, SECTOR_SIZE);
        let expected = Some((REMOVABLE_MEDIA_TYPE, CARD_SIZE, SECTOR_SIZE));
        assert_eq!(parse_disk_geometry_ex(&buffer, 32), expected);
        assert_eq!(parse_disk_geometry_ex(&buffer[..32], 32), expected);
    }

    #[test]
    fn geometry_full_buffer_reads_fields_at_their_offsets() {
        let buffer = geometry_buffer(256, -3, u64::MAX - 7, 4096);
        assert_eq!(
            parse_disk_geometry_ex(&buffer, buffer.len() as u32),
            Some((-3, u64::MAX - 7, 4096))
        );
        let buffer = geometry_buffer(256, 12, CARD_SIZE, SECTOR_SIZE);
        assert_eq!(
            parse_disk_geometry_ex(&buffer, u32::MAX),
            Some((12, CARD_SIZE, SECTOR_SIZE))
        );
    }
}
