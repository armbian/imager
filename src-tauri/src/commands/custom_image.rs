// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Selection and processing of user-provided custom images.

use armbian_write_conf::{is_iso9660, ISO9660_HEAD_LEN};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::State;

use crate::config;
use crate::decompress::read_image_head;
use crate::errors::{AppError, ErrorCode};
use crate::images::{fetch_boards, map_board, BoardInfo};
use crate::qdl::extract::open_tar_reader;
use crate::utils::{check_image, normalize_slug, parse_armbian_filename};
use crate::{log_debug, log_error, log_info, log_warn};

use super::state::AppState;

/// Custom image info returned when user selects a local file
#[derive(Debug, Serialize, Deserialize)]
pub struct CustomImageInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
}

/// Select a custom image file using native file picker
#[tauri::command]
pub async fn select_custom_image(
    window: tauri::Window,
) -> Result<Option<CustomImageInfo>, AppError> {
    use tauri_plugin_dialog::DialogExt;

    log_info!("custom_image", "Opening file picker dialog");

    let file_path = window
        .dialog()
        .file()
        .add_filter(
            "Disk Images",
            &[
                &["img", "iso", "raw", "tar"],
                config::images::COMPRESSED_EXTENSIONS,
            ]
            .concat(),
        )
        .add_filter("All Files", &["*"])
        .set_title("Select Disk Image")
        .blocking_pick_file();

    match file_path {
        Some(file_path) => {
            let path_buf = file_path.as_path().ok_or_else(|| {
                log_error!("custom_image", "Invalid path: not a valid file path");
                AppError::new(ErrorCode::Unknown, "Invalid path: not a valid file path")
            })?;
            let size = check_image(path_buf)?;

            let name = path_buf
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_string();

            log_info!(
                "custom_image",
                "Selected custom image: {} ({} bytes)",
                name,
                size
            );

            Ok(Some(CustomImageInfo {
                path: path_buf.to_string_lossy().to_string(),
                name,
                size,
            }))
        }
        None => {
            log_info!("custom_image", "File picker cancelled by user");
            Ok(None)
        }
    }
}

/// Whether a file is a QDL TAR archive (needs both rawprogram0.xml and prog_firehose_ddr.elf,
/// so a plain .tar.gz rootfs doesn't count). Non-TAR files return false.
fn is_qdl_image_path(image_path: &str) -> bool {
    let path = PathBuf::from(image_path);
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();

    if filename.ends_with(".tar") || filename.contains(".tar.") {
        return match open_tar_reader(&path) {
            Ok(reader) => check_tar_for_qdl(reader),
            Err(_) => false,
        };
    }

    false
}

/// Everything the frontend needs about a picked image, from a single read of the file.
#[derive(Debug, Serialize)]
pub struct CustomImageClassification {
    pub board: Option<BoardInfo>,
    pub is_qdl: bool,
    pub ufs_board_slug: Option<String>,
    pub supports_autoconfig: bool,
    /// A live image reads the profile at every start, so the profile never leaves the drive.
    pub keeps_profile: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum AutoconfigRule {
    Allowed,
    Refused,
    ProbeMarker,
}

// Without a board match, only a named Armbian build in an injectable format or a raw `.img` (probed) qualifies.
fn autoconfig_rule(filename: &str, is_qdl: bool, board_matched: bool) -> AutoconfigRule {
    if board_matched {
        return AutoconfigRule::Allowed;
    }
    let lower = filename.to_lowercase();
    let injectable = config::images::AUTOCONFIG_CUSTOM_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext));
    if is_qdl || !injectable {
        AutoconfigRule::Refused
    } else if parse_armbian_filename(filename).is_some() {
        AutoconfigRule::Allowed
    } else if lower.ends_with(config::images::RAW_IMAGE_EXTENSION) {
        AutoconfigRule::ProbeMarker
    } else {
        AutoconfigRule::Refused
    }
}

#[tauri::command]
pub async fn classify_custom_image(
    path: String,
    state: State<'_, AppState>,
) -> Result<CustomImageClassification, AppError> {
    let filename = std::path::Path::new(&path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&path);

    // Board detection is best-effort (may hit the API); a failure must not sink the rest.
    let board = match_board_from_filename(filename, &state)
        .await
        .unwrap_or(None);

    let archive = path.clone();
    // The loader can be the last file of a large archive.
    let is_qdl = tokio::task::spawn_blocking(move || is_qdl_image_path(&archive))
        .await
        .unwrap_or(false);
    let supports_autoconfig = match autoconfig_rule(filename, is_qdl, board.is_some()) {
        AutoconfigRule::Allowed => true,
        AutoconfigRule::Refused => false,
        AutoconfigRule::ProbeMarker => {
            let probe_path = PathBuf::from(&path);
            // A failed probe hides the picker; it never fails the classification.
            tokio::task::spawn_blocking(move || {
                crate::autoconfig::find_destination(&probe_path).is_ok()
            })
            .await
            .unwrap_or(false)
        }
    };
    let keeps_profile = supports_autoconfig && !is_qdl && {
        let image = PathBuf::from(&path);
        tokio::task::spawn_blocking(move || is_live_image(&image))
            .await
            .unwrap_or(false)
    };
    log_info!(
        "custom_image",
        "Autoconfig profiles for {}: {}, kept on the drive: {}",
        filename,
        supports_autoconfig,
        keeps_profile
    );

    // Never both: a UFS slug would make the frontend write the archive itself to the module.
    let ufs_board_slug = if is_qdl {
        None
    } else {
        crate::qdl::registry::ufs_board_slug(filename).await
    };

    Ok(CustomImageClassification {
        board,
        is_qdl,
        ufs_board_slug,
        supports_autoconfig,
        keeps_profile,
    })
}

// By content: a renamed ISO keeps the profile too.
fn is_live_image(path: &Path) -> bool {
    match read_image_head(path, ISO9660_HEAD_LEN) {
        Ok(head) => is_iso9660(&head),
        Err(e) => {
            log_warn!(
                "custom_image",
                "Cannot read the start of {}: {}",
                path.display(),
                e
            );
            // It may be readable at flash time: better a warning too many.
            true
        }
    }
}

/// Scan a TAR archive reader for QDL-required files
fn check_tar_for_qdl<R: std::io::Read>(reader: R) -> bool {
    let mut archive = tar::Archive::new(reader);
    let mut has_rawprogram = false;
    let mut has_firehose = false;

    let entries = match archive.entries() {
        Ok(e) => e,
        Err(_) => return false,
    };

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let filename = entry
            .path()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));

        if let Some(name) = filename {
            if crate::qdl::extract::REQUIRED_FILES.contains(&name.as_str()) {
                has_rawprogram = true;
            }
            if name == crate::qdl::extract::FIREHOSE_ELF {
                has_firehose = true;
            }
            if has_rawprogram && has_firehose {
                return true;
            }
        }
    }

    false
}

async fn match_board_from_filename(
    filename: &str,
    state: &AppState,
) -> Result<Option<BoardInfo>, AppError> {
    log_debug!(
        "custom_image",
        "Starting board detection from filename: {}",
        filename
    );

    let path = PathBuf::from(filename);
    let filename_only = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::new(ErrorCode::Unknown, "Invalid filename"))?;

    let parsed = match parse_armbian_filename(filename_only) {
        Some(info) => info,
        None => {
            log_debug!(
                "custom_image",
                "Not an Armbian image or invalid format: {}",
                filename_only
            );
            return Ok(None);
        }
    };

    log_debug!(
        "custom_image",
        "Extracted board slug from filename: {}",
        parsed.board_slug
    );

    let normalized_slug = normalize_slug(&parsed.board_slug);
    log_debug!("custom_image", "Normalized board slug: {}", normalized_slug);

    // Auto-load board data on first use; double-checked to avoid a redundant fetch.
    {
        let needs_loading = {
            let boards_guard = state.boards.lock().await;
            boards_guard.is_none()
        };

        if needs_loading {
            log_debug!("custom_image", "Board data not cached, fetching from API");
            let api_boards = fetch_boards().await.map_err(|e| {
                log_error!("custom_image", "Failed to fetch board data: {}", e);
                e.context("Failed to fetch board data")
            })?;

            let mut boards_guard = state.boards.lock().await;
            if boards_guard.is_none() {
                *boards_guard = Some(api_boards);
            }
        }
    }

    let matching_board = {
        let boards_guard = state.boards.lock().await;
        let api_boards = boards_guard
            .as_ref()
            .ok_or_else(|| AppError::new(ErrorCode::Unknown, "Boards not loaded"))?;

        let boards: Vec<BoardInfo> = api_boards.iter().map(map_board).collect();
        log_debug!("custom_image", "Found {} boards in database", boards.len());

        boards
            .into_iter()
            .find(|board| board.slug == normalized_slug)
    };

    if let Some(ref board) = matching_board {
        log_info!(
            "custom_image",
            "Detected board: {} (slug: {})",
            board.name,
            board.slug
        );
    } else {
        log_info!(
            "custom_image",
            "Board not found in database: {}",
            normalized_slug
        );
    }

    Ok(matching_board)
}

#[cfg(test)]
#[path = "../../../tests/backend/commands/custom_image.rs"]
mod tests;
