// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Write a config file into a RAW disk image's ext4 rootfs in userspace (no mount/privileges), then validate.
//! Parses partition scheme (GPT/MBR), locates the Linux ext4 rootfs, writes via `armbian-ext4fs`, re-validates read-only with `ext4-view`.

use std::fmt;
use std::fs::OpenOptions;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use armbian_ext4fs::{BlockDevice, Ext4, BLOCK_SIZE};

mod detect;
mod entries;
mod validate;

pub use detect::Scheme;
pub use entries::{Entry, EntryKind, WriteEntriesReport};

/// Outcome of a successful write-and-validate operation.
#[derive(Debug, Clone)]
pub struct WriteConfReport {
    /// Partition scheme of the image ("GPT" or "MBR").
    pub scheme: &'static str,
    /// Byte offset of the rootfs partition within the image.
    pub partition_offset: u64,
    /// Byte length of the rootfs partition.
    pub partition_len: u64,
    /// Destination path written inside the rootfs.
    pub dest_path: String,
    /// Number of content bytes written.
    pub bytes_written: usize,
    /// True only when post-write validation fully succeeded.
    pub validated: bool,
}

/// Errors that can occur while writing into an image.
#[derive(Debug)]
pub enum WriteConfError {
    /// Underlying I/O failure on the image file.
    Io(std::io::Error),
    /// Partition table could not be parsed or is unsupported.
    UnsupportedImage(String),
    /// No ext4 Linux rootfs partition was found.
    NoExt4Rootfs(String),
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

/// ext4-rs block device over a partition window of the image file. Offsets from
/// the ext4 layer are partition-relative, so the partition base is added here.
struct PartDev {
    file: Mutex<std::fs::File>,
    base: u64,
}

impl BlockDevice for PartDev {
    fn read_offset(&self, offset: usize) -> Vec<u8> {
        let mut f = self.file.lock().unwrap();
        f.seek(SeekFrom::Start(self.base + offset as u64)).unwrap();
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

    fn write_offset(&self, offset: usize, data: &[u8]) {
        let mut f = self.file.lock().unwrap();
        f.seek(SeekFrom::Start(self.base + offset as u64)).unwrap();
        f.write_all(data).unwrap();
    }
}

/// Write `content` to `dest_path` in the image's ext4 rootfs, then validate read-only.
/// Errors ([`WriteConfError`]) on non-ext4 raw image, write failure, or bad validation.
pub fn write_file_into_image(
    image_path: &Path,
    dest_path: &str,
    content: &[u8],
) -> Result<WriteConfReport, WriteConfError> {
    let part = detect::detect_rootfs(image_path)?;
    detect::verify_supported_ext4(image_path, part.offset)?;

    // Open the image read+write and wrap the rootfs window for ext4-rs.
    let file = OpenOptions::new().read(true).write(true).open(image_path)?;
    let dev = Arc::new(PartDev {
        file: Mutex::new(file),
        base: part.offset,
    });
    let fs = Ext4::open(dev.clone());

    let ino = fs
        .ext4_file_open(dest_path, "w+")
        .map_err(|e| WriteConfError::Ext4(format!("open {dest_path}: {e:?}")))?;
    let written = fs
        .ext4_file_write(ino as u64, 0, content)
        .map_err(|e| WriteConfError::Ext4(format!("write {dest_path}: {e:?}")))?;

    // No fsync: validation and the flash writer read this copy through the same page cache.
    drop(fs);
    drop(dev);

    validate::validate(image_path, part.offset, dest_path, content)?;

    Ok(WriteConfReport {
        scheme: part.scheme.as_str(),
        partition_offset: part.offset,
        partition_len: part.len,
        dest_path: dest_path.to_string(),
        bytes_written: written,
        validated: true,
    })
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

/// Write `content` to `dest_path` in a BARE ext4 image (no partition table, superblock at byte 0; e.g. Armbian QDL `disk-sdcard.img.root` blobs). Confirms ext4 magic at 0, writes via `armbian-ext4fs`, validates read-only.
/// Errors ([`WriteConfError`]) on non-bare-ext4 image, write failure, or bad validation.
pub fn write_file_into_bare_ext4_image(
    image_path: &Path,
    dest_path: &str,
    content: &[u8],
) -> Result<WriteConfReport, WriteConfError> {
    // The filesystem starts at file byte 0 (no partition table).
    detect::verify_ext4(image_path, 0)?;
    detect::verify_supported_ext4(image_path, 0)?;

    // Open the image read+write; the ext4-rs window covers the whole file.
    let file = OpenOptions::new().read(true).write(true).open(image_path)?;
    let dev = Arc::new(PartDev {
        file: Mutex::new(file),
        base: 0,
    });
    let fs = Ext4::open(dev.clone());

    let ino = fs
        .ext4_file_open(dest_path, "w+")
        .map_err(|e| WriteConfError::Ext4(format!("open {dest_path}: {e:?}")))?;
    let written = fs
        .ext4_file_write(ino as u64, 0, content)
        .map_err(|e| WriteConfError::Ext4(format!("write {dest_path}: {e:?}")))?;

    // No fsync: validation and the flash writer read this copy through the same page cache.
    drop(fs);
    drop(dev);

    validate::validate(image_path, 0, dest_path, content)?;

    let len = std::fs::metadata(image_path)?.len();

    Ok(WriteConfReport {
        scheme: "bare-ext4",
        partition_offset: 0,
        partition_len: len,
        dest_path: dest_path.to_string(),
        bytes_written: written,
        validated: true,
    })
}

/// Check whether a raw image's ext4 rootfs layout is supported without mutating it.
pub fn verify_image_ext4_layout(image_path: &Path) -> Result<(), WriteConfError> {
    let part = detect::detect_rootfs(image_path)?;
    detect::verify_supported_ext4(image_path, part.offset)
}

/// Write `entries` in order into the image's ext4 rootfs with their exact mode and owner, then validate read-only.
/// Every parent must exist as a plain directory or be created by an earlier entry; links are never followed.
pub fn write_entries_into_image(
    image_path: &Path,
    entries: &[Entry],
) -> Result<WriteEntriesReport, WriteConfError> {
    let part = detect::detect_rootfs(image_path)?;
    detect::verify_supported_ext4(image_path, part.offset)?;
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
