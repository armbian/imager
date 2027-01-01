// SPDX-License-Identifier: MIT
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use std::io::{Cursor, Write};

const LINUX_FS_GUID: [u8; 16] = [
    0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4,
];

/// Build a 1 MiB GPT image with a single Linux partition spanning the usable area,
/// carrying a valid ext4 superblock magic. Returns (bytes, expected rootfs offset, len).
fn make_gpt_image(sector_size: u64) -> (Vec<u8>, u64, u64) {
    let disk_len = 1024 * 1024;
    let mut cur = Cursor::new(vec![0u8; disk_len]);
    let mut gpt = gptman::GPT::new_from(&mut cur, sector_size, [0x11; 16]).unwrap();

    let start = gpt.header.first_usable_lba;
    let end = gpt.header.last_usable_lba;
    gpt[1] = gptman::GPTPartitionEntry {
        partition_type_guid: LINUX_FS_GUID,
        unique_partition_guid: [0x22; 16],
        starting_lba: start,
        ending_lba: end,
        attribute_bits: 0,
        partition_name: "rootfs".into(),
    };
    gpt.write_into(&mut cur).unwrap();

    let mut bytes = cur.into_inner();
    let offset = start * sector_size;
    // Plant the ext4 superblock magic so verify_ext4 accepts the partition.
    let sb = (offset + EXT4_SB_OFFSET) as usize;
    bytes[sb] = EXT4_MAGIC[0];
    bytes[sb + 1] = EXT4_MAGIC[1];

    (bytes, offset, (end - start + 1) * sector_size)
}

fn write_temp(bytes: &[u8]) -> tempfile::NamedTempFile {
    let mut tf = tempfile::NamedTempFile::new().unwrap();
    tf.write_all(bytes).unwrap();
    tf.flush().unwrap();
    tf
}

/// A superblock with 4K blocks and metadata_csum plus the given 64bit flag and s_desc_size.
fn superblock(sixty_four_bit: bool, desc_size: u16) -> [u8; EXT4_SB_LEN] {
    let mut bytes = [0u8; EXT4_SB_LEN];
    let put = |bytes: &mut [u8; EXT4_SB_LEN], at: usize, v: &[u8]| {
        bytes[at..at + v.len()].copy_from_slice(v)
    };
    put(
        &mut bytes,
        SB_LOG_BLOCK_SIZE,
        &SUPPORTED_LOG_BLOCK_SIZE.to_le_bytes(),
    );
    put(
        &mut bytes,
        SB_FEATURE_RO_COMPAT,
        &RO_COMPAT_METADATA_CSUM.to_le_bytes(),
    );
    let incompat = if sixty_four_bit { INCOMPAT_64BIT } else { 0 };
    put(&mut bytes, SB_FEATURE_INCOMPAT, &incompat.to_le_bytes());
    put(&mut bytes, SB_DESC_SIZE, &desc_size.to_le_bytes());
    bytes
}

#[test]
fn descriptor_size_must_match_the_64bit_flag() {
    let accepted = |sixty_four_bit, desc_size| {
        check_supported_ext4(&superblock(sixty_four_bit, desc_size)).is_ok()
    };
    assert!(accepted(true, DESC_SIZE_64BIT));
    assert!(accepted(false, DESC_SIZE_32BIT));
    assert!(!accepted(false, 0));
    assert!(!accepted(false, DESC_SIZE_64BIT));
    assert!(!accepted(true, 0));
    assert!(!accepted(true, DESC_SIZE_32BIT));
    assert!(!accepted(true, 128));
}

#[test]
fn detects_gpt_rootfs_512() {
    let (bytes, offset, len) = make_gpt_image(SECTOR_SIZE_512);
    let tf = write_temp(&bytes);
    let part = detect_rootfs(tf.path()).unwrap();
    assert_eq!(part.scheme, Scheme::Gpt);
    assert_eq!(part.offset, offset);
    assert_eq!(part.len, len);
}

#[test]
fn detects_gpt_rootfs_4096() {
    let (bytes, offset, len) = make_gpt_image(SECTOR_SIZE_4096);
    let tf = write_temp(&bytes);
    let part = detect_rootfs(tf.path()).unwrap();
    assert_eq!(part.scheme, Scheme::Gpt);
    // 4096-sector image: rootfs starts at a 4096-aligned offset the 512 path would miss.
    assert_eq!(part.offset, offset);
    assert_eq!(part.len, len);
    assert_eq!(offset % SECTOR_SIZE_4096, 0);
}

#[test]
fn probe_returns_sector_size_of_signature() {
    let (b512, _, _) = make_gpt_image(SECTOR_SIZE_512);
    let (b4096, _, _) = make_gpt_image(SECTOR_SIZE_4096);
    let f512 = write_temp(&b512);
    let f4096 = write_temp(&b4096);
    assert_eq!(
        probe_gpt_sector_size(&mut File::open(f512.path()).unwrap()),
        Some(SECTOR_SIZE_512)
    );
    assert_eq!(
        probe_gpt_sector_size(&mut File::open(f4096.path()).unwrap()),
        Some(SECTOR_SIZE_4096)
    );
}
