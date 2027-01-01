// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Downloading Armbian images from the web.

use futures_util::StreamExt;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

use crate::cache;
use crate::config;
use crate::config::download::{FILE_BUSY_ERRORS, RENAME_ATTEMPTS, RENAME_RETRY_MS};
use crate::errors::{AppError, ErrorCode};
use crate::utils::{
    bytes_to_mb, discard_if_empty, not_saved, validate_cache_path, validate_file_name,
    ProgressTracker,
};
use crate::{log_debug, log_error, log_info, log_warn};

const MODULE: &str = "download";

const SHA_CANCELLED: &str = "SHA256 verification cancelled";
const DOWNLOAD_CANCELLED: &str = "Download cancelled";

pub(crate) fn sha_mismatch_err(expected: &str, actual: impl std::fmt::Display) -> AppError {
    AppError::new(
        ErrorCode::ShaMismatch,
        format!("SHA256 mismatch: expected {}, got {}", expected, actual),
    )
}

fn sha_unavailable(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::ShaUnavailable, why)
}

pub(crate) fn download_failed(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::DownloadFailed, why)
}

fn cancelled(what: &str) -> AppError {
    AppError::new(ErrorCode::Cancelled, what)
}

/// Download progress state
pub struct DownloadState {
    pub total_bytes: AtomicU64,
    pub downloaded_bytes: AtomicU64,
    pub is_verifying_sha: AtomicBool,
    pub is_cancelled: AtomicBool,
    pub output_path: Mutex<Option<PathBuf>>,
    /// Temp file kept when SHA is unavailable, so the user can decide to proceed.
    pub temp_path: Mutex<Option<PathBuf>>,
}

impl DownloadState {
    pub fn new() -> Self {
        Self {
            total_bytes: AtomicU64::new(0),
            downloaded_bytes: AtomicU64::new(0),
            is_verifying_sha: AtomicBool::new(false),
            is_cancelled: AtomicBool::new(false),
            output_path: Mutex::new(None),
            temp_path: Mutex::new(None),
        }
    }

    pub fn reset(&self) {
        self.total_bytes.store(0, Ordering::SeqCst);
        self.downloaded_bytes.store(0, Ordering::SeqCst);
        self.is_verifying_sha.store(false, Ordering::SeqCst);
        self.is_cancelled.store(false, Ordering::SeqCst);
    }
}

impl Default for DownloadState {
    fn default() -> Self {
        Self::new()
    }
}

fn cache_file_name(name: &str) -> Result<&str, AppError> {
    validate_file_name(name).inspect_err(|e| log_warn!(MODULE, "{}", e))
}

/// Extract filename from URL
fn extract_filename(url: &str) -> Result<&str, AppError> {
    log_debug!(MODULE, "Extracting filename from URL: {}", url);
    let url_path = url.split(['?', '#']).next().unwrap_or(url);
    let filename = url_path
        .split('/')
        .next_back()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::new(ErrorCode::Unknown, "Invalid URL: no filename"))?;
    log_debug!(MODULE, "Extracted filename: {}", filename);
    cache_file_name(filename)
}

/// Fetch the expected SHA256. Every failure is `ShaUnavailable`, which keeps the downloaded file.
async fn fetch_expected_sha(client: &Client, sha_url: &str) -> Result<String, AppError> {
    log_debug!(MODULE, "Fetching SHA256 from: {}", sha_url);

    let response = client
        .get(sha_url)
        .send()
        .await
        .map_err(|e| sha_unavailable(e).context("Failed to fetch SHA"))?;

    // Post-redirect URL reveals which mirror served the SHA.
    let final_sha_url = response.url().to_string();
    if final_sha_url != sha_url {
        log_debug!(MODULE, "SHA redirected to mirror: {}", final_sha_url);
    }

    if !response.status().is_success() {
        return Err(sha_unavailable(response.status()).context("SHA fetch failed with status"));
    }

    let content = response
        .text()
        .await
        .map_err(|e| sha_unavailable(e).context("Failed to read SHA response"))?;

    // SHA file format is "hash *filename" or "hash  filename".
    let hash = content
        .split_whitespace()
        .next()
        .ok_or_else(|| sha_unavailable("Invalid SHA file format"))?
        .to_lowercase();

    if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(sha_unavailable(hash).context("Invalid SHA256 hash format"));
    }

    log_debug!(MODULE, "Expected SHA256: {}", hash);
    Ok(hash)
}

/// Calculate SHA256 of a file
fn calculate_file_sha256(path: &Path, state: &Arc<DownloadState>) -> Result<String, AppError> {
    log_debug!(MODULE, "Calculating SHA256 of: {}", path.display());
    log_debug!(
        MODULE,
        "File size: {:?} bytes",
        path.metadata().ok().map(|m| m.len())
    );

    let mut file = File::open(path).map_err(|e| not_saved("Failed to open file for SHA", &e))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; config::logging::SHA_BUFFER_SIZE];
    let mut bytes_processed = 0u64;

    loop {
        if state.is_cancelled.load(Ordering::SeqCst) {
            log_info!(MODULE, "SHA256 calculation cancelled by user");
            return Err(cancelled(SHA_CANCELLED));
        }

        let bytes_read = file
            .read(&mut buffer)
            .map_err(|e| not_saved("Failed to read file for SHA", &e))?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
        bytes_processed += bytes_read as u64;

        if bytes_processed.is_multiple_of(10 * 1024 * 1024) {
            log_debug!(
                MODULE,
                "SHA256 calculation progress: {} MB",
                bytes_processed / (1024 * 1024)
            );
        }
    }

    let result = hasher.finalize();
    let hash = format!("{:x}", result);
    log_debug!(MODULE, "Calculated SHA256: {}", hash);
    Ok(hash)
}

/// Verify file SHA256 against expected value
async fn verify_sha256(
    client: &Client,
    file_path: &Path,
    sha_url: &str,
    state: &Arc<DownloadState>,
) -> Result<(), AppError> {
    if state.is_cancelled.load(Ordering::SeqCst) {
        return Err(cancelled(SHA_CANCELLED));
    }

    let expected = fetch_expected_sha(client, sha_url).await?;

    if state.is_cancelled.load(Ordering::SeqCst) {
        return Err(cancelled(SHA_CANCELLED));
    }

    let actual = calculate_file_sha256(file_path, state)?;

    if expected == actual {
        log_info!(MODULE, "SHA256 verification PASSED");
        Ok(())
    } else {
        log_error!(
            MODULE,
            "SHA256 verification FAILED! Expected: {}, Got: {}",
            expected,
            actual
        );
        Err(sha_mismatch_err(&expected, actual))
    }
}

/// Download an Armbian image and keep it as it comes; when sha_url is given, only once verified.
pub async fn download_image(
    url: &str,
    sha_url: Option<&str>,
    output_dir: &PathBuf,
    state: Arc<DownloadState>,
) -> Result<PathBuf, AppError> {
    state.reset();
    // Clear any stale temp_path left by a previous failed download.
    *state.temp_path.lock().await = None;

    let filename = extract_filename(url)?;

    let output_path = output_dir.join(filename);

    log_info!(MODULE, "Download requested: {}", url);
    log_debug!(MODULE, "Output path: {}", output_path.display());

    if let Some(cached_path) = cache::get_cached_image(filename) {
        log_info!(MODULE, "Using cached image: {}", cached_path.display());
        *state.output_path.lock().await = Some(cached_path.clone());
        return Ok(cached_path);
    }

    #[cfg(debug_assertions)]
    crate::dev_scenarios::network::check_download_start()?;

    std::fs::create_dir_all(output_dir)
        .map_err(|e| not_saved("Failed to create output directory", &e))?;

    let client = Client::builder()
        .user_agent(config::app::USER_AGENT)
        .build()
        .map_err(|e| download_failed(e).context("Failed to create HTTP client"))?;

    log_info!(MODULE, "Starting download...");
    let response = client.get(url).send().await.map_err(|e| {
        log_error!(MODULE, "Failed to start download: {}", e);
        download_failed(e).context("Failed to start download")
    })?;

    // Post-redirect URL reveals which mirror is being used.
    let final_url = response.url().to_string();
    if final_url != url {
        log_debug!(MODULE, "Redirected to mirror: {}", final_url);
    }

    if !response.status().is_success() {
        log_error!(MODULE, "Download failed with status: {}", response.status());
        return Err(download_failed(response.status()).context("Download failed with status"));
    }

    let total_size = response.content_length().unwrap_or(0);
    state.total_bytes.store(total_size, Ordering::SeqCst);

    log_info!(
        MODULE,
        "Download size: {} bytes ({:.2} MB)",
        total_size,
        bytes_to_mb(total_size)
    );

    cache::remove_cut_image(output_dir, filename)?;
    let temp_path = output_dir.join(cache::partial_name(filename));
    let mut temp_file =
        File::create(&temp_path).map_err(|e| not_saved("Failed to create temp file", &e))?;

    let mut stream = response.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut tracker = ProgressTracker::new(
        "Download",
        MODULE,
        total_size,
        config::logging::DOWNLOAD_LOG_INTERVAL_MB,
    );

    #[cfg(debug_assertions)]
    let throttle = crate::dev_scenarios::network::download_throttle();

    while let Some(chunk) = stream.next().await {
        if state.is_cancelled.load(Ordering::SeqCst) {
            log_info!(MODULE, "Download cancelled by user");
            drop(temp_file);
            let _ = std::fs::remove_file(&temp_path);
            return Err(cancelled(DOWNLOAD_CANCELLED));
        }

        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                drop(temp_file);
                let _ = std::fs::remove_file(&temp_path);
                return Err(download_failed(e).context("Download error"));
            }
        };
        if let Err(e) = temp_file.write_all(&chunk) {
            drop(temp_file);
            let _ = std::fs::remove_file(&temp_path);
            return Err(not_saved("Failed to write chunk", &e));
        }

        downloaded += chunk.len() as u64;
        state.downloaded_bytes.store(downloaded, Ordering::SeqCst);
        tracker.update(chunk.len() as u64);

        #[cfg(debug_assertions)]
        throttle.pace(chunk.len()).await;
    }

    drop(temp_file);
    tracker.finish();

    if let Some(sha_url) = sha_url {
        state.is_verifying_sha.store(true, Ordering::SeqCst);
        log_info!(MODULE, "Verifying SHA256...");
        let verified = verify_sha256(&client, &temp_path, sha_url, &state).await;
        #[cfg(debug_assertions)]
        let verified = crate::dev_scenarios::network::sha_result(verified);
        match verified {
            Ok(()) => {
                log_info!(MODULE, "SHA256 verification successful");
            }
            Err(e) => {
                log_error!(MODULE, "SHA256 verification failed: {}", e);
                state.is_verifying_sha.store(false, Ordering::SeqCst);
                return Err(refuse_unverified(&state, &temp_path, e).await);
            }
        }
        state.is_verifying_sha.store(false, Ordering::SeqCst);
    } else {
        log_warn!(MODULE, "No SHA URL provided, skipping verification");
    }

    finish_image(&temp_path, &output_path)?;
    log_info!(MODULE, "Image ready: {}", output_path.display());
    *state.output_path.lock().await = Some(output_path.clone());
    Ok(output_path)
}

/// Deletes a file that did not pass the check, unless its SHA is only missing: then the person decides.
async fn refuse_unverified(state: &DownloadState, temp_path: &Path, error: AppError) -> AppError {
    const FAILED: &str = "SHA256 verification failed";

    let is_cancelled = state.is_cancelled.load(Ordering::SeqCst);
    if error.code() == ErrorCode::ShaUnavailable && !is_cancelled {
        log_info!(
            MODULE,
            "SHA unavailable, keeping temp file for user decision: {}",
            temp_path.display()
        );
        *state.temp_path.lock().await = Some(temp_path.to_path_buf());
        return error.context(FAILED);
    }

    let _ = std::fs::remove_file(temp_path);
    if is_cancelled {
        return cancelled(DOWNLOAD_CANCELLED);
    }
    match error.code() {
        ErrorCode::ShaMismatch => error,
        _ => error.context(FAILED),
    }
}

/// The final name appears only on a whole file, because the cache trusts it.
fn finish_image(temp_path: &Path, output_path: &Path) -> Result<(), AppError> {
    if let Err(e) = flush_and_rename(temp_path, output_path) {
        let _ = std::fs::remove_file(temp_path);
        return Err(not_saved("Failed to move file", &e));
    }
    discard_if_empty(output_path).map(|_| ())
}

fn flush_and_rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut attempt = 1;
    loop {
        // Without the flush, a power cut can keep the new name and lose the data. Windows needs a writable handle for it.
        let moved = File::options()
            .write(true)
            .open(from)
            .and_then(|file| file.sync_all())
            .and_then(|()| std::fs::rename(from, to));
        match moved {
            Err(e) if attempt < RENAME_ATTEMPTS && is_file_busy(&e) => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(RENAME_RETRY_MS));
            }
            result => return result,
        }
    }
}

fn is_file_busy(e: &std::io::Error) -> bool {
    cfg!(windows)
        && e.raw_os_error()
            .is_some_and(|code| FILE_BUSY_ERRORS.contains(&code))
}

/// Finish a download without SHA verification, reusing the already-downloaded
/// temp file. Called when the user proceeds after a SHA-unavailable error.
pub async fn continue_without_sha(
    state: Arc<DownloadState>,
    output_dir: &Path,
) -> Result<PathBuf, AppError> {
    let temp_path = state
        .temp_path
        .lock()
        .await
        .take()
        .ok_or_else(|| AppError::new(ErrorCode::Unknown, "No pending download to continue"))?;

    // Defense in depth: ensure temp_path is still inside the cache directory.
    if let Err(e) = validate_cache_path(&temp_path) {
        log_error!(
            MODULE,
            "Security: temp_path {} is outside cache directory: {}",
            temp_path.display(),
            e
        );
        return Err(AppError::new(
            ErrorCode::Unknown,
            "Invalid temp file location",
        ));
    }

    log_info!(
        MODULE,
        "Continuing without SHA verification: {}",
        temp_path.display()
    );

    let (original_filename, _) = temp_path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(cache::split_partial)
        .ok_or_else(|| AppError::new(ErrorCode::Unknown, "Invalid temp path"))?;
    let output_path = output_dir.join(cache_file_name(original_filename)?);

    log_info!(MODULE, "Output path: {}", output_path.display());

    finish_image(&temp_path, &output_path)?;
    log_info!(MODULE, "Image ready: {}", output_path.display());
    *state.output_path.lock().await = Some(output_path.clone());
    Ok(output_path)
}

/// Remove the temp file left by a failed download (user cancelled after SHA-unavailable).
pub async fn cleanup_pending_download(state: Arc<DownloadState>) {
    if let Some(temp_path) = state.temp_path.lock().await.take() {
        log_info!(
            MODULE,
            "Cleaning up pending download: {}",
            temp_path.display()
        );
        let _ = std::fs::remove_file(&temp_path);
    }
}

#[cfg(test)]
#[path = "../../tests/backend/download.rs"]
mod tests;
