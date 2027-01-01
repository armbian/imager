// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Log upload to paste.armbian.com, a Hastebin instance accepting raw text via POST.

use std::fs;
use std::path::{Path, PathBuf};

use crate::config;
use crate::errors::{AppError, ErrorCode};
use crate::logging::{get_current_log_path, get_log_dir};
use crate::utils::{local_now, stamp};
use crate::{log_error, log_info};

/// Paste service configuration
const PASTE_URL: &str = "https://paste.armbian.com";
const PASTE_ENDPOINT: &str = "/log";

/// Result of uploading logs
#[derive(serde::Serialize)]
pub struct UploadResult {
    /// URL to view the paste
    pub url: String,
    /// Short key for the paste
    pub key: String,
}

fn upload_failed(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::LogsUploadFailed, why)
}

/// Collect all relevant log content for upload
fn collect_logs() -> Result<String, AppError> {
    collect_logs_from(&get_log_dir(), get_current_log_path())
}

fn collect_logs_from(log_dir: &Path, current_log: Option<PathBuf>) -> Result<String, AppError> {
    let mut content = String::new();

    content.push_str("=== Armbian Imager Log Upload ===\n");
    content.push_str(&format!(
        "Timestamp: {}\n",
        stamp(local_now(), config::log_files::FULL_TIME)
    ));
    content.push_str(&format!("App Version: {}\n", env!("CARGO_PKG_VERSION")));
    content.push_str(&format!(
        "OS: {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    content.push('\n');

    if let Some(log_path) = &current_log {
        content.push_str("=== Current Session Log ===\n");
        match fs::read_to_string(log_path) {
            Ok(log_content) => {
                content.push_str(&log_content);
            }
            Err(e) => {
                content.push_str(&format!("Error reading log file: {}\n", e));
            }
        }
    } else {
        content.push_str("No current log file available.\n");
    }

    // Also attach recent prior-session logs, useful after a crash.
    if log_dir.exists() {
        let mut log_files: Vec<_> = fs::read_dir(log_dir)
            .map_err(|e| upload_failed(e).context("Failed to read log directory"))?
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "log"))
            .collect();

        // Newest first, so we attach the most recent prior sessions.
        log_files.sort_by(|a, b| {
            let a_time = a.metadata().and_then(|m| m.modified()).ok();
            let b_time = b.metadata().and_then(|m| m.modified()).ok();
            b_time.cmp(&a_time)
        });

        // Include at most 2 previous logs.
        let mut included = 0;
        for entry in log_files.iter() {
            let path = entry.path();

            // Current session log is already included above.
            if let Some(ref current) = current_log {
                if &path == current {
                    continue;
                }
            }

            if included >= 2 {
                break;
            }

            content.push_str(&format!(
                "\n=== Previous Log: {} ===\n",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));

            match fs::read_to_string(&path) {
                Ok(log_content) => {
                    // Cap each previous log at its last 500 lines.
                    let lines: Vec<&str> = log_content.lines().collect();
                    if lines.len() > 500 {
                        content.push_str(&format!(
                            "... (truncated, showing last 500 of {} lines)\n",
                            lines.len()
                        ));
                        for line in lines.iter().skip(lines.len() - 500) {
                            content.push_str(line);
                            content.push('\n');
                        }
                    } else {
                        content.push_str(&log_content);
                    }
                }
                Err(e) => {
                    content.push_str(&format!("Error reading log file: {}\n", e));
                }
            }

            included += 1;
        }
    }

    Ok(content)
}

/// Upload logs to paste.armbian.com, returning the paste URL and key.
#[tauri::command]
pub async fn upload_logs() -> Result<UploadResult, AppError> {
    log_info!("paste", "Starting log upload to paste.armbian.com");

    let content = collect_logs()?;

    if content.trim().is_empty() {
        return Err(upload_failed("No log content available to upload"));
    }

    log_info!("paste", "Collected {} bytes of log data", content.len());

    let timeout = std::time::Duration::from_secs(config::paste::UPLOAD_TIMEOUT_SECS);
    let client = crate::utils::build_client(timeout).map_err(upload_failed)?;

    let url = format!("{}{}", PASTE_URL, PASTE_ENDPOINT);
    let response = client
        .post(&url)
        .header("Content-Type", "text/plain")
        .body(content)
        .send()
        .await
        .map_err(|e| {
            log_error!("paste", "Failed to upload: {}", e);
            upload_failed(e).context("Failed to upload logs")
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        log_error!("paste", "Upload failed: HTTP {} - {}", status, body);
        return Err(upload_failed(format!("Upload failed: HTTP {}", status)));
    }

    // The response body is the full paste URL as plain text.
    let paste_url = response
        .text()
        .await
        .map_err(|e| {
            log_error!("paste", "Failed to read response: {}", e);
            upload_failed(e).context("Failed to read response")
        })?
        .trim()
        .to_string();

    // The key is the last path segment of the URL.
    let key = paste_url
        .rsplit('/')
        .next()
        .unwrap_or(&paste_url)
        .to_string();

    log_info!("paste", "Successfully uploaded logs: {}", paste_url);

    Ok(UploadResult {
        url: paste_url,
        key,
    })
}

#[cfg(test)]
#[path = "../../../tests/backend/paste/upload.rs"]
mod tests;
