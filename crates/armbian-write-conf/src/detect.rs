// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Partition-scheme detection and ext4 rootfs location for RAW disk images.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::WriteConfError;

/// Logical sector sizes we probe: 512 for SD/eMMC, 4096 for UFS (e.g. Radxa Dragon
/// Q6A). The GPT primary header ("EFI PART") sits at LBA1, i.e. one sector in, so the
/// sector size is recovered by checking where that signature lands.
const SECTOR_SIZE_512: u64 = 512;
const SECTOR_SIZE_4096: u64 = 4096;
const GPT_SIG: &[u8; 8] = b"EFI PART";
/// Offset of the ext4 superblock within a partition, and its magic value.
const EXT4_SB_OFFSET: u64 = 0x438;
const EXT4_MAGIC: [u8; 2] = [0x53, 0xEF];
const BTRFS_MAGIC_OFFSET: u64 = 0x10040;
const BTRFS_MAGIC: &[u8; 8] = b"_BHRfS_M";
const F2FS_MAGIC_OFFSET: u64 = 0x400;
const F2FS_MAGIC: [u8; 4] = [0x10, 0x20, 0xF5, 0xF2];
const LUKS_MAGIC: &[u8; 6] = b"LUKS\xba\xbe";
/// From the start of the disk, not of a partition.
const ISO9660_MAGIC_OFFSET: u64 = 0x8001;
const ISO9660_MAGIC: &[u8; 5] = b"CD001";
/// Bytes [`is_iso9660`] needs from the start of an image.
pub const ISO9660_HEAD_LEN: usize = ISO9660_MAGIC_OFFSET as usize + ISO9660_MAGIC.len();
/// Superblock start and the fields the write path depends on.
const EXT4_SB_START: u64 = 0x400;
const EXT4_SB_LEN: usize = 0x400;
const SB_BLOCKS_COUNT_LO: usize = 0x4;
const SB_BLOCKS_COUNT_HI: usize = 0x150;
const SB_LOG_BLOCK_SIZE: usize = 0x18;
const SB_FEATURE_INCOMPAT: usize = 0x60;
const SB_FEATURE_RO_COMPAT: usize = 0x64;
const SB_DESC_SIZE: usize = 0xFE;
/// armbian-ext4fs hard-codes 4 KiB blocks: log2(4096 / 1024).
const SUPPORTED_LOG_BLOCK_SIZE: u32 = 2;
const INCOMPAT_RECOVER: u32 = 0x4;
const INCOMPAT_64BIT: u32 = 0x80;
const INCOMPAT_INLINE_DATA: u32 = 0x8000;
const RO_COMPAT_BIGALLOC: u32 = 0x200;
const RO_COMPAT_METADATA_CSUM: u32 = 0x400;
/// armbian-ext4fs reads s_desc_size raw, so it must match the size the descriptors really have.
const DESC_SIZE_32BIT: u16 = 32;
const DESC_SIZE_64BIT: u16 = 64;

/// Partition scheme of a RAW disk image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Gpt,
    Mbr,
}

impl Scheme {
    /// Human-readable label used in reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            Scheme::Gpt => "GPT",
            Scheme::Mbr => "MBR",
        }
    }
}

/// A located rootfs partition: scheme plus its byte window in the image.
#[derive(Debug, Clone)]
pub struct RootfsPartition {
    pub scheme: Scheme,
    pub offset: u64,
    pub len: u64,
}

/// Detect partition scheme (GPT if protective-MBR type 0xEE or "EFI PART" sig, else MBR) and locate the Linux
/// ext4 rootfs: prefer a root-named/typed partition, else largest used, then gate on ext4 superblock magic.
pub fn detect_rootfs(image_path: &Path) -> Result<RootfsPartition, WriteConfError> {
    let (scheme, sector_size) = detect_scheme(image_path)?;
    let (offset, len) = match scheme {
        Scheme::Gpt => locate_gpt_rootfs(image_path, sector_size)?,
        Scheme::Mbr => locate_mbr_rootfs(image_path, sector_size)?,
    };
    verify_ext4(image_path, offset)?;
    Ok(RootfsPartition {
        scheme,
        offset,
        len,
    })
}

/// Decide GPT vs MBR and recover the logical sector size from the "EFI PART" location.
fn detect_scheme(image_path: &Path) -> Result<(Scheme, u64), WriteConfError> {
    let mut f = File::open(image_path)?;

    // Protective-MBR first-entry type byte lives at 0x1C2.
    let mut pmbr_type = [0u8; 1];
    f.seek(SeekFrom::Start(0x1C2))?;
    f.read_exact(&mut pmbr_type)?;

    // UFS images put the GPT header at offset 4096, not 512 — probe both so the
    // partition offsets below scale by the right sector size.
    if let Some(sector_size) = probe_gpt_sector_size(&mut f) {
        Ok((Scheme::Gpt, sector_size))
    } else if pmbr_type[0] == 0xEE {
        Ok((Scheme::Gpt, SECTOR_SIZE_512))
    } else {
        Ok((Scheme::Mbr, SECTOR_SIZE_512))
    }
}

/// Return the sector size at whose LBA1 the "EFI PART" signature is found, if any.
fn probe_gpt_sector_size(f: &mut File) -> Option<u64> {
    [SECTOR_SIZE_512, SECTOR_SIZE_4096].into_iter().find(|&s| {
        let mut sig = [0u8; 8];
        f.seek(SeekFrom::Start(s)).is_ok() && f.read_exact(&mut sig).is_ok() && &sig == GPT_SIG
    })
}

/// Locate the rootfs partition in a GPT-partitioned image.
fn locate_gpt_rootfs(image_path: &Path, sector_size: u64) -> Result<(u64, u64), WriteConfError> {
    let mut f = File::open(image_path)?;
    let gpt = gptman::GPT::read_from(&mut f, sector_size)
        .map_err(|e| WriteConfError::UnsupportedImage(format!("GPT parse failed: {e}")))?;

    // Linux filesystem-data partition type GUID (0FC63DAF-8483-4772-8E79-3D69D8477DE4).
    const LINUX_FS_GUID: [u8; 16] = [
        0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D,
        0xE4,
    ];

    let mut by_name: Option<(u64, u64)> = None;
    let mut by_type: Option<(u64, u64)> = None;
    let mut largest: Option<(u64, u64)> = None;

    for (_, p) in gpt.iter() {
        if !p.is_used() {
            continue;
        }
        let start = p.starting_lba * sector_size;
        let len = (p.ending_lba - p.starting_lba + 1) * sector_size;

        if p.partition_name.as_str().to_lowercase().contains("root") && by_name.is_none() {
            by_name = Some((start, len));
        }
        if p.partition_type_guid == LINUX_FS_GUID && by_type.is_none() {
            by_type = Some((start, len));
        }
        if largest.map(|(_, l)| len > l).unwrap_or(true) {
            largest = Some((start, len));
        }
    }

    by_name
        .or(by_type)
        .or(largest)
        .ok_or_else(|| WriteConfError::NoExt4Rootfs("no usable GPT partition found".into()))
}

/// Locate the rootfs partition in an MBR-partitioned image.
fn locate_mbr_rootfs(image_path: &Path, sector_size: u64) -> Result<(u64, u64), WriteConfError> {
    let mut f = File::open(image_path)?;
    let mbr = mbrman::MBR::read_from(&mut f, sector_size as u32)
        .map_err(|e| WriteConfError::UnsupportedImage(format!("MBR parse failed: {e}")))?;

    let mut linux: Option<(u64, u64)> = None;
    let mut largest: Option<(u64, u64)> = None;

    for (_, p) in mbr.iter() {
        if !p.is_used() {
            continue;
        }
        let start = p.starting_lba as u64 * sector_size;
        let len = p.sectors as u64 * sector_size;

        // 0x83 is the Linux native partition type.
        if p.sys == 0x83 && linux.map(|(_, l)| len > l).unwrap_or(true) {
            linux = Some((start, len));
        }
        if largest.map(|(_, l)| len > l).unwrap_or(true) {
            largest = Some((start, len));
        }
    }

    linux
        .or(largest)
        .ok_or_else(|| WriteConfError::NoExt4Rootfs("no usable MBR partition found".into()))
}

/// The rootfs partition window, without the ext4 check.
pub(crate) fn locate_rootfs(image_path: &Path) -> Result<(u64, u64), WriteConfError> {
    let (scheme, sector_size) = detect_scheme(image_path)?;
    match scheme {
        Scheme::Gpt => locate_gpt_rootfs(image_path, sector_size),
        Scheme::Mbr => locate_mbr_rootfs(image_path, sector_size),
    }
}

/// All used partitions as (offset, len), in partition table order.
pub(crate) fn partitions(image_path: &Path) -> Result<(Scheme, Vec<(u64, u64)>), WriteConfError> {
    let (scheme, sector_size) = detect_scheme(image_path)?;
    let mut f = File::open(image_path)?;
    let parts = match scheme {
        Scheme::Gpt => gptman::GPT::read_from(&mut f, sector_size)
            .map_err(|e| WriteConfError::UnsupportedImage(format!("GPT parse failed: {e}")))?
            .iter()
            .filter(|(_, p)| p.is_used())
            .map(|(_, p)| {
                (
                    p.starting_lba * sector_size,
                    (p.ending_lba - p.starting_lba + 1) * sector_size,
                )
            })
            .collect(),
        Scheme::Mbr => mbrman::MBR::read_from(&mut f, sector_size as u32)
            .map_err(|e| WriteConfError::UnsupportedImage(format!("MBR parse failed: {e}")))?
            .iter()
            .filter(|(_, p)| p.is_used())
            .map(|(_, p)| {
                (
                    p.starting_lba as u64 * sector_size,
                    p.sectors as u64 * sector_size,
                )
            })
            .collect(),
    };
    Ok((scheme, parts))
}

/// A positive match only, so a damaged ext4 rootfs is not taken for another filesystem.
pub(crate) fn is_foreign_rootfs(image_path: &Path, base: u64) -> bool {
    let holds = |at: u64, magic: &[u8]| {
        let mut found = vec![0u8; magic.len()];
        File::open(image_path)
            .and_then(|mut f| {
                f.seek(SeekFrom::Start(at))?;
                f.read_exact(&mut found)
            })
            .is_ok_and(|()| found == magic)
    };
    holds(base + BTRFS_MAGIC_OFFSET, BTRFS_MAGIC)
        || holds(base + F2FS_MAGIC_OFFSET, &F2FS_MAGIC)
        || holds(base, LUKS_MAGIC)
        || holds(ISO9660_MAGIC_OFFSET, ISO9660_MAGIC)
}

/// Whether an image with this first [`ISO9660_HEAD_LEN`] bytes is an ISO; a shorter head is not.
pub fn is_iso9660(head: &[u8]) -> bool {
    head.get(ISO9660_MAGIC_OFFSET as usize..ISO9660_HEAD_LEN) == Some(ISO9660_MAGIC.as_slice())
}

/// A FAT12/16/32 boot sector at the partition base: 0x55AA and "FAT" in the type field.
pub(crate) fn is_fat(image_path: &Path, base: u64) -> bool {
    let mut sector = [0u8; 512];
    let read = File::open(image_path).and_then(|mut f| {
        f.seek(SeekFrom::Start(base))?;
        f.read_exact(&mut sector)
    });
    read.is_ok()
        && sector[510..512] == [0x55, 0xAA]
        && (&sector[0x36..0x39] == b"FAT" || &sector[0x52..0x55] == b"FAT")
}

/// Confirm the ext4 superblock magic at the partition base, giving a clearer
/// message for known non-ext4 filesystems (btrfs, f2fs).
pub(crate) fn verify_ext4(image_path: &Path, base: u64) -> Result<(), WriteConfError> {
    let mut f = File::open(image_path)?;
    f.seek(SeekFrom::Start(base + EXT4_SB_OFFSET))?;
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic)?;
    if magic == EXT4_MAGIC {
        return Ok(());
    }

    let mut btrfs = [0u8; 8];
    if f.seek(SeekFrom::Start(base + BTRFS_MAGIC_OFFSET)).is_ok()
        && f.read_exact(&mut btrfs).is_ok()
        && &btrfs == BTRFS_MAGIC
    {
        return Err(WriteConfError::NoExt4Rootfs(
            "rootfs is btrfs, not ext4".into(),
        ));
    }
    let mut f2fs = [0u8; 4];
    if f.seek(SeekFrom::Start(base + F2FS_MAGIC_OFFSET)).is_ok()
        && f.read_exact(&mut f2fs).is_ok()
        && f2fs == F2FS_MAGIC
    {
        return Err(WriteConfError::NoExt4Rootfs(
            "rootfs is f2fs, not ext4".into(),
        ));
    }

    Err(WriteConfError::NoExt4Rootfs(
        "ext4 superblock magic 0xEF53 not found at rootfs partition".into(),
    ))
}

/// The checks of `verify_bare_ext4_layout` for the rootfs partition `detect_rootfs` found.
pub(crate) fn verify_partition_ext4_layout(
    image_path: &Path,
    part: &RootfsPartition,
) -> Result<(), WriteConfError> {
    let mut file = File::open(image_path)?;
    let in_file = file.metadata()?.len().saturating_sub(part.offset);
    file.seek(SeekFrom::Start(part.offset + EXT4_SB_START))?;
    let mut sb = [0u8; EXT4_SB_LEN];
    file.read_exact(&mut sb)?;
    check_supported_ext4(&sb)?;
    check_block_count(&sb, part.len.min(in_file))
}

pub(crate) fn verify_bare_ext4_layout(image_path: &Path) -> Result<(), WriteConfError> {
    let mut file = File::open(image_path)?;
    let len = file.metadata()?.len();
    if len < EXT4_SB_START + EXT4_SB_LEN as u64 {
        return Err(WriteConfError::NoExt4Rootfs(
            "No complete ext4 superblock".into(),
        ));
    }
    file.seek(SeekFrom::Start(EXT4_SB_START))?;
    let mut sb = [0u8; EXT4_SB_LEN];
    file.read_exact(&mut sb)?;
    let magic = (EXT4_SB_OFFSET - EXT4_SB_START) as usize;
    if sb[magic..magic + EXT4_MAGIC.len()] != EXT4_MAGIC {
        return Err(WriteConfError::NoExt4Rootfs(
            "Not a bare ext4 filesystem".into(),
        ));
    }
    check_supported_ext4(&sb)?;
    check_block_count(&sb, len)
}

/// Refuse a filesystem that claims more blocks than the `len` bytes it lives in.
fn check_block_count(sb: &[u8; EXT4_SB_LEN], len: u64) -> Result<(), WriteConfError> {
    let field = |at: usize| u32::from_le_bytes(sb[at..at + 4].try_into().unwrap());
    let mut blocks = u64::from(field(SB_BLOCKS_COUNT_LO));
    if field(SB_FEATURE_INCOMPAT) & INCOMPAT_64BIT != 0 {
        blocks |= u64::from(field(SB_BLOCKS_COUNT_HI)) << u32::BITS;
    }
    if blocks == 0 || blocks > len / armbian_ext4fs::BLOCK_SIZE as u64 {
        return Err(WriteConfError::UnsupportedImage(
            "Ext4 block count exceeds the available image data".into(),
        ));
    }
    Ok(())
}

/// Refuse filesystems armbian-ext4fs would damage or panic on: block size other than 4 KiB, no metadata_csum,
/// a journal waiting for replay, an unusable group descriptor size, bigalloc or inline_data.
fn check_supported_ext4(sb: &[u8; EXT4_SB_LEN]) -> Result<(), WriteConfError> {
    let field = |at: usize| u32::from_le_bytes(sb[at..at + 4].try_into().unwrap());

    let log_block_size = field(SB_LOG_BLOCK_SIZE);
    if log_block_size != SUPPORTED_LOG_BLOCK_SIZE {
        return Err(WriteConfError::UnsupportedImage(format!(
            "ext4 block size {} is not supported, only 4096",
            1024u64.checked_shl(log_block_size).unwrap_or(0)
        )));
    }
    if field(SB_FEATURE_RO_COMPAT) & RO_COMPAT_METADATA_CSUM == 0 {
        return Err(WriteConfError::UnsupportedImage(
            "ext4 without metadata_csum is not supported".into(),
        ));
    }
    if field(SB_FEATURE_INCOMPAT) & INCOMPAT_RECOVER != 0 {
        return Err(WriteConfError::UnsupportedImage(
            "ext4 journal needs recovery; run e2fsck on the image first".into(),
        ));
    }
    let desc_size = u16::from_le_bytes([sb[SB_DESC_SIZE], sb[SB_DESC_SIZE + 1]]);
    if field(SB_FEATURE_INCOMPAT) & INCOMPAT_64BIT == 0 {
        // A plain mkfs without 64bit leaves s_desc_size at 0, which the writer divides by.
        if desc_size != DESC_SIZE_32BIT {
            return Err(WriteConfError::UnsupportedImage(format!(
                "ext4 without the 64bit feature is not supported (group descriptor size {desc_size})"
            )));
        }
    } else if desc_size != DESC_SIZE_64BIT {
        return Err(WriteConfError::UnsupportedImage(format!(
            "ext4 group descriptor size {desc_size} is not supported, only 64"
        )));
    }
    if field(SB_FEATURE_RO_COMPAT) & RO_COMPAT_BIGALLOC != 0 {
        return Err(WriteConfError::UnsupportedImage(
            "ext4 with bigalloc is not supported".into(),
        ));
    }
    if field(SB_FEATURE_INCOMPAT) & INCOMPAT_INLINE_DATA != 0 {
        return Err(WriteConfError::UnsupportedImage(
            "ext4 with inline_data is not supported".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    const LINUX_FS_GUID: [u8; 16] = [
        0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D,
        0xE4,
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
}
