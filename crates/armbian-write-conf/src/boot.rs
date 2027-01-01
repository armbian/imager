// SPDX-License-Identifier: MIT
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! For a rootfs that cannot be written: the file goes to the FAT or ext4 boot partition, read at first boot.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::detect::{self, RootfsPartition};
use crate::{entries, validate, Entry, WriteConfError, WriteEntriesReport};

/// Room a preset needs, with its SSH keys.
const FAT_FREE_MIN: u64 = 128 * 1024;
/// Read limit of one mount: both FATs at the smallest cluster size are at most 1/64 of the partition.
const FAT_READ_SHARE: u64 = 64;
const FAT_READ_BASE: u64 = 4 * 1024 * 1024;

/// The partition that gets the file: the first FAT or ext4 one that is not the rootfs.
struct BootPartition {
    window: RootfsPartition,
    fat: bool,
}

fn find(image_path: &Path) -> Result<BootPartition, WriteConfError> {
    let (scheme, parts) = detect::partitions(image_path)?;
    let (root, _) = detect::locate_rootfs(image_path)?;
    if !detect::is_foreign_rootfs(image_path, root) {
        return Err(WriteConfError::NoExt4Rootfs(
            "the rootfs is neither ext4 nor btrfs, f2fs, LUKS or an ISO".into(),
        ));
    }
    parts
        .into_iter()
        .filter(|(offset, _)| *offset != root)
        .find_map(|(offset, len)| {
            let fat = detect::is_fat(image_path, offset);
            (fat || detect::verify_ext4(image_path, offset).is_ok()).then_some(BootPartition {
                window: RootfsPartition {
                    scheme,
                    offset,
                    len,
                },
                fat,
            })
        })
        .ok_or_else(|| {
            WriteConfError::NoBootPartition("no FAT or ext4 partition besides the rootfs".into())
        })
}

/// Writes the plain file `name` at the top of the partition and validates it; FAT ignores `mode`.
pub fn write_file_into_boot_partition(
    image_path: &Path,
    name: &str,
    content: &[u8],
    mode: u16,
) -> Result<WriteEntriesReport, WriteConfError> {
    if name.is_empty() || name.contains('/') {
        return Err(WriteConfError::UnsafeTarget(format!(
            "not a plain file name: {name:?}"
        )));
    }
    let boot = find(image_path)?;
    let (offset, len) = (boot.window.offset, boot.window.len);
    let replaced = if boot.fat {
        let replaced = write_fat(image_path, offset, len, name, content)?;
        validate_fat(image_path, offset, len, name, content)?;
        if replaced {
            vec![name.to_string()]
        } else {
            Vec::new()
        }
    } else {
        detect::verify_partition_ext4_layout(image_path, &boot.window)?;
        let path = format!("/{name}");
        entries::write_entries_at(
            image_path,
            offset,
            &[Entry::file(&path, content, mode, 0, 0)],
        )?
    };
    Ok(WriteEntriesReport {
        scheme: boot.window.scheme.as_str(),
        partition_offset: offset,
        partition_len: len,
        entries: 1,
        replaced,
        validated: true,
    })
}

/// Whether [`write_file_into_boot_partition`] supports the boot partition of the image. Read-only.
pub fn verify_boot_partition_layout(image_path: &Path) -> Result<(), WriteConfError> {
    let boot = find(image_path)?;
    if boot.fat {
        let fs = open_fat(File::open(image_path)?, &boot.window)?;
        let stats = fs.stats().map_err(|e| fat_error("free space", e))?;
        let free = u64::from(stats.free_clusters()) * u64::from(stats.cluster_size());
        if free < FAT_FREE_MIN {
            return Err(WriteConfError::UnsupportedImage(
                "the boot partition is full".into(),
            ));
        }
        return Ok(());
    }
    detect::verify_partition_ext4_layout(image_path, &boot.window)
}

/// Looks on the same partition that [`write_file_into_boot_partition`] writes to. Read-only.
pub fn boot_partition_has_file(image_path: &Path, name: &str) -> Result<bool, WriteConfError> {
    let boot = find(image_path)?;
    if !boot.fat {
        return validate::has_regular_file(image_path, boot.window.offset, &format!("/{name}"));
    }
    let fs = open_fat(File::open(image_path)?, &boot.window)?;
    let found = match fs.root_dir().open_file(name) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(fat_error("lookup", e)),
    };
    found
}

fn open_fat(
    file: File,
    part: &RootfsPartition,
) -> Result<fatfs::FileSystem<Window>, WriteConfError> {
    fatfs::FileSystem::new(
        Window::new(file, part.offset, part.len),
        fatfs::FsOptions::new(),
    )
    .map_err(|e| fat_error("open", e))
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
) -> Result<bool, WriteConfError> {
    let file = OpenOptions::new().read(true).write(true).open(image_path)?;
    let fs = fatfs::FileSystem::new(Window::new(file, base, len), fatfs::FsOptions::new())
        .map_err(|e| fat_error("open", e))?;
    let replaced = fs.root_dir().open_file(name).is_ok();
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
    Ok(replaced)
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
    /// fatfs follows a looping cluster chain forever, so the bytes it may read are counted.
    reads_left: u64,
}

impl Window {
    fn new(file: File, base: u64, len: u64) -> Self {
        Window {
            file,
            base,
            len,
            pos: 0,
            reads_left: len / FAT_READ_SHARE + FAT_READ_BASE,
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
        self.reads_left = self.reads_left.checked_sub(n as u64).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "a cluster chain has no end")
        })?;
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
