// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Path manipulation helpers used across the application.

use std::path::{Component, Path, PathBuf};

use super::{app_cache_dir, tagged, TAG_IMAGE_INVALID};
use crate::{log_error, log_info, log_warn};

const MODULE: &str = "utils::path";

pub const TAG_INVALID_FILE_NAME: &str = "[INVALID_FILE_NAME]";

/// Validate that a path resolves to within the cache directory, returning its
/// canonical form. Canonicalizes both paths to defeat symlink/traversal tricks.
pub fn validate_cache_path(path: &Path) -> Result<PathBuf, String> {
    validate_path_in_cache(path, &app_cache_dir())
}

pub fn validate_path_in_cache(path: &Path, cache_dir: &Path) -> Result<PathBuf, String> {
    let cache_dir = cache_dir
        .canonicalize()
        .map_err(|e| format!("Failed to resolve cache directory: {}", e))?;
    let canonical_path = path
        .canonicalize()
        .map_err(|e| format!("Failed to resolve path: {}", e))?;
    if !canonical_path.starts_with(&cache_dir) {
        return Err("Cannot operate on files outside cache directory".to_string());
    }
    Ok(canonical_path)
}

// Windows opens a device for these even with an extension and trailing spaces on the stem.
fn is_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    crate::config::images::RESERVED_DEVICE_NAMES
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem))
}

/// Accept `name` only as one plain file name that stays inside the directory it is joined to, on every OS.
pub fn validate_file_name(name: &str) -> Result<&str, String> {
    // `\` and `:` are separators or drive prefixes on Windows only, so refuse them everywhere.
    let plain = !name.is_empty()
        && name.len() <= crate::config::images::MAX_FILE_NAME_LEN
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.ends_with(['.', ' '])
        && !is_reserved_device_name(name);
    let mut components = Path::new(name).components();
    let single = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(c)), None) if c == name
    );
    if plain && single {
        Ok(name)
    } else {
        Err(format!(
            "{TAG_INVALID_FILE_NAME} Refused file name: {name:?}"
        ))
    }
}

enum ImageFileProblem {
    Unreadable(std::io::Error),
    NotRegular(&'static str),
    Empty,
}

fn file_kind(file_type: &std::fs::FileType) -> &'static str {
    if file_type.is_dir() {
        return "directory";
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if file_type.is_fifo() {
            return "FIFO";
        }
        if file_type.is_block_device() {
            return "block device";
        }
        if file_type.is_char_device() {
            return "character device";
        }
        if file_type.is_socket() {
            return "socket";
        }
    }
    "special file"
}

// A stat never opens the file, so a FIFO cannot block here.
fn inspect_image_file(path: &Path) -> Result<u64, ImageFileProblem> {
    let meta = std::fs::metadata(path).map_err(ImageFileProblem::Unreadable)?;
    classify_image_metadata(&meta)
}

fn classify_image_metadata(meta: &std::fs::Metadata) -> Result<u64, ImageFileProblem> {
    if !meta.is_file() {
        return Err(ImageFileProblem::NotRegular(file_kind(&meta.file_type())));
    }
    if meta.len() == 0 {
        return Err(ImageFileProblem::Empty);
    }
    Ok(meta.len())
}

fn refuse_image(path: &Path, problem: &ImageFileProblem) -> String {
    let e = image_problem_err(path, problem);
    log_error!(MODULE, "Refusing image: {}", e);
    e
}

fn image_problem_err(path: &Path, problem: &ImageFileProblem) -> String {
    match problem {
        ImageFileProblem::Unreadable(e) => {
            format!("Failed to read image file info for {path:?}: {e}")
        }
        ImageFileProblem::NotRegular(kind) => tagged(
            TAG_IMAGE_INVALID,
            format!("image {path:?} is a {kind}, not a regular file"),
        ),
        ImageFileProblem::Empty => tagged(
            TAG_IMAGE_INVALID,
            format!("image {path:?} is empty (0 bytes)"),
        ),
    }
}

/// Length of `path` when it is a non-empty regular file (symlinks followed), checked without opening it.
pub fn ensure_regular_nonempty(path: &Path) -> Result<u64, String> {
    inspect_image_file(path).map_err(|problem| refuse_image(path, &problem))
}

/// The same check over metadata already in hand, such as an open handle's.
pub fn ensure_regular_nonempty_metadata(
    path: &Path,
    meta: &std::fs::Metadata,
) -> Result<u64, String> {
    classify_image_metadata(meta).map_err(|problem| refuse_image(path, &problem))
}

/// Like `ensure_regular_nonempty`, but also deletes `path` when it is an empty regular file.
pub fn discard_if_empty(path: &Path) -> Result<u64, String> {
    inspect_image_file(path).map_err(|problem| {
        let e = image_problem_err(path, &problem);
        if matches!(problem, ImageFileProblem::Empty) {
            match std::fs::remove_file(path) {
                Ok(()) => log_error!(MODULE, "Removed empty output: {}", e),
                Err(rm) => log_error!(MODULE, "Failed to remove empty output: {} ({})", e, rm),
            }
        } else {
            log_error!(MODULE, "Refusing output: {}", e);
        }
        e
    })
}

/// Strip a compression extension (.xz, .gz, .bz2, .zst), returning the original if none matches
pub fn strip_compression_ext(filename: &str) -> &str {
    for ext in &[".xz", ".gz", ".bz2", ".zst"] {
        if let Some(stripped) = filename.strip_suffix(ext) {
            return stripped;
        }
    }
    filename
}

/// `<pid>.<nanos>`, so concurrent and repeated runs never pick the same temp name.
pub fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}.{}", std::process::id(), nanos)
}

// Temp names from unique_suffix start with `<pid>.`.
fn owner_pid(name: &str) -> Option<u32> {
    name.split_once('.')?.0.parse().ok()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn process_alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // Signal 0 only checks that the process exists; EPERM means it exists under another user.
    let exists = unsafe { libc::kill(pid, 0) } == 0;
    exists || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

pub fn older_than_stale_limit(modified: Option<std::time::SystemTime>) -> bool {
    modified
        .and_then(|m| m.elapsed().ok())
        .is_none_or(|age| age.as_secs() >= crate::config::cache::STALE_TEMP_SECS)
}

/// Whether a temp leftover can go at startup: never while its owner pid runs, else by pid death or age.
pub fn leftover_is_stale(name: &str, modified: Option<std::time::SystemTime>) -> bool {
    let Some(pid) = owner_pid(name) else {
        return older_than_stale_limit(modified);
    };
    if pid == std::process::id() {
        return false;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let _ = modified;
        !process_alive(pid)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        older_than_stale_limit(modified)
    }
}

/// Remove the entries directly inside `dir` that `is_stale(name, metadata)` accepts, never following a link.
pub fn sweep_dir(
    module: &str,
    dir: &Path,
    is_stale: impl Fn(&str, &std::fs::Metadata) -> bool,
) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if !is_stale(&entry.file_name().to_string_lossy(), &meta) {
            continue;
        }
        let result = if meta.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match result {
            Ok(()) => {
                removed += 1;
                log_info!(module, "Removed leftover {}", path.display());
            }
            Err(e) => log_warn!(
                module,
                "Failed to remove leftover {}: {}",
                path.display(),
                e
            ),
        }
    }
    removed
}

/// A fresh, created directory under the system temp dir for one test.
#[cfg(test)]
pub fn test_scratch_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("armbian-imager-{tag}-{}", unique_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/path.rs"]
mod tests;
