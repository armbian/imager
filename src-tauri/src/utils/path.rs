// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Path manipulation helpers used across the application.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::app_cache_dir;
use crate::errors::{AppError, ErrorCode};
use crate::{log_error, log_info, log_warn};

const MODULE: &str = "utils::path";

/// Validate that a path resolves to within the cache directory, returning its
/// canonical form. Canonicalizes both paths to defeat symlink/traversal tricks.
pub fn validate_cache_path(path: &Path) -> Result<PathBuf, AppError> {
    validate_path_in_cache(path, &app_cache_dir())
}

fn unresolved(what: &str, e: std::io::Error) -> AppError {
    AppError::new(ErrorCode::Unknown, e).context(what)
}

pub fn validate_path_in_cache(path: &Path, cache_dir: &Path) -> Result<PathBuf, AppError> {
    let cache_dir = cache_dir
        .canonicalize()
        .map_err(|e| unresolved("Failed to resolve cache directory", e))?;
    let canonical_path = path
        .canonicalize()
        .map_err(|e| unresolved("Failed to resolve path", e))?;
    if !canonical_path.starts_with(&cache_dir) {
        return Err(AppError::new(
            ErrorCode::Unknown,
            "Cannot operate on files outside cache directory",
        ));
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
pub fn validate_file_name(name: &str) -> Result<&str, AppError> {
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
        Err(AppError::new(
            ErrorCode::InvalidFileName,
            format!("Refused file name: {name:?}"),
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

fn refuse_image(path: &Path, problem: &ImageFileProblem) -> AppError {
    let e = image_problem_err(path, problem, ErrorCode::ImageMissing);
    log_error!(MODULE, "Refusing image: {}", e);
    e
}

fn image_problem_err(path: &Path, problem: &ImageFileProblem, gone: ErrorCode) -> AppError {
    match problem {
        ImageFileProblem::Unreadable(e) => AppError::new(
            match e.kind() {
                ErrorKind::NotFound => gone,
                _ => ErrorCode::Unknown,
            },
            format!("Failed to read image file info for {path:?}: {e}"),
        ),
        ImageFileProblem::NotRegular(kind) => AppError::new(
            ErrorCode::ImageInvalid,
            format!("image {path:?} is a {kind}, not a regular file"),
        ),
        ImageFileProblem::Empty => AppError::new(
            ErrorCode::ImageInvalid,
            format!("image {path:?} is empty (0 bytes)"),
        ),
    }
}

/// Length of `path` when it is a non-empty regular file (symlinks followed), checked without opening it.
pub fn check_image(path: &Path) -> Result<u64, AppError> {
    inspect_image_file(path).map_err(|problem| refuse_image(path, &problem))
}

/// The same check over metadata already in hand, such as an open handle's.
pub fn check_image_metadata(path: &Path, meta: &std::fs::Metadata) -> Result<u64, AppError> {
    classify_image_metadata(meta).map_err(|problem| refuse_image(path, &problem))
}

/// Like `check_image`, but also deletes `path` when it is an empty regular file.
pub fn discard_if_empty(path: &Path) -> Result<u64, AppError> {
    inspect_image_file(path).map_err(|problem| {
        let e = image_problem_err(path, &problem, ErrorCode::Unknown);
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

/// The name without its compression extension, or as it is when it has none
pub fn strip_compression_ext(filename: &str) -> &str {
    match filename.rsplit_once('.') {
        Some((stem, ext)) if crate::config::images::COMPRESSED_EXTENSIONS.contains(&ext) => stem,
        _ => filename,
    }
}

/// Whether a write must unpack this file first, by its extension.
pub fn needs_decompression(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    crate::config::images::COMPRESSED_EXTENSIONS.contains(&ext.to_lowercase().as_str())
}

/// Length of an image a writer may send as it is: an archive would replace what the disk holds with itself.
pub fn check_raw_image(path: &Path) -> Result<u64, AppError> {
    if needs_decompression(path) {
        let e = AppError::new(
            ErrorCode::ImageInvalid,
            format!("image {path:?} is still compressed"),
        );
        log_error!(MODULE, "Refusing image: {}", e);
        return Err(e);
    }
    check_image(path)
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

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };

    // SAFETY: the handle is checked, used here only and closed once.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            // Any other refusal, such as the process of another user, means that it exists.
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        // A process that ended can still be opened while somebody holds it, but its handle is signaled.
        let ended = WaitForSingleObject(process, 0) == WAIT_OBJECT_0;
        CloseHandle(process);
        !ended
    }
}

/// Whether what process `pid` left can go: never while it runs, nor when it is this one.
pub fn owner_is_gone(pid: u32) -> bool {
    pid != std::process::id() && !process_alive(pid)
}

pub fn older_than_stale_limit(modified: Option<std::time::SystemTime>) -> bool {
    modified
        .and_then(|m| m.elapsed().ok())
        .is_none_or(|age| age.as_secs() >= crate::config::cache::STALE_TEMP_SECS)
}

/// Whether a temp leftover can go at startup: once its owner is gone, or by age when the name has no owner.
pub fn leftover_is_stale(name: &str, modified: Option<std::time::SystemTime>) -> bool {
    owner_pid(name).map_or_else(|| older_than_stale_limit(modified), owner_is_gone)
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
