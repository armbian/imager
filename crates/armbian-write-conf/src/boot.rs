// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Fallback for images whose rootfs cannot be written (btrfs, LUKS): write the file to the
//! boot partition instead. Armbian boot partitions are FAT or ext4: /boot, /boot/efi or
//! /boot/firmware. The image picks the file up from there at first boot.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::{detect, validate, WriteConfError, WriteConfReport};

/// Write `content` to `name` at the top of the first FAT or ext4 partition that is not the
/// rootfs, then validate read-only. `name` is a plain file name, without a directory.
pub fn write_file_into_boot_partition(
    image_path: &Path,
    name: &str,
    content: &[u8],
) -> Result<WriteConfReport, WriteConfError> {
    if name.is_empty() || name.contains('/') {
        return Err(WriteConfError::UnsupportedImage(format!(
            "not a plain file name: {name:?}"
        )));
    }
    let (scheme, parts) = detect::partitions(image_path)?;
    let root = detect::locate_rootfs(image_path)
        .ok()
        .map(|(offset, _)| offset);
    let dest_path = format!("/{name}");

    for (offset, len) in parts {
        if Some(offset) == root {
            continue;
        }
        let written = if detect::is_fat(image_path, offset) {
            let written = write_fat(image_path, offset, len, name, content)?;
            validate_fat(image_path, offset, len, name, content)?;
            written
        } else if detect::verify_ext4(image_path, offset).is_ok() {
            detect::verify_supported_ext4(image_path, offset)?;
            let written = crate::write_ext4(image_path, offset, &dest_path, content)?;
            validate::validate(image_path, offset, &dest_path, content)?;
            written
        } else {
            continue;
        };
        return Ok(WriteConfReport {
            scheme: scheme.as_str(),
            partition_offset: offset,
            partition_len: len,
            dest_path,
            bytes_written: written,
            validated: true,
        });
    }
    Err(WriteConfError::NoBootPartition(
        "no FAT or ext4 partition besides the rootfs".into(),
    ))
}

/// Whether `name` is a file at the top of the boot partition that
/// [`write_file_into_boot_partition`] writes to. Read-only.
pub fn boot_partition_has_file(image_path: &Path, name: &str) -> Result<bool, WriteConfError> {
    let (_, parts) = detect::partitions(image_path)?;
    let root = detect::locate_rootfs(image_path)
        .ok()
        .map(|(offset, _)| offset);

    for (offset, len) in parts {
        if Some(offset) == root {
            continue;
        }
        if detect::is_fat(image_path, offset) {
            let file = File::open(image_path)?;
            let fs =
                fatfs::FileSystem::new(Window::new(file, offset, len), fatfs::FsOptions::new())
                    .map_err(|e| fat_error("open", e))?;
            return Ok(fs.root_dir().open_file(name).is_ok());
        }
        if detect::verify_ext4(image_path, offset).is_ok() {
            return validate::has_regular_file(image_path, offset, &format!("/{name}"));
        }
    }
    Err(WriteConfError::NoBootPartition(
        "no FAT or ext4 partition besides the rootfs".into(),
    ))
}

fn fat_error(what: &str, e: io::Error) -> WriteConfError {
    WriteConfError::Io(io::Error::new(e.kind(), format!("FAT {what}: {e}")))
}

fn write_fat(
    image_path: &Path,
    base: u64,
    len: u64,
    name: &str,
    content: &[u8],
) -> Result<usize, WriteConfError> {
    let file = OpenOptions::new().read(true).write(true).open(image_path)?;
    let fs = fatfs::FileSystem::new(Window::new(file, base, len), fatfs::FsOptions::new())
        .map_err(|e| fat_error("open", e))?;
    {
        let mut f = fs
            .root_dir()
            .create_file(name)
            .map_err(|e| fat_error("create", e))?;
        f.truncate().map_err(|e| fat_error("truncate", e))?;
        f.write_all(content).map_err(|e| fat_error("write", e))?;
        f.flush().map_err(|e| fat_error("flush", e))?;
    }
    fs.unmount().map_err(|e| fat_error("unmount", e))?;
    Ok(content.len())
}

/// Read the file back through a fresh, read-only mount.
fn validate_fat(
    image_path: &Path,
    base: u64,
    len: u64,
    name: &str,
    content: &[u8],
) -> Result<(), WriteConfError> {
    let file = File::open(image_path)?;
    let fs = fatfs::FileSystem::new(Window::new(file, base, len), fatfs::FsOptions::new())
        .map_err(|e| WriteConfError::ValidationFailed(format!("FAT open: {e}")))?;
    let mut back = Vec::new();
    fs.root_dir()
        .open_file(name)
        .and_then(|mut f| f.read_to_end(&mut back))
        .map_err(|e| WriteConfError::ValidationFailed(format!("FAT read {name}: {e}")))?;
    if back != content {
        return Err(WriteConfError::ValidationFailed(format!(
            "FAT {name}: read back {} bytes, expected {}",
            back.len(),
            content.len()
        )));
    }
    Ok(())
}

/// The byte window of one partition in the image file.
struct Window {
    file: File,
    base: u64,
    len: u64,
    pos: u64,
}

impl Window {
    fn new(file: File, base: u64, len: u64) -> Self {
        Window {
            file,
            base,
            len,
            pos: 0,
        }
    }

    /// Bytes left before the partition end, at most `want`.
    fn room(&self, want: usize) -> usize {
        self.len.saturating_sub(self.pos).min(want as u64) as usize
    }
}

impl Read for Window {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.room(buf.len());
        if n == 0 {
            return Ok(0);
        }
        self.file.seek(SeekFrom::Start(self.base + self.pos))?;
        let n = self.file.read(&mut buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Write for Window {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.room(buf.len());
        if n == 0 && !buf.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "write past the partition end",
            ));
        }
        self.file.seek(SeekFrom::Start(self.base + self.pos))?;
        let n = self.file.write(&buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Window {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
        };
        match pos {
            Some(p) if p <= self.len => {
                self.pos = p;
                Ok(p)
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek outside the partition",
            )),
        }
    }
}
