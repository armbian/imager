// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! TAR archive extraction for QDL images. Archives contain flash/prog_firehose_ddr.elf (Sahara programmer),
//! flash/rawprogram0.xml (partition instructions), flash/patch0.xml (post-flash patches), and partition images.
//! A UFS archive has one pair of XML files for each LUN, and may bring a provision.xml.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use tar::EntryType;

use crate::config;
use crate::utils::{
    is_disk_full, save_failed, says_damaged, tagged, unpacker, TAG_IMAGE_DAMAGED, TAG_IMAGE_INVALID,
};
use crate::{log_error, log_info};

/// Partition instructions every QDL archive carries
pub const RAWPROGRAM_XML: &str = "rawprogram0.xml";

/// Optional post-flash patches beside `RAWPROGRAM_XML`
pub const PATCH_XML: &str = "patch0.xml";

/// Optional layout for a UFS module that has none yet
pub const PROVISION_XML: &str = "provision.xml";

/// Required files that must exist after extraction for QDL flashing
pub const REQUIRED_FILES: &[&str] = &[RAWPROGRAM_XML];

/// The firehose programmer ELF (required for Sahara upload)
pub const FIREHOSE_ELF: &str = "prog_firehose_ddr.elf";

pub fn validate_extraction_paths(output_dir: &Path, extract_dir: &Path) -> Result<(), String> {
    for path in [output_dir, extract_dir] {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Ok(_) => {
                return Err(format!(
                    "Refusing non-directory QDL extraction path {}",
                    path.display()
                ))
            }
            Err(e) => {
                return Err(format!(
                    "Could not inspect QDL extraction path {}: {e}",
                    path.display()
                ))
            }
        }
    }
    Ok(())
}

/// Extract a QDL TAR archive under `output_dir`, validate the required flash
/// files are present, and return the directory holding them. Stops with an error once `cancelled` is set.
pub fn extract_qdl_archive(
    tar_path: &Path,
    output_dir: &Path,
    cancelled: &AtomicBool,
) -> Result<PathBuf, String> {
    log_info!(
        "qdl::extract",
        "Extracting QDL archive: {} -> {}",
        tar_path.display(),
        output_dir.display()
    );

    let extract_dir = extraction_dir(output_dir);
    if extract_dir.exists() {
        fs::remove_dir_all(&extract_dir)
            .map_err(|e| save_failed("Failed to clean existing extraction directory", &e))?;
    }
    fs::create_dir_all(&extract_dir)
        .map_err(|e| save_failed("Failed to create extraction directory", &e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            &extract_dir,
            fs::Permissions::from_mode(config::autoconfig::DIR_MODE),
        )
        .map_err(|e| save_failed("Failed to protect extraction directory", &e))?;
    }

    let mut reader = ArchiveReader {
        inner: open_tar_reader(tar_path)?,
        cancelled,
        delivered: 0,
    };
    safe_unpack(&mut reader, &extract_dir)?;
    if reader.delivered == 0 {
        return Err(tagged(TAG_IMAGE_DAMAGED, "the archive holds nothing"));
    }

    let flash_dir = find_flash_dir(&extract_dir)?;
    validate_required_files(&flash_dir)?;

    log_info!(
        "qdl::extract",
        "Extraction complete. Flash directory: {}",
        flash_dir.display()
    );

    Ok(flash_dir)
}

/// One for each running copy of the app: two of them never write a board from the same folder.
pub fn extraction_dir(output_dir: &Path) -> PathBuf {
    output_dir.join(format!(
        "{}.{}",
        std::process::id(),
        config::flash::QDL_EXTRACT_DIR
    ))
}

struct ArchiveReader<'a> {
    inner: Box<dyn std::io::Read>,
    cancelled: &'a AtomicBool,
    delivered: u64,
}

impl std::io::Read for ArchiveReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("cancelled"));
        }
        let read = self.inner.read(buf)?;
        self.delivered += read as u64;
        Ok(read)
    }
}

/// Find the flash-files directory in the extracted archive (a "flash" dir or
/// rawprogram0.xml directly), handling nesting like arduino-images/flash/.
fn find_flash_dir(extract_dir: &Path) -> Result<PathBuf, String> {
    if extract_dir.join(RAWPROGRAM_XML).exists() {
        return Ok(extract_dir.to_path_buf());
    }

    if let Some(flash_dir) = find_dir_recursive(extract_dir, "flash", 3) {
        if flash_dir.join(RAWPROGRAM_XML).exists() {
            return Ok(flash_dir);
        }
    }

    // Last resort: locate rawprogram0.xml anywhere in the tree.
    if let Some(parent) = find_file_parent(extract_dir, RAWPROGRAM_XML, 4) {
        return Ok(parent);
    }

    Err(bad_archive(
        "Could not find flash directory or rawprogram0.xml in the extracted archive. \
         The archive may be corrupt or in an unsupported format.",
    ))
}

/// Recursively search for a directory with a given name, up to max_depth levels
fn find_dir_recursive(base: &Path, name: &str, max_depth: u32) -> Option<PathBuf> {
    if max_depth == 0 {
        return None;
    }

    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some(name) {
                return Some(path);
            }
            if let Some(found) = find_dir_recursive(&path, name, max_depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Find the parent directory of a file, searching recursively up to max_depth
fn find_file_parent(base: &Path, filename: &str, max_depth: u32) -> Option<PathBuf> {
    if max_depth == 0 {
        return None;
    }

    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().and_then(|n| n.to_str()) == Some(filename) {
            return Some(base.to_path_buf());
        }
        if path.is_dir() {
            if let Some(found) = find_file_parent(&path, filename, max_depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Validate that all required files for QDL flashing exist in the flash directory
fn validate_required_files(flash_dir: &Path) -> Result<(), String> {
    if !flash_dir.join(FIREHOSE_ELF).exists() {
        log_error!(
            "qdl::extract",
            "Missing firehose programmer: {}",
            FIREHOSE_ELF
        );
        return Err(bad_archive(format!(
            "Missing required file: {}. The archive may be incomplete.",
            FIREHOSE_ELF
        )));
    }

    for filename in REQUIRED_FILES {
        if !flash_dir.join(filename).exists() {
            log_error!("qdl::extract", "Missing required file: {}", filename);
            return Err(bad_archive(format!(
                "Missing required file: {}. The archive may be incomplete.",
                filename
            )));
        }
    }

    Ok(())
}

/// The tar inside a board archive (.tar, .tar.xz, .tar.gz, .tar.bz2, .tar.zst).
pub fn open_tar_reader(path: &Path) -> Result<Box<dyn std::io::Read>, String> {
    let file =
        fs::File::open(path).map_err(|e| bad_archive(format!("Failed to open archive: {e}")))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    unpacker(ext, std::io::BufReader::new(file))
        .map_err(|e| unreadable_archive("Failed to open archive", &e))
}

fn bad_archive(detail: impl std::fmt::Display) -> String {
    tagged(TAG_IMAGE_INVALID, detail)
}

/// The archive itself is wrong only when its decoder says so.
fn unreadable_archive(what: &str, e: &std::io::Error) -> String {
    let tag = if says_damaged(e) {
        TAG_IMAGE_DAMAGED
    } else {
        TAG_IMAGE_INVALID
    };
    tagged(tag, format!("{what}: {e}"))
}

/// Unpack only regular files and directories: no `..` (CWE-22 ZipSlip), links, devices or FIFOs.
fn safe_unpack<R: std::io::Read>(reader: R, extract_dir: &Path) -> Result<(), String> {
    let mut archive = tar::Archive::new(reader);
    archive.set_preserve_permissions(false);
    archive.set_unpack_xattrs(false);
    // tar stops the whole extraction when it cannot date a folder.
    archive.set_preserve_mtime(false);

    for entry in archive
        .entries()
        .map_err(|e| unreadable_archive("Failed to read archive entries", &e))?
    {
        let mut entry =
            entry.map_err(|e| unreadable_archive("Failed to read archive entry", &e))?;
        let path = entry
            .path()
            .map_err(|e| bad_archive(format!("Failed to read entry path: {e}")))?
            .into_owned();

        for component in path.components() {
            if matches!(component, Component::ParentDir) {
                return Err(bad_archive("Archive contains path traversal entry (../)"));
            }
        }

        let entry_type = entry.header().entry_type();
        match entry_type {
            EntryType::Regular | EntryType::Continuous | EntryType::Directory => {}
            EntryType::XGlobalHeader
            | EntryType::XHeader
            | EntryType::GNULongName
            | EntryType::GNULongLink => continue,
            other => {
                log_error!(
                    "qdl::extract",
                    "Refusing archive entry of type {:?}: {}",
                    other,
                    path.display()
                );
                return Err(bad_archive(format!(
                    "Archive contains an unsupported entry ({:?}): {}",
                    other,
                    path.display()
                )));
            }
        }

        let full_path = extract_dir.join(&path);
        entry.unpack_in(extract_dir).map_err(|e| {
            let what = format!("Failed to extract {}", full_path.display());
            // The rest comes from reading the archive.
            if is_disk_full(&e) || e.kind() == ErrorKind::PermissionDenied {
                save_failed(&what, &e)
            } else {
                unreadable_archive(&what, &e)
            }
        })?;
    }

    // tar stops at its own end mark: the checksum of a compressed archive comes after it.
    std::io::copy(&mut archive.into_inner(), &mut std::io::sink())
        .map_err(|e| unreadable_archive("The archive is damaged", &e))?;
    Ok(())
}

/// Resolve a rawprogram `filename` from `flash_dir`, refusing any path that leaves `root` (links included).
pub fn resolve_flash_file(
    root: &Path,
    flash_dir: &Path,
    filename: &str,
) -> Result<PathBuf, String> {
    let outside = || {
        log_error!(
            "qdl::extract",
            "Refusing rawprogram file outside the extraction: {:?}",
            filename
        );
        format!(
            "rawprogram0.xml points outside the extracted archive: {:?}",
            filename
        )
    };
    let root = root
        .canonicalize()
        .map_err(|e| format!("Failed to resolve the extraction directory: {}", e))?;
    let mut resolved = flash_dir
        .canonicalize()
        .map_err(|e| format!("Failed to resolve the flash directory: {}", e))?;
    if !resolved.starts_with(&root) {
        return Err(outside());
    }
    for component in Path::new(filename).components() {
        match component {
            Component::Normal(part) => resolved.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !resolved.pop() || !resolved.starts_with(&root) {
                    return Err(outside());
                }
            }
            Component::RootDir | Component::Prefix(_) => return Err(outside()),
        }
    }
    if !resolved.starts_with(&root) {
        return Err(outside());
    }
    match resolved.canonicalize() {
        Ok(real) if real.starts_with(&root) => Ok(resolved),
        Ok(_) => Err(outside()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(resolved),
        Err(e) => Err(format!("Failed to resolve {:?}: {}", filename, e)),
    }
}

/// Clean up an extracted QDL archive directory
pub fn cleanup_extraction(extract_dir: &Path) {
    if extract_dir.exists() {
        log_info!(
            "qdl::extract",
            "Cleaning up extraction directory: {}",
            extract_dir.display()
        );
        if let Err(e) = fs::remove_dir_all(extract_dir) {
            log_error!(
                "qdl::extract",
                "Failed to clean up extraction directory: {}",
                e
            );
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/qdl/extract.rs"]
mod tests;
