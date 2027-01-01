// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Igor Pecovnik, igor@armbian.com

mod common;

use std::io::{Cursor, Read};

use armbian_write_conf::{
    boot_partition_has_file, verify_boot_partition_layout, write_file_into_boot_partition,
    WriteConfError,
};
use tempfile::tempdir;

const MIB: u64 = 1024 * 1024;
const SECTOR: u64 = 512;
const NAME: &str = "armbian-preset.conf";
const PRESET: &[u8] = b"PRESET_USER_NAME=\"tester\"\n";

const MODE: u16 = 0o600;

const EFI_GUID: [u8; 16] = [
    0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B,
];
const LINUX_FS_GUID: [u8; 16] = [
    0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4,
];

fn fat_bytes(size: u64) -> Vec<u8> {
    let mut cur = Cursor::new(vec![0u8; size as usize]);
    fatfs::format_volume(&mut cur, fatfs::FormatVolumeOptions::new()).unwrap();
    cur.into_inner()
}

/// btrfs superblock magic at 0x10040.
fn btrfs_bytes(size: u64) -> Vec<u8> {
    let mut b = vec![0u8; size as usize];
    b[0x10040..0x10048].copy_from_slice(b"_BHRfS_M");
    b
}

/// A LUKS2 header: "LUKS\xba\xbe" at byte 0.
fn luks_bytes(size: u64) -> Vec<u8> {
    let mut b = vec![0u8; size as usize];
    b[..6].copy_from_slice(b"LUKS\xba\xbe");
    b
}

/// GPT: the partitions in order as (name, type, bytes). Returns the disk and the offsets.
fn gpt_image(parts: &[(&str, [u8; 16], Vec<u8>)]) -> (Vec<u8>, Vec<u64>) {
    let used: u64 = parts.iter().map(|p| p.2.len() as u64).sum();
    let mut cur = Cursor::new(vec![0u8; (used + 2 * MIB) as usize]);
    let mut gpt = gptman::GPT::new_from(&mut cur, SECTOR, [0x11; 16]).unwrap();
    let mut lba = MIB / SECTOR;
    let mut offsets = Vec::new();
    for (i, (name, kind, bytes)) in parts.iter().enumerate() {
        let sectors = bytes.len() as u64 / SECTOR;
        gpt[i as u32 + 1] = gptman::GPTPartitionEntry {
            partition_type_guid: *kind,
            unique_partition_guid: [0x22 + i as u8; 16],
            starting_lba: lba,
            ending_lba: lba + sectors - 1,
            attribute_bits: 0,
            partition_name: (*name).into(),
        };
        offsets.push(lba * SECTOR);
        lba += sectors;
    }
    gpt.write_into(&mut cur).unwrap();
    let mut disk = cur.into_inner();
    for ((_, _, bytes), offset) in parts.iter().zip(&offsets) {
        disk[*offset as usize..*offset as usize + bytes.len()].copy_from_slice(bytes);
    }
    (disk, offsets)
}

/// MBR: Linux partitions in order. Returns the disk and the offsets.
fn mbr_image(parts: &[Vec<u8>]) -> (Vec<u8>, Vec<u64>) {
    let used: u64 = parts.iter().map(|p| p.len() as u64).sum();
    let mut disk = vec![0u8; (MIB + used) as usize];
    let mut offset = MIB;
    let mut offsets = Vec::new();
    for (i, bytes) in parts.iter().enumerate() {
        let entry = &mut disk[0x1be + 16 * i..0x1be + 16 * (i + 1)];
        entry[4] = 0x83;
        entry[8..12].copy_from_slice(&((offset / SECTOR) as u32).to_le_bytes());
        entry[12..16].copy_from_slice(&((bytes.len() as u64 / SECTOR) as u32).to_le_bytes());
        disk[offset as usize..offset as usize + bytes.len()].copy_from_slice(bytes);
        offsets.push(offset);
        offset += bytes.len() as u64;
    }
    disk[510] = 0x55;
    disk[511] = 0xaa;
    (disk, offsets)
}

fn fat_read(image: &std::path::Path, offset: u64, len: u64) -> Vec<u8> {
    let disk = std::fs::read(image).unwrap();
    let part = Cursor::new(disk[offset as usize..(offset + len) as usize].to_vec());
    let fs = fatfs::FileSystem::new(part, fatfs::FsOptions::new()).unwrap();
    let mut back = Vec::new();
    fs.root_dir()
        .open_file(NAME)
        .unwrap()
        .read_to_end(&mut back)
        .unwrap();
    back
}

#[test]
fn uefi_btrfs_root_gets_the_preset_on_the_efi_partition() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let (disk, offsets) = gpt_image(&[
        ("efi", EFI_GUID, fat_bytes(8 * MIB)),
        ("rootfs", LINUX_FS_GUID, btrfs_bytes(8 * MIB)),
    ]);
    std::fs::write(&image, disk).unwrap();

    let report = write_file_into_boot_partition(&image, NAME, PRESET, MODE).unwrap();

    assert_eq!(report.scheme, "GPT");
    assert_eq!(report.partition_offset, offsets[0]);
    assert!(report.validated);
    assert_eq!(fat_read(&image, offsets[0], 8 * MIB), PRESET);
}

#[test]
fn a_second_write_replaces_the_preset_on_fat() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let (disk, offsets) = gpt_image(&[
        ("efi", EFI_GUID, fat_bytes(8 * MIB)),
        ("rootfs", LINUX_FS_GUID, luks_bytes(8 * MIB)),
    ]);
    std::fs::write(&image, disk).unwrap();

    write_file_into_boot_partition(&image, NAME, &[PRESET, PRESET].concat(), MODE).unwrap();
    write_file_into_boot_partition(&image, NAME, PRESET, MODE).unwrap();

    assert_eq!(fat_read(&image, offsets[0], 8 * MIB), PRESET);
}

#[test]
fn luks_root_gets_the_preset_on_the_ext4_boot_partition() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    // The rootfs is the largest Linux partition.
    let (disk, offsets) = mbr_image(&[common::ext4_bytes(16 * MIB, |_| {}), luks_bytes(32 * MIB)]);
    std::fs::write(&image, disk).unwrap();

    let report = write_file_into_boot_partition(&image, NAME, PRESET, MODE).unwrap();

    assert_eq!(report.scheme, "MBR");
    assert_eq!(report.partition_offset, offsets[0]);
    assert_eq!(
        common::read_back(&image, offsets[0], "/armbian-preset.conf"),
        PRESET
    );
    common::assert_e2fsck_clean(&image, offsets[0]);
}

#[test]
fn no_boot_partition_is_refused() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let (disk, _) = mbr_image(&[btrfs_bytes(8 * MIB)]);
    std::fs::write(&image, &disk).unwrap();

    let err = write_file_into_boot_partition(&image, NAME, PRESET, MODE).unwrap_err();

    assert!(matches!(err, WriteConfError::NoBootPartition(_)), "{err}");
    assert_eq!(std::fs::read(&image).unwrap(), disk);
}

#[test]
fn a_path_is_not_a_file_name() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let (disk, _) = mbr_image(&[btrfs_bytes(8 * MIB)]);
    std::fs::write(&image, disk).unwrap();

    assert!(write_file_into_boot_partition(&image, "root/x", PRESET, MODE).is_err());
    assert!(write_file_into_boot_partition(&image, "", PRESET, MODE).is_err());
}

const MARKER: &str = "armbian-preset.supported";

#[test]
fn the_marker_probe_finds_a_file_on_the_fat_boot_partition() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let (disk, _) = gpt_image(&[
        ("efi", EFI_GUID, fat_bytes(8 * MIB)),
        ("rootfs", LINUX_FS_GUID, btrfs_bytes(8 * MIB)),
    ]);
    std::fs::write(&image, &disk).unwrap();

    assert!(!boot_partition_has_file(&image, MARKER).unwrap());
    // Read-only: the probe does not change the image.
    assert_eq!(std::fs::read(&image).unwrap(), disk);

    write_file_into_boot_partition(&image, MARKER, b"1\n", MODE).unwrap();
    assert!(boot_partition_has_file(&image, MARKER).unwrap());
}

#[test]
fn the_marker_probe_finds_a_file_on_the_ext4_boot_partition() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let (disk, _) = mbr_image(&[common::ext4_bytes(16 * MIB, |_| {}), luks_bytes(32 * MIB)]);
    std::fs::write(&image, disk).unwrap();

    assert!(!boot_partition_has_file(&image, MARKER).unwrap());
    write_file_into_boot_partition(&image, MARKER, b"1\n", MODE).unwrap();
    assert!(boot_partition_has_file(&image, MARKER).unwrap());
}

#[test]
fn the_marker_probe_without_a_boot_partition_is_an_error() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let (disk, _) = mbr_image(&[btrfs_bytes(8 * MIB)]);
    std::fs::write(&image, disk).unwrap();

    let err = boot_partition_has_file(&image, MARKER).unwrap_err();
    assert!(matches!(err, WriteConfError::NoBootPartition(_)), "{err}");
}

#[test]
fn a_small_ext4_boot_partition_is_refused_before_the_write() {
    let directory = tempdir().unwrap();
    let boot = directory.path().join("boot.img");
    // As on Armbian boards with a 256 MB /boot: mke2fs gives those 1 KiB blocks.
    if common::mkfs_ext4_with(&boot, 64 * MIB, &["-b", "1024"]).is_none() {
        return;
    }
    let image = directory.path().join("disk.img");
    let (disk, _) = mbr_image(&[std::fs::read(&boot).unwrap(), luks_bytes(96 * MIB)]);
    std::fs::write(&image, &disk).unwrap();

    assert!(verify_boot_partition_layout(&image).is_err());
    assert!(write_file_into_boot_partition(&image, NAME, PRESET, MODE).is_err());
    assert!(std::fs::read(&image).unwrap() == disk);
}

#[test]
fn both_kinds_of_boot_partition_pass_the_layout_check() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    for boot in [fat_bytes(8 * MIB), common::ext4_bytes(16 * MIB, |_| {})] {
        let (disk, _) = mbr_image(&[boot, luks_bytes(32 * MIB)]);
        std::fs::write(&image, disk).unwrap();
        verify_boot_partition_layout(&image).unwrap();
    }
}

#[test]
fn a_damaged_ext4_rootfs_does_not_count_as_another_filesystem() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let mut root = common::ext4_bytes(32 * MIB, |_| {});
    root[0x438..0x43a].fill(0);
    let (disk, _) = mbr_image(&[fat_bytes(8 * MIB), root]);
    std::fs::write(&image, &disk).unwrap();

    assert!(boot_partition_has_file(&image, MARKER).is_err());
    assert!(write_file_into_boot_partition(&image, NAME, PRESET, MODE).is_err());
    assert!(std::fs::read(&image).unwrap() == disk);
}

#[test]
fn a_full_fat_partition_is_refused_before_the_write() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let mut fat = Cursor::new(fat_bytes(8 * MIB));
    {
        let fs = fatfs::FileSystem::new(&mut fat, fatfs::FsOptions::new()).unwrap();
        let stats = fs.stats().unwrap();
        let free = stats.free_clusters() as usize * stats.cluster_size() as usize;
        let mut filler = fs.root_dir().create_file("filler").unwrap();
        std::io::Write::write_all(&mut filler, &vec![1; free]).unwrap();
    }
    let (disk, _) = mbr_image(&[fat.into_inner(), luks_bytes(32 * MIB)]);
    std::fs::write(&image, disk).unwrap();

    assert!(verify_boot_partition_layout(&image).is_err());
}

#[test]
fn a_looping_fat_directory_ends_with_an_error() {
    let directory = tempdir().unwrap();
    let image = directory.path().join("disk.img");
    let mut cur = Cursor::new(vec![0u8; 64 * MIB as usize]);
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fatfs::FatType::Fat32)
        .bytes_per_cluster(512);
    fatfs::format_volume(&mut cur, options).unwrap();
    let mut fat = cur.into_inner();
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let reserved = u16::from_le_bytes([fat[14], fat[15]]) as usize * 512;
    let (fat_len, root) = (word(&fat, 36) * 512, word(&fat, 44));
    // Only deleted entries, and the one cluster of the directory points at itself.
    let data = reserved + fat[16] as usize * fat_len + (root - 2) * 512;
    fat[data..data + 512].fill(0xe5);
    for copy in 0..fat[16] as usize {
        let entry = reserved + copy * fat_len + root * 4;
        fat[entry..entry + 4].copy_from_slice(&(root as u32).to_le_bytes());
    }
    let (disk, _) = mbr_image(&[fat, luks_bytes(96 * MIB)]);
    std::fs::write(&image, disk).unwrap();

    assert!(boot_partition_has_file(&image, MARKER).is_err());
}
