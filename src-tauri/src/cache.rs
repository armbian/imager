// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Persistent cache for downloaded Armbian images with size limits and LRU
//! eviction. All operations are guarded by a global Mutex.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use once_cell::sync::Lazy;

use crate::config::cache::UFS_PRESET_PURGE_MARKER;
use crate::config::images::{CACHED_ARCHIVE_EXT, CACHED_IMAGE_EXT, DOWNLOAD_SUFFIX};
use crate::errors::{AppError, ErrorCode};
use crate::qdl::boards::is_ufs_build_filename;
use crate::utils::{
    app_cache_dir, assets_dir, discard_if_empty, images_dir, not_saved, older_than_stale_limit,
    owner_is_gone, parse_armbian_filename, sweep_dir, validate_file_name, validate_path_in_cache,
};
use crate::{log_debug, log_error, log_info, log_warn};

const MODULE: &str = "cache";

pub use crate::config::cache::DEFAULT_MAX_SIZE;

/// Serializes cache operations, e.g. eviction racing a download
static CACHE_LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));

fn unreadable(what: &str, e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::CacheUnreadable, e).context(what)
}

fn lock_cache() -> Result<MutexGuard<'static, ()>, AppError> {
    CACHE_LOCK
        .lock()
        .map_err(|e| unreadable("Failed to acquire cache lock", e))
}

/// Cache entry with metadata for LRU eviction
#[derive(Debug)]
struct CacheEntry {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

/// Get the image cache directory path
pub fn get_images_cache_dir() -> PathBuf {
    images_dir()
}

/// Total size of all cached images in bytes (0 if the directory is missing)
pub fn calculate_cache_size() -> Result<u64, AppError> {
    let _lock = lock_cache()?;

    calculate_cache_size_internal(&images_dir(), &assets_dir())
}

/// Cache size split by category: flashable images vs assets (board/vendor
/// photos and API JSON). `total` is the sum of the two.
#[derive(serde::Serialize)]
pub struct CacheBreakdown {
    pub images: u64,
    pub assets: u64,
    pub total: u64,
}

/// Cache size broken down into the flashable-image cache and the assets cache.
pub fn calculate_cache_breakdown() -> Result<CacheBreakdown, AppError> {
    let _lock = lock_cache()?;

    let images = recursive_dir_size(&images_dir());
    let assets = recursive_dir_size(&assets_dir());

    Ok(CacheBreakdown {
        images,
        assets,
        total: images + assets,
    })
}

/// Recursively sum the byte size of every file under `dir` (0 if absent).
/// Unreadable entries are skipped rather than failing the whole walk.
fn recursive_dir_size(dir: &Path) -> u64 {
    if !dir.exists() {
        return 0;
    }

    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            log_warn!(MODULE, "Failed to read directory {}: {}", dir.display(), e);
            return 0;
        }
    };

    let mut total_size: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total_size += recursive_dir_size(&path);
        } else if path.is_file() {
            if let Ok(metadata) = fs::metadata(&path) {
                total_size += metadata.len();
            }
        }
    }

    total_size
}

/// Sum of the OS image cache and the assets cache. Caller must hold the cache lock.
fn calculate_cache_size_internal(images: &Path, assets: &Path) -> Result<u64, AppError> {
    let images_size = recursive_dir_size(images);
    let assets_size = recursive_dir_size(assets);
    let total_size = images_size + assets_size;

    log_debug!(
        MODULE,
        "Cache size: {} bytes (images: {}, assets: {})",
        total_size,
        images_size,
        assets_size
    );

    Ok(total_size)
}

/// Cached files sorted oldest-first for LRU eviction.
/// Caller must hold the cache lock; this function does not.
fn get_cached_files_by_age_internal(cache_dir: &Path) -> Result<Vec<CacheEntry>, AppError> {
    if !cache_dir.exists() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(cache_dir).map_err(|e| {
        log_error!(MODULE, "Failed to read cache directory: {}", e);
        unreadable("Failed to read cache directory", e)
    })?;

    let mut files: Vec<CacheEntry> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && !is_download_of_another_copy(&entry.file_name().to_string_lossy()) {
            if let Ok(metadata) = fs::metadata(&path) {
                let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                files.push(CacheEntry {
                    path,
                    size: metadata.len(),
                    modified,
                });
            }
        }
    }

    files.sort_by_key(|a| a.modified);

    Ok(files)
}

/// Evict oldest files (by mtime) until the cache is under the given limit
pub fn evict_to_size(max_size: u64) -> Result<(), AppError> {
    let _lock = lock_cache()?;

    evict_to_size_internal(&images_dir(), &assets_dir(), max_size)
}

/// Counts both dirs toward the limit but deletes only from `images`; caller holds the cache lock.
fn evict_to_size_internal(images: &Path, assets: &Path, max_size: u64) -> Result<(), AppError> {
    let current_size = calculate_cache_size_internal(images, assets)?;

    if current_size <= max_size {
        log_debug!(
            MODULE,
            "Cache size {} is within limit {}, no eviction needed",
            current_size,
            max_size
        );
        return Ok(());
    }

    log_info!(
        MODULE,
        "Cache size {} exceeds limit {}, evicting oldest files",
        current_size,
        max_size
    );

    let files = get_cached_files_by_age_internal(images)?;
    let mut freed_space: u64 = 0;
    let target_free = current_size - max_size;

    for entry in files {
        if freed_space >= target_free {
            break;
        }

        log_info!(MODULE, "Evicting cached file: {}", entry.path.display());

        if let Err(e) = fs::remove_file(&entry.path) {
            log_warn!(MODULE, "Failed to remove cached file: {}", e);
            continue;
        }

        freed_space += entry.size;
    }

    log_info!(MODULE, "Evicted {} bytes from cache", freed_space);

    Ok(())
}

/// Recursively delete the contents of `dir`, leaving `dir` itself in place.
/// Returns (removed_files, failed_files).
fn clear_dir_contents(dir: &Path) -> (u32, u32) {
    let mut removed = 0;
    let mut failed = 0;

    if !dir.exists() {
        return (removed, failed);
    }

    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            log_warn!(MODULE, "Failed to read directory {}: {}", dir.display(), e);
            return (removed, failed);
        }
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (sub_removed, sub_failed) = clear_dir_contents(&path);
            removed += sub_removed;
            failed += sub_failed;
            if let Err(e) = fs::remove_dir(&path) {
                log_warn!(MODULE, "Failed to remove dir {}: {}", path.display(), e);
            }
        } else if !is_download_of_another_copy(&entry.file_name().to_string_lossy()) {
            match fs::remove_file(&path) {
                Ok(()) => {
                    removed += 1;
                    log_debug!(MODULE, "Removed: {}", path.display());
                }
                Err(e) => {
                    failed += 1;
                    log_warn!(MODULE, "Failed to remove {}: {}", path.display(), e);
                }
            }
        }
    }

    (removed, failed)
}

/// Remove all cached data (OS images and assets). Leaves logs, transient flash
/// dirs, and the settings store untouched.
pub fn clear_cache() -> Result<(), AppError> {
    let _lock = lock_cache()?;

    let result = clear_cache_internal(&images_dir(), &assets_dir());

    // Drop picture_cache metadata so the next request reloads from empty disk.
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async {
            crate::picture_cache::reset_meta().await;
        });
    }

    result
}

/// Caller must hold the cache lock.
fn clear_cache_internal(images: &Path, assets: &Path) -> Result<(), AppError> {
    log_info!(
        MODULE,
        "Clearing cache: images={}, assets={}",
        images.display(),
        assets.display()
    );

    let (img_removed, img_failed) = clear_dir_contents(images);
    let (asset_removed, asset_failed) = clear_dir_contents(assets);

    let removed_count = img_removed + asset_removed;
    let failed_count = img_failed + asset_failed;

    log_info!(
        MODULE,
        "Cache cleared: {} files removed, {} failed",
        removed_count,
        failed_count
    );

    if failed_count > 0 {
        return Err(AppError::new(
            ErrorCode::Unknown,
            format!("Failed to remove {} cached files", failed_count),
        ));
    }

    Ok(())
}

/// The cached file of a download, as it came or as older releases unpacked it, marked as recently used
pub fn get_cached_image(filename: &str) -> Option<PathBuf> {
    let _lock = match CACHE_LOCK.lock() {
        Ok(guard) => guard,
        Err(e) => {
            log_error!(MODULE, "Failed to acquire cache lock: {}", e);
            return None;
        }
    };

    get_cached_image_internal(&get_images_cache_dir(), filename)
}

/// Name of a file still being downloaded: two open copies of the app never write the same one.
pub fn partial_name(filename: &str) -> String {
    format!("{filename}.{}{DOWNLOAD_SUFFIX}", std::process::id())
}

/// The file a partial name stands for and the process that writes it; releases up to 2.6.0 named no process.
pub fn split_partial(name: &str) -> Option<(&str, Option<u32>)> {
    let download = name.strip_suffix(DOWNLOAD_SUFFIX)?;
    let owned = download
        .rsplit_once('.')
        .and_then(|(file, pid)| Some((file, Some(pid.parse().ok()?))));
    Some(owned.unwrap_or((download, None)))
}

/// Another open copy of the app is still downloading this file.
fn is_download_of_another_copy(name: &str) -> bool {
    matches!(split_partial(name), Some((_, Some(pid))) if pid != std::process::id() && !owner_is_gone(pid))
}

/// The same image as releases up to 2.6.0 kept it, unpacked.
fn unpacked_name(filename: &str) -> Option<&str> {
    let name = filename.strip_suffix(CACHED_ARCHIVE_EXT)?;
    // Checked again once stripped: "...xz" is a valid name and ".." is not.
    validate_file_name(name).ok()
}

/// Up to 2.5.1 images were unpacked under their final name: one still beside its own archive was cut short.
fn is_cut(images: &Path, filename: &str) -> bool {
    images
        .join(format!("{filename}.xz{DOWNLOAD_SUFFIX}"))
        .exists()
}

fn get_cached_image_internal(cache_dir: &Path, filename: &str) -> Option<PathBuf> {
    if let Err(e) = validate_file_name(filename) {
        log_warn!(MODULE, "{}", e);
        return None;
    }

    let found = [Some(filename), unpacked_name(filename)]
        .into_iter()
        .flatten()
        .filter(|name| !is_cut(cache_dir, name))
        .find_map(|name| usable_file(cache_dir.join(name)));
    let Some(cached_path) = found else {
        log_debug!(MODULE, "Image not in cache: {}", filename);
        return None;
    };
    log_info!(MODULE, "Found cached image: {}", cached_path.display());

    // Bump mtime so LRU treats this as recently used.
    if let Err(e) = update_file_mtime(&cached_path) {
        log_warn!(MODULE, "Failed to update mtime for cached file: {}", e);
    }
    Some(cached_path)
}

/// An empty entry can never be flashed, so it goes and the image is fetched again.
fn usable_file(path: PathBuf) -> Option<PathBuf> {
    (path.is_file() && discard_if_empty(&path).is_ok()).then_some(path)
}

/// Remove the cut image an older release left for this download: only its own archive tells it is not whole.
pub fn remove_cut_image(images: &Path, filename: &str) -> Result<(), AppError> {
    let Some(name) = unpacked_name(filename).filter(|name| is_cut(images, name)) else {
        return Ok(());
    };
    match fs::remove_file(images.join(name)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(not_saved("Failed to remove unusable cached image", &e))
        }
        _ => Ok(()),
    }
}

/// Delete an archive found damaged, only when it is one of the cache. A file of the user stays where it is.
pub fn remove_damaged_archive(path: &Path) {
    match CACHE_LOCK.lock() {
        Ok(_lock) => remove_damaged_archive_internal(&images_dir(), path),
        Err(e) => log_error!(MODULE, "Failed to acquire cache lock: {}", e),
    }
}

fn remove_damaged_archive_internal(images: &Path, path: &Path) {
    let (Ok(images), Ok(file)) = (images.canonicalize(), path.canonicalize()) else {
        return;
    };
    let is_archive = file.to_string_lossy().ends_with(CACHED_ARCHIVE_EXT) && file.is_file();
    if !is_archive || file.parent() != Some(images.as_path()) {
        return;
    }
    match fs::remove_file(&file) {
        Ok(()) => log_warn!(MODULE, "Removed damaged archive: {}", file.display()),
        Err(e) => log_error!(MODULE, "Failed to remove {}: {}", file.display(), e),
    }
}

/// Bump a file's mtime to now for LRU tracking. Windows needs the file open for writing.
fn update_file_mtime(path: &PathBuf) -> std::io::Result<()> {
    fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()))?;

    log_debug!(MODULE, "Updated mtime for: {}", path.display());
    Ok(())
}

/// Cached image metadata for frontend display, with board parsed from the filename
#[derive(Debug, Clone, serde::Serialize)]
pub struct CachedImageInfo {
    pub filename: String,
    pub path: String,
    pub size: u64,
    /// Unix timestamp (seconds) of last use/modification
    pub last_used: u64,
    /// Board slug extracted from filename (e.g., "orangepi-5")
    pub board_slug: Option<String>,
    /// Human-readable board name derived from slug
    pub board_name: Option<String>,
}

/// Convert a board slug to a display name, e.g. "nanopi-m5" -> "Nanopi M5"
fn slug_to_display_name(slug: &str) -> String {
    slug.split('-')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// List cached images with metadata, including the board parsed from each filename
pub fn list_cached_images() -> Result<Vec<CachedImageInfo>, AppError> {
    let _lock = lock_cache()?;

    list_cached_images_internal(&get_images_cache_dir())
}

fn list_cached_images_internal(cache_dir: &Path) -> Result<Vec<CachedImageInfo>, AppError> {
    if !cache_dir.exists() {
        log_debug!(
            MODULE,
            "Cache directory doesn't exist, returning empty list"
        );
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(cache_dir).map_err(|e| {
        log_error!(MODULE, "Failed to read cache directory: {}", e);
        unreadable("Failed to read cache directory", e)
    })?;

    let mut images: Vec<CachedImageInfo> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let filename = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };

        if filename.ends_with(DOWNLOAD_SUFFIX) || is_cut(cache_dir, &filename) {
            continue;
        }

        let metadata = match fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };

        if metadata.len() == 0 {
            log_warn!(MODULE, "Not listing empty cache entry: {}", filename);
            continue;
        }

        let last_used = metadata
            .modified()
            .unwrap_or(SystemTime::UNIX_EPOCH)
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let parsed = parse_armbian_filename(&filename);
        let board_slug = parsed.map(|info| info.board_slug);
        let board_name = board_slug.as_deref().map(slug_to_display_name);

        images.push(CachedImageInfo {
            filename,
            path: path.to_string_lossy().to_string(),
            size: metadata.len(),
            last_used,
            board_slug,
            board_name,
        });
    }

    // Sort by board_slug (None last), then by filename
    images.sort_by(|a, b| match (&a.board_slug, &b.board_slug) {
        (None, None) => a.filename.cmp(&b.filename),
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(a_slug), Some(b_slug)) => {
            let slug_cmp = a_slug.cmp(b_slug);
            if slug_cmp == std::cmp::Ordering::Equal {
                a.filename.cmp(&b.filename)
            } else {
                slug_cmp
            }
        }
    });

    log_info!(MODULE, "Listed {} cached images", images.len());
    Ok(images)
}

/// Delete one cached image by filename (rejects path traversal), returning the
/// new total cache size
pub fn delete_cached_image(filename: &str) -> Result<u64, AppError> {
    let _lock = lock_cache()?;

    let cache_dir = get_images_cache_dir();
    remove_cached_file(&cache_dir, filename)?;
    calculate_cache_size_internal(&cache_dir, &assets_dir())
}

fn not_deleted(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Unknown, why)
}

fn remove_cached_file(cache_dir: &Path, filename: &str) -> Result<(), AppError> {
    if let Err(e) = validate_file_name(filename) {
        log_error!(MODULE, "Invalid filename (path traversal attempt): {}", e);
        return Err(not_deleted("Invalid filename"));
    }

    let file_path = cache_dir.join(filename);

    if !file_path.exists() {
        return Err(not_deleted(filename).context("File not found in cache"));
    }

    if !file_path.is_file() {
        return Err(not_deleted(filename).context("Not a file"));
    }

    // Confirm the canonical path is still inside the cache directory.
    if let Err(e) = validate_path_in_cache(&file_path, cache_dir) {
        log_error!(
            MODULE,
            "Attempted to delete file outside cache: {}: {}",
            filename,
            e
        );
        return Err(e);
    }

    fs::remove_file(&file_path).map_err(|e| {
        log_error!(MODULE, "Failed to delete cached image {}: {}", filename, e);
        not_deleted(e).context("Failed to delete image")
    })?;

    log_info!(MODULE, "Deleted cached image: {}", filename);
    Ok(())
}

/// Remove what a download leaves when the app is killed. Runs before anything reads the cache.
pub fn sweep_cut_downloads() {
    match CACHE_LOCK.lock() {
        Ok(_lock) => sweep_cut_downloads_internal(&images_dir()),
        Err(e) => log_error!(MODULE, "Failed to acquire cache lock: {}", e),
    }
}

fn sweep_cut_downloads_internal(images: &Path) {
    sweep_dir(MODULE, images, |name, _| is_cut(images, name));
    sweep_dir(MODULE, images, |name, meta| {
        is_leftover(images, name, meta.modified().ok())
    });
}

fn is_leftover(images: &Path, name: &str, modified: Option<SystemTime>) -> bool {
    match split_partial(name) {
        None => false,
        Some((_, Some(pid))) => owner_is_gone(pid),
        Some((download, None)) => {
            // An image that could not be removed is known as cut only by its archive.
            let marks_a_cut_image =
                unpacked_name(download).is_some_and(|image| images.join(image).exists());
            !marks_a_cut_image && older_than_stale_limit(modified)
        }
    }
}

/// Drop cached UFS builds once per install: v2.0.2 to v2.0.4 injected the autoconfig preset into them in place (#196).
pub fn purge_tainted_ufs_images() {
    let _lock = match CACHE_LOCK.lock() {
        Ok(guard) => guard,
        Err(e) => {
            log_error!(MODULE, "Failed to acquire cache lock: {}", e);
            return;
        }
    };

    let marker = app_cache_dir().join(UFS_PRESET_PURGE_MARKER);
    purge_tainted_ufs_images_internal(&get_images_cache_dir(), &marker);
}

/// Returns the number of images removed; writes `marker` only when every removal succeeded.
fn purge_tainted_ufs_images_internal(images: &Path, marker: &Path) -> usize {
    if marker.exists() {
        return 0;
    }

    let entries = match fs::read_dir(images) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            log_warn!(MODULE, "Failed to read cache for the UFS purge: {}", e);
            return 0;
        }
    };

    let mut removed = 0;
    let mut failed = 0;
    for entry in entries.into_iter().flatten() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                log_warn!(
                    MODULE,
                    "Failed to read a cache entry for the UFS purge: {}",
                    e
                );
                failed += 1;
                continue;
            }
        };
        let Some(filename) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !filename.ends_with(CACHED_IMAGE_EXT) || !is_ufs_build_filename(&filename) {
            continue;
        }
        log_info!(
            MODULE,
            "Purging UFS image cached before the #196 fix: {}",
            filename
        );
        match remove_cached_file(images, &filename) {
            Ok(()) => removed += 1,
            Err(e) => {
                log_warn!(MODULE, "Failed to purge {}: {}", filename, e);
                failed += 1;
            }
        }
    }

    if failed > 0 {
        log_warn!(
            MODULE,
            "{} cached UFS images could not be purged, retrying next start",
            failed
        );
        return removed;
    }

    if let Some(parent) = marker.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::write(marker, b"") {
        Ok(()) => log_info!(MODULE, "UFS cache purge done, {} images removed", removed),
        Err(e) => log_warn!(MODULE, "Failed to write UFS purge marker: {}", e),
    }
    removed
}

#[cfg(test)]
#[path = "../../tests/backend/cache.rs"]
mod tests;
