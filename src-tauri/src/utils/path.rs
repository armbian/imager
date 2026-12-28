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
mod tests {
    use super::*;

    #[test]
    fn test_strip_compression_ext() {
        assert_eq!(strip_compression_ext("image.img.xz"), "image.img");
        assert_eq!(strip_compression_ext("image.img.gz"), "image.img");
        assert_eq!(strip_compression_ext("image.img.bz2"), "image.img");
        assert_eq!(strip_compression_ext("image.img.zst"), "image.img");
        assert_eq!(strip_compression_ext("image.img"), "image.img");
        assert_eq!(strip_compression_ext("no-extension"), "no-extension");
    }

    #[test]
    fn path_in_cache_is_canonical_and_contained() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("cache");
        std::fs::create_dir_all(cache.join("sub")).unwrap();
        let inside = validate_path_in_cache(&cache.join("sub/../sub"), &cache).unwrap();
        assert_eq!(inside, cache.canonicalize().unwrap().join("sub"));
        assert!(validate_path_in_cache(&cache.join(".."), &cache).is_err());
        assert!(validate_path_in_cache(&cache.join("missing"), &cache).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn path_in_cache_refuses_a_symlink_out() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("cache");
        let outside = root.path().join("outside");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, cache.join("link")).unwrap();
        assert!(validate_path_in_cache(&cache.join("link"), &cache).is_err());
    }

    #[test]
    fn sweep_dir_removes_only_what_the_predicate_accepts() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("work");
        std::fs::create_dir_all(dir.join("nested").join("deep")).unwrap();
        std::fs::write(dir.join("nested").join("deep").join("f"), b"x").unwrap();
        std::fs::write(dir.join("stale.img"), b"x").unwrap();
        std::fs::write(dir.join("keep.img"), b"x").unwrap();
        let outside = root.path().join("stale.img");
        std::fs::write(&outside, b"x").unwrap();

        let removed = sweep_dir("test", &dir, |name, _| name != "keep.img");
        assert_eq!(removed, 2);
        assert!(!dir.join("stale.img").exists());
        assert!(!dir.join("nested").exists());
        assert!(dir.join("keep.img").exists());
        assert!(outside.exists(), "nothing outside the dir");
        assert_eq!(
            sweep_dir("test", &root.path().join("missing"), |_, _| true),
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn sweep_dir_removes_a_link_but_not_its_target() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("work");
        let target = root.path().join("target");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("f"), b"x").unwrap();
        std::os::unix::fs::symlink(&target, dir.join("link")).unwrap();

        assert_eq!(sweep_dir("test", &dir, |_, _| true), 1);
        assert!(!dir.join("link").exists());
        assert!(target.join("f").exists());
    }

    #[test]
    fn leftover_without_a_pid_goes_only_once_old() {
        let now = std::time::SystemTime::now();
        let old = now - std::time::Duration::from_secs(crate::config::cache::STALE_TEMP_SECS + 1);
        assert!(!leftover_is_stale("qdl-extract", Some(now)));
        assert!(leftover_is_stale("qdl-extract", Some(old)));
        assert!(leftover_is_stale("qdl-extract", None));
        let ours = format!("{}.1.img", std::process::id());
        assert!(!leftover_is_stale(&ours, Some(old)));
    }

    #[test]
    fn a_recent_qdl_extraction_survives_the_startup_sweep() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("qdl-temp");
        let live = dir.join("qdl-extract");
        let crashed = dir.join("leftover");
        std::fs::create_dir_all(&live).unwrap();
        std::fs::create_dir_all(&crashed).unwrap();
        filetime::set_file_mtime(&crashed, filetime::FileTime::zero()).unwrap();

        let removed = sweep_dir("test", &dir, |name, meta| {
            leftover_is_stale(name, meta.modified().ok())
        });
        assert_eq!(removed, 1);
        assert!(live.exists(), "another instance may be flashing from it");
        assert!(!crashed.exists());
    }

    #[test]
    fn file_name_accepts_a_plain_name() {
        assert_eq!(validate_file_name("x.img.xz"), Ok("x.img.xz"));
        assert_eq!(
            validate_file_name("Armbian_25.8.1_Rock-5b_noble_vendor_6.1.115.img.xz"),
            Ok("Armbian_25.8.1_Rock-5b_noble_vendor_6.1.115.img.xz")
        );
        assert_eq!(validate_file_name("x..img.xz"), Ok("x..img.xz"));
        assert_eq!(validate_file_name("console.img"), Ok("console.img"));
        assert_eq!(validate_file_name("com10.img"), Ok("com10.img"));
        assert_eq!(validate_file_name("x.con.img"), Ok("x.con.img"));
        // No percent-decoding: an encoded backslash stays literal text.
        assert_eq!(validate_file_name("x%5C..img.xz"), Ok("x%5C..img.xz"));
    }

    #[test]
    fn file_name_refuses_anything_that_could_leave_the_dir() {
        let too_long = "a".repeat(crate::config::images::MAX_FILE_NAME_LEN + 1);
        for bad in [
            "",
            ".",
            "..",
            "..\\..\\x.img.xz",
            "C:\\x.img.xz",
            "C:x.img.xz",
            "\\\\server\\share\\x.img.xz",
            "a/b",
            "/x.img.xz",
            "../x.img.xz",
            "x\0.img.xz",
            "x.img.",
            "x.img ",
            "CON",
            "CON.img",
            "nul.img.xz",
            "com1.img",
            "Lpt9.img",
            "aux .img",
            "COM\u{b9}.img",
            too_long.as_str(),
        ] {
            let err = validate_file_name(bad).unwrap_err();
            assert!(err.starts_with(TAG_INVALID_FILE_NAME), "{bad:?}: {err}");
        }
        let longest = "a".repeat(crate::config::images::MAX_FILE_NAME_LEN);
        assert!(validate_file_name(&longest).is_ok());
    }

    fn refused(r: Result<u64, String>) -> String {
        let err = r.unwrap_err();
        assert!(err.starts_with(TAG_IMAGE_INVALID), "{err}");
        err
    }

    #[test]
    fn a_regular_image_gives_its_length() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.img");
        std::fs::write(&file, [0u8; 300]).unwrap();
        assert_eq!(ensure_regular_nonempty(&file), Ok(300));
    }

    #[test]
    fn an_empty_image_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.img");
        std::fs::write(&file, b"").unwrap();
        assert!(refused(ensure_regular_nonempty(&file)).contains("is empty (0 bytes)"));
        assert!(file.exists(), "the check never deletes");
    }

    #[test]
    fn a_directory_image_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(refused(ensure_regular_nonempty(dir.path())).contains("is a directory"));
    }

    #[test]
    fn a_missing_image_is_an_untagged_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = ensure_regular_nonempty(&dir.path().join("missing")).unwrap_err();
        assert!(err.starts_with("Failed to read image file info"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_judged_by_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let full = dir.path().join("full.img");
        let empty = dir.path().join("empty.img");
        std::fs::write(&full, [1u8; 512]).unwrap();
        std::fs::write(&empty, b"").unwrap();
        std::os::unix::fs::symlink(&full, dir.path().join("to-full")).unwrap();
        std::os::unix::fs::symlink(&empty, dir.path().join("to-empty")).unwrap();
        assert_eq!(
            ensure_regular_nonempty(&dir.path().join("to-full")),
            Ok(512)
        );
        refused(ensure_regular_nonempty(&dir.path().join("to-empty")));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_fifo_is_refused_without_blocking() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("pipe.img");
        let c_path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ensure_regular_nonempty(&fifo));
        });
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the check must not block on a FIFO");
        assert!(refused(result).contains("is a FIFO"));
    }

    #[test]
    fn discard_removes_only_an_empty_regular_file() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty.img");
        let full = dir.path().join("full.img");
        std::fs::write(&empty, b"").unwrap();
        std::fs::write(&full, [1u8; 4]).unwrap();
        refused(discard_if_empty(&empty));
        assert!(!empty.exists());
        assert_eq!(discard_if_empty(&full), Ok(4));
        assert!(full.exists());
        refused(discard_if_empty(dir.path()));
        assert!(dir.path().exists());
    }
}
