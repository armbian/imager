// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Progress tracking: download and flash progress reporting.

use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::State;

use super::state::AppState;

/// Download progress information
#[derive(Debug, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub is_verifying_sha: bool,
    pub is_decompressing: bool,
    pub progress_percent: f64,
    pub error: Option<String>,
}

/// Flash progress information
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FlashProgress {
    pub total_bytes: u64,
    pub written_bytes: u64,
    pub verified_bytes: u64,
    pub is_verifying: bool,
    pub progress_percent: f64,
    pub error: Option<String>,
    /// Whether the current operation is a QDL (Qualcomm EDL) flash
    pub is_qdl_mode: bool,
    /// Current QDL stage (e.g., "sahara", "firehose", "partition:boot.img")
    pub qdl_stage: Option<String>,
    /// Total number of partitions to program in QDL mode
    pub partitions_total: u64,
    /// Number of partitions programmed so far in QDL mode
    pub partitions_written: u64,
    /// Autoconfig work before the write: "copying", then "applying_profile"
    pub prep_stage: Option<&'static str>,
    pub is_waiting: bool,
    /// The write is done and the backup GPT is being moved to the device end; cancel has no effect
    pub is_finalizing: bool,
    pub finalizing_bytes: u64,
    pub finalizing_total_bytes: u64,
}

/// Get current download progress
#[tauri::command]
pub async fn get_download_progress(state: State<'_, AppState>) -> Result<DownloadProgress, String> {
    let ds = &state.download_state;

    let total = ds.total_bytes.load(Ordering::SeqCst);
    let downloaded = ds.downloaded_bytes.load(Ordering::SeqCst);
    let is_verifying_sha = ds.is_verifying_sha.load(Ordering::SeqCst);
    let is_decompressing = ds.is_decompressing.load(Ordering::SeqCst);

    let progress = if total > 0 {
        (downloaded as f64 / total as f64) * 100.0
    } else {
        0.0
    };

    let error = ds.error.lock().await.clone();

    Ok(DownloadProgress {
        total_bytes: total,
        downloaded_bytes: downloaded,
        is_verifying_sha,
        is_decompressing,
        progress_percent: progress,
        error,
    })
}

/// Get current flash progress
#[tauri::command]
pub async fn get_flash_progress(
    operation_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<FlashProgress, String> {
    let Some(fs) = state.flash_sessions.progress(&operation_id) else {
        return Ok(FlashProgress::default());
    };
    let is_waiting = fs.is_waiting.load(Ordering::SeqCst);
    let total = fs.total_bytes.load(Ordering::SeqCst);
    let written = fs.written_bytes.load(Ordering::SeqCst);
    let verified = fs.verified_bytes.load(Ordering::SeqCst);
    let is_verifying = fs.is_verifying.load(Ordering::SeqCst);
    let is_finalizing = fs.is_finalizing.load(Ordering::SeqCst);
    let finalizing_bytes = fs.finalizing_bytes.load(Ordering::SeqCst);
    let finalizing_total_bytes = fs.finalizing_total_bytes.load(Ordering::SeqCst);

    let (current, denominator) = if is_finalizing {
        (finalizing_bytes, finalizing_total_bytes)
    } else if is_verifying {
        (verified, total)
    } else {
        (written, total)
    };
    let progress = if denominator > 0 {
        (current as f64 / denominator as f64) * 100.0
    } else {
        0.0
    };

    let is_qdl_mode = fs.qdl.is_active.load(Ordering::SeqCst);
    let qdl_stage = if is_qdl_mode {
        Some(
            fs.qdl
                .stage
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
        )
    } else {
        None
    };
    let partitions_total = fs.qdl.partitions_total.load(Ordering::SeqCst);
    let partitions_written = fs.qdl.partitions_written.load(Ordering::SeqCst);

    Ok(FlashProgress {
        total_bytes: total,
        written_bytes: written,
        verified_bytes: verified,
        is_verifying,
        progress_percent: progress,
        error: None,
        is_qdl_mode,
        qdl_stage,
        partitions_total,
        partitions_written,
        prep_stage: fs.prep_stage(),
        is_waiting,
        is_finalizing,
        finalizing_bytes,
        finalizing_total_bytes,
    })
}

/// Cancel current operation
#[tauri::command]
pub async fn cancel_operation(
    operation_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    crate::log_info!("operations", "Flash or download cancellation requested");
    if operation_id.is_none() {
        state
            .download_state
            .is_cancelled
            .store(true, Ordering::SeqCst);
    }
    state.flash_sessions.cancel(operation_id).map_err(|e| {
        let message = e.message();
        crate::log_error!("operations", "Cancellation request refused: {}", message);
        message
    })
}
