// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Write a config file into a RAW disk image's ext4 rootfs in userspace (no mount/privileges), then validate.
//! Parses partition scheme (GPT/MBR), locates the Linux ext4 rootfs, writes via `armbian-ext4fs`, re-validates read-only with `ext4-view`.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Mutex;

use armbian_ext4fs::{BlockDevice, BLOCK_SIZE};

mod boot;
mod detect;
mod entries;
mod validate;

pub use boot::{
    boot_partition_has_file, verify_boot_partition_layout, write_file_into_boot_partition,
};
pub use detect::{is_iso9660, Scheme, ISO9660_HEAD_LEN};
pub use entries::{Entry, EntryKind, WriteEntriesReport};

/// Errors that can occur while writing into an image.
#[derive(Debug)]
pub enum WriteConfError {
    /// Underlying I/O failure on the image file.
    Io(std::io::Error),
    /// Partition table could not be parsed or is unsupported.
    UnsupportedImage(String),
    /// No ext4 Linux rootfs partition was found.
    NoExt4Rootfs(String),
    /// No FAT or ext4 partition besides the rootfs was found.
    NoBootPartition(String),
    /// The ext4 write layer reported a failure.
    Ext4(String),
    /// Post-write validation failed (checksum/corruption/mismatch).
    ValidationFailed(String),
    /// A path crosses a link or a non-directory, or its target has the wrong type; refused before any write.
    UnsafeTarget(String),
}

impl fmt::Display for WriteConfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteConfError::Io(e) => write!(f, "I/O error: {e}"),
            WriteConfError::UnsupportedImage(m) => write!(f, "unsupported image: {m}"),
            WriteConfError::NoExt4Rootfs(m) => write!(f, "no ext4 rootfs: {m}"),
            WriteConfError::NoBootPartition(m) => write!(f, "no boot partition: {m}"),
            WriteConfError::Ext4(m) => write!(f, "ext4 write error: {m}"),
            WriteConfError::ValidationFailed(m) => write!(f, "validation failed: {m}"),
            WriteConfError::UnsafeTarget(m) => write!(f, "unsafe target: {m}"),
        }
    }
}

impl std::error::Error for WriteConfError {}

impl From<std::io::Error> for WriteConfError {
    fn from(e: std::io::Error) -> Self {
        WriteConfError::Io(e)
    }
}

/// The ext4 filesystem at `base` of the image file. Offsets from the ext4 layer are relative to `base`.
struct PartDev {
    file: Mutex<std::fs::File>,
    base: u64,
    /// Changed blocks, held back until `flush` because the ext4 layer cannot report a failed write
    changed: Mutex<BTreeMap<usize, Vec<u8>>>,
}

impl PartDev {
    fn new(file: std::fs::File, base: u64) -> Self {
        PartDev {
            file: Mutex::new(file),
            base,
            changed: Mutex::new(BTreeMap::new()),
        }
    }

    fn block(&self, index: usize) -> Vec<u8> {
        if let Some(block) = self.changed.lock().unwrap().get(&index) {
            return block.clone();
        }
        let mut f = self.file.lock().unwrap();
        f.seek(SeekFrom::Start(self.base + (index * BLOCK_SIZE) as u64))
            .unwrap();
        let mut buf = vec![0u8; BLOCK_SIZE];
        let mut filled = 0;
        while filled < BLOCK_SIZE {
            match std::io::Read::read(&mut *f, &mut buf[filled..]) {
                Ok(0) => break, // short read near EOF: leave zeros
                Ok(n) => filled += n,
                Err(e) => panic!("read_offset error: {e}"),
            }
        }
        buf
    }

    fn flush(&self) -> std::io::Result<()> {
        let mut f = self.file.lock().unwrap();
        for (index, block) in self.changed.lock().unwrap().iter() {
            f.seek(SeekFrom::Start(self.base + (index * BLOCK_SIZE) as u64))?;
            f.write_all(block)?;
        }
        Ok(())
    }
}

impl BlockDevice for PartDev {
    fn read_offset(&self, offset: usize) -> Vec<u8> {
        let (index, skip) = (offset / BLOCK_SIZE, offset % BLOCK_SIZE);
        let mut data = self.block(index);
        if skip > 0 {
            data.drain(..skip);
            data.extend_from_slice(&self.block(index + 1)[..skip]);
        }
        data
    }

    fn write_offset(&self, offset: usize, data: &[u8]) {
        let (mut at, mut rest) = (offset, data);
        while !rest.is_empty() {
            let (index, start) = (at / BLOCK_SIZE, at % BLOCK_SIZE);
            let len = rest.len().min(BLOCK_SIZE - start);
            let mut block = self.block(index);
            block[start..start + len].copy_from_slice(&rest[..len]);
            self.changed.lock().unwrap().insert(index, block);
            at += len;
            rest = &rest[len..];
        }
    }
}

/// Whether `path` is a regular file in the image's ext4 rootfs. Read-only: never opens the image for writing.
pub fn rootfs_has_regular_file(image_path: &Path, path: &str) -> Result<bool, WriteConfError> {
    let part = detect::detect_rootfs(image_path)?;
    validate::has_regular_file(image_path, part.offset, path)
}

/// Check for a regular file in a bare ext4 rootfs without mutating the image.
pub fn bare_ext4_has_regular_file(image_path: &Path, path: &str) -> Result<bool, WriteConfError> {
    detect::verify_ext4(image_path, 0)?;
    validate::has_regular_file(image_path, 0, path)
}

/// Check whether a raw image's ext4 rootfs layout is supported without mutating it.
pub fn verify_image_ext4_layout(image_path: &Path) -> Result<(), WriteConfError> {
    let part = detect::detect_rootfs(image_path)?;
    detect::verify_partition_ext4_layout(image_path, &part)
}

/// Every parent must exist as a plain directory or be created by an earlier entry; links are never followed.
pub fn write_entries_into_image(
    image_path: &Path,
    entries: &[Entry],
) -> Result<WriteEntriesReport, WriteConfError> {
    let part = detect::detect_rootfs(image_path)?;
    detect::verify_partition_ext4_layout(image_path, &part)?;
    let replaced = entries::write_entries_at(image_path, part.offset, entries)?;
    Ok(WriteEntriesReport {
        scheme: part.scheme.as_str(),
        partition_offset: part.offset,
        partition_len: part.len,
        entries: entries.len(),
        replaced,
        validated: true,
    })
}

/// Check whether a bare image's ext4 layout is supported by the entry writer, without mutating it.
pub fn verify_bare_ext4_layout(image_path: &Path) -> Result<(), WriteConfError> {
    detect::verify_bare_ext4_layout(image_path)
}

/// [`write_entries_into_image`] for a BARE ext4 image (no partition table, superblock at byte 0).
pub fn write_entries_into_bare_ext4_image(
    image_path: &Path,
    entries: &[Entry],
) -> Result<WriteEntriesReport, WriteConfError> {
    verify_bare_ext4_layout(image_path)?;
    let replaced = entries::write_entries_at(image_path, 0, entries)?;
    Ok(WriteEntriesReport {
        scheme: "bare-ext4",
        partition_offset: 0,
        partition_len: std::fs::metadata(image_path)?.len(),
        entries: entries.len(),
        replaced,
        validated: true,
    })
}

/// Read a regular file of at most `cap` bytes from the image's ext4 rootfs. Read-only.
pub fn read_rootfs_file_capped(
    image_path: &Path,
    path: &str,
    cap: u64,
) -> Result<Vec<u8>, WriteConfError> {
    let part = detect::detect_rootfs(image_path)?;
    validate::read_file_capped(image_path, part.offset, path, cap)
}

/// [`read_rootfs_file_capped`] for a BARE ext4 image. Read-only.
pub fn read_bare_ext4_file_capped(
    image_path: &Path,
    path: &str,
    cap: u64,
) -> Result<Vec<u8>, WriteConfError> {
    detect::verify_ext4(image_path, 0)?;
    validate::read_file_capped(image_path, 0, path, cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_are_read_back_at_once_and_a_failed_flush_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image");
        std::fs::write(&path, vec![7u8; 4 * 4096]).unwrap();
        let base = 4096;
        let across = [1u8; 600];

        let read_only = PartDev::new(std::fs::File::open(&path).unwrap(), base);
        read_only.write_offset(4000, &across);
        assert_eq!(read_only.read_offset(4000)[..600], across);
        assert_eq!(read_only.read_offset(4000)[600..], [7u8; 4096 - 600]);
        assert!(read_only.flush().is_err());
        assert_eq!(std::fs::read(&path).unwrap(), vec![7u8; 4 * 4096]);

        let options = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path);
        let writable = PartDev::new(options.unwrap(), base);
        writable.write_offset(4000, &across);
        writable.flush().unwrap();
        let mut expected = vec![7u8; 4 * 4096];
        expected[4096 + 4000..4096 + 4600].copy_from_slice(&across);
        assert_eq!(std::fs::read(&path).unwrap(), expected);
    }
}
