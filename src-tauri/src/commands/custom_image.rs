// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Selection and processing of user-provided custom images.

use armbian_write_conf::{is_iso9660, ISO9660_HEAD_LEN};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use tauri::State;

use crate::config;
use crate::decompress::{decompress_local_file, needs_decompression, read_image_head};
use crate::images::{fetch_boards, map_board, BoardInfo};
use crate::qdl::extract::open_tar_reader;
use crate::utils::{
    custom_decompress_dir, ensure_regular_nonempty, normalize_slug, parse_armbian_filename,
    validate_path_in_cache,
};
use crate::{log_debug, log_error, log_info, log_warn};

use super::state::AppState;

/// Custom image info returned when user selects a local file
#[derive(Debug, Serialize, Deserialize)]
pub struct CustomImageInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
}

/// Check if a custom image needs decompression
#[tauri::command]
pub async fn check_needs_decompression(image_path: String) -> Result<bool, String> {
    let path = PathBuf::from(&image_path);
    let needs = needs_decompression(&path);
    log_debug!(
        "custom_image",
        "Check decompression for {}: {}",
        image_path,
        needs
    );
    Ok(needs)
}

/// Decompress a custom image file, returning the decompressed path.
#[tauri::command]
pub async fn decompress_custom_image(
    image_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    log_info!("custom_image", "Starting decompression: {}", image_path);
    let path = PathBuf::from(&image_path);
    let download_state = state.download_state.clone();

    download_state.reset();

    // Decompression is CPU-bound, so run it off the async runtime.
    let result = tokio::task::spawn_blocking(move || decompress_local_file(&path, &download_state))
        .await
        .map_err(|e| {
            log_error!("custom_image", "Decompression task failed: {}", e);
            format!("Task failed: {}", e)
        })?;

    match &result {
        Ok(path) => {
            log_info!(
                "custom_image",
                "Decompression completed: {}",
                path.display()
            );
        }
        Err(e) => {
            log_error!("custom_image", "Decompression failed: {}", e);
        }
    }

    result.map(|p| p.to_string_lossy().to_string())
}

/// Select a custom image file using native file picker
#[tauri::command]
pub async fn select_custom_image(window: tauri::Window) -> Result<Option<CustomImageInfo>, String> {
    use tauri_plugin_dialog::DialogExt;

    log_info!("custom_image", "Opening file picker dialog");

    let file_path = window
        .dialog()
        .file()
        .add_filter(
            "Disk Images",
            &["img", "iso", "raw", "xz", "gz", "bz2", "zst", "tar"],
        )
        .add_filter("All Files", &["*"])
        .set_title("Select Disk Image")
        .blocking_pick_file();

    match file_path {
        Some(file_path) => {
            let path_buf = file_path.as_path().ok_or_else(|| {
                log_error!("custom_image", "Invalid path: not a valid file path");
                "Invalid path: not a valid file path".to_string()
            })?;
            let size = ensure_regular_nonempty(path_buf)?;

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

const OUTSIDE_DECOMPRESS_DIR: &str = "Cannot delete files outside custom-decompress directory";

/// Delete a decompressed custom image file
#[tauri::command]
pub async fn delete_decompressed_custom_image(image_path: String) -> Result<(), String> {
    log_info!(
        "custom_image",
        "Deleting decompressed custom image: {}",
        image_path
    );
    let custom_dir = custom_decompress_dir();

    if remove_decompressed_image(Path::new(&image_path), &custom_dir)? {
        log_info!("custom_image", "Deleted decompressed image: {}", image_path);
    }

    // Best-effort removal of the now-empty directory.
    let _ = std::fs::remove_dir(&custom_dir);

    Ok(())
}

/// Remove a regular file confined to `dir`; Ok(false) when it is already gone.
fn remove_decompressed_image(path: &Path, dir: &Path) -> Result<bool, String> {
    let refuse = |why: &str| {
        log_warn!(
            "custom_image",
            "Refused to delete {} ({}): not inside {}",
            path.display(),
            why,
            dir.display()
        );
        Err(OUTSIDE_DECOMPRESS_DIR.to_string())
    };

    if path.components().any(|c| c == Component::ParentDir) {
        return refuse("parent component");
    }
    if !path.starts_with(dir) {
        return refuse("outside prefix");
    }
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("Failed to inspect decompressed image: {}", e)),
    };
    if !meta.file_type().is_file() {
        return refuse("not a regular file");
    }
    let canonical = match validate_path_in_cache(path, dir) {
        Ok(p) => p,
        Err(e) => return refuse(&e),
    };

    std::fs::remove_file(&canonical).map_err(|e| {
        log_error!(
            "custom_image",
            "Failed to delete decompressed image {}: {}",
            path.display(),
            e
        );
        format!("Failed to delete decompressed image: {}", e)
    })?;
    Ok(true)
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
) -> Result<CustomImageClassification, String> {
    let filename = std::path::Path::new(&path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&path);

    // Board detection is best-effort (may hit the API); a failure must not sink the rest.
    let board = match_board_from_filename(filename, &state)
        .await
        .unwrap_or(None);

    let is_qdl = is_qdl_image_path(&path);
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
) -> Result<Option<BoardInfo>, String> {
    log_debug!(
        "custom_image",
        "Starting board detection from filename: {}",
        filename
    );

    let path = PathBuf::from(filename);
    let filename_only = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid filename")?;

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
                format!("Failed to fetch board data: {}", e)
            })?;

            let mut boards_guard = state.boards.lock().await;
            if boards_guard.is_none() {
                *boards_guard = Some(api_boards);
            }
        }
    }

    let matching_board = {
        let boards_guard = state.boards.lock().await;
        let api_boards = boards_guard.as_ref().ok_or("Boards not loaded")?;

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
mod tests {
    use super::{
        autoconfig_rule, check_tar_for_qdl, is_live_image, remove_decompressed_image,
        AutoconfigRule, ISO9660_HEAD_LEN, OUTSIDE_DECOMPRESS_DIR,
    };
    use std::io::Write;

    #[test]
    fn a_live_image_is_known_by_its_content_not_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut iso = vec![0u8; 2 * ISO9660_HEAD_LEN];
        iso[ISO9660_HEAD_LEN - 5..ISO9660_HEAD_LEN].copy_from_slice(b"CD001");
        let disk = vec![0u8; iso.len()];
        let xz = |data: &[u8]| {
            let mut out = xz2::write::XzEncoder::new(Vec::new(), 1);
            out.write_all(data).unwrap();
            out.finish().unwrap()
        };
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&iso).unwrap();
        let mut bz2 = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
        bz2.write_all(&iso).unwrap();
        let zst = zstd::encode_all(&iso[..], 1).unwrap();
        let packed = xz(&iso);

        let warned = [
            ("live.iso", iso.clone()),
            ("renamed.img", iso.clone()),
            ("live.iso-1766840000000", iso.clone()),
            ("renamed.img.xz", packed.clone()),
            ("RENAMED.IMG.XZ", packed.clone()),
            ("renamed.img.gz", gz.finish().unwrap()),
            ("renamed.img.bz2", bz2.finish().unwrap()),
            ("renamed.img.zst", zst),
            ("cut.img.xz", packed[..packed.len() / 2].to_vec()),
        ];
        let quiet = [
            ("disk.img", disk.clone()),
            ("disk.iso", disk.clone()),
            ("disk.img.xz", xz(&disk)),
            ("short.iso", iso[..ISO9660_HEAD_LEN - 1].to_vec()),
            ("empty.img", Vec::new()),
        ];
        let path = dir.path().join("missing.img");
        assert!(is_live_image(&path));
        for (expected, cases) in [(true, &warned[..]), (false, &quiet[..])] {
            for (name, content) in cases {
                let path = dir.path().join(name);
                std::fs::write(&path, content).unwrap();
                assert_eq!(is_live_image(&path), expected, "{name}");
            }
        }
    }

    fn decompress_fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("custom-decompress");
        std::fs::create_dir_all(&dir).unwrap();
        let outside = root.path().join("victim.img");
        std::fs::write(&outside, b"keep").unwrap();
        (root, dir, outside)
    }

    #[test]
    fn decompressed_delete_refuses_a_parent_escape() {
        let (_root, dir, outside) = decompress_fixture();
        let escape = dir.join("..").join("victim.img");
        assert_eq!(
            remove_decompressed_image(&escape, &dir),
            Err(OUTSIDE_DECOMPRESS_DIR.to_string())
        );
        assert!(outside.exists());
    }

    #[test]
    fn decompressed_delete_refuses_an_absolute_path_outside() {
        let (_root, dir, outside) = decompress_fixture();
        assert_eq!(
            remove_decompressed_image(&outside, &dir),
            Err(OUTSIDE_DECOMPRESS_DIR.to_string())
        );
        assert!(outside.exists());
    }

    #[cfg(unix)]
    #[test]
    fn decompressed_delete_refuses_a_symlink_out() {
        let (_root, dir, outside) = decompress_fixture();
        let link = dir.join("link.img");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert_eq!(
            remove_decompressed_image(&link, &dir),
            Err(OUTSIDE_DECOMPRESS_DIR.to_string())
        );
        assert!(outside.exists());
        assert!(link.symlink_metadata().is_ok());
    }

    #[test]
    fn decompressed_delete_refuses_a_directory() {
        let (_root, dir, _outside) = decompress_fixture();
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(
            remove_decompressed_image(&sub, &dir),
            Err(OUTSIDE_DECOMPRESS_DIR.to_string())
        );
        assert!(sub.exists());
    }

    #[cfg(unix)]
    #[test]
    fn decompressed_delete_refuses_a_file_behind_a_linked_dir() {
        let (root, dir, _outside) = decompress_fixture();
        let outside_dir = root.path().join("outside");
        std::fs::create_dir_all(&outside_dir).unwrap();
        let victim = outside_dir.join("victim.img");
        std::fs::write(&victim, b"keep").unwrap();
        std::os::unix::fs::symlink(&outside_dir, dir.join("sub")).unwrap();
        assert_eq!(
            remove_decompressed_image(&dir.join("sub/victim.img"), &dir),
            Err(OUTSIDE_DECOMPRESS_DIR.to_string())
        );
        assert!(victim.exists());
    }

    #[test]
    fn decompressed_delete_removes_a_file_inside() {
        let (_root, dir, outside) = decompress_fixture();
        let image = dir.join("board.img");
        std::fs::write(&image, b"x").unwrap();
        assert_eq!(remove_decompressed_image(&image, &dir), Ok(true));
        assert!(!image.exists());
        assert_eq!(remove_decompressed_image(&image, &dir), Ok(false));
        assert!(outside.exists());
    }

    #[test]
    fn custom_profiles_follow_name_format_and_board() {
        use AutoconfigRule::*;
        let armbian = "Armbian-unofficial_26.05.0-trunk_Nanopi-r76s_trixie_edge_7.0.10_minimal";
        assert_eq!(
            autoconfig_rule(&format!("{armbian}.img"), false, false),
            Allowed
        );
        assert_eq!(
            autoconfig_rule(&format!("{armbian}.img.xz"), false, false),
            Allowed
        );
        assert_eq!(
            autoconfig_rule(&format!("{armbian}.img.gz"), false, false),
            Refused
        );
        assert_eq!(
            autoconfig_rule(&format!("{armbian}.img.qcow2"), false, false),
            Refused
        );
        assert_eq!(
            autoconfig_rule(&format!("{armbian}.iso"), false, false),
            Allowed
        );
        // The marker check cannot read the root of an ISO.
        assert_eq!(autoconfig_rule("my-build.iso", false, false), Refused);
        assert_eq!(autoconfig_rule("my-build.IMG", false, false), ProbeMarker);
        assert_eq!(autoconfig_rule("my-build.img.xz", false, false), Refused);
        assert_eq!(autoconfig_rule("rootfs.tar.xz", false, false), Refused);
        assert_eq!(
            autoconfig_rule(&format!("{armbian}.tar.xz"), true, false),
            Refused
        );
        assert_eq!(autoconfig_rule("anything.tar.xz", true, true), Allowed);
        assert_eq!(autoconfig_rule("renamed.img.gz", false, true), Allowed);
    }

    /// Build an in-memory uncompressed tar from `(path, contents)` entries.
    fn build_tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (path, contents) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(contents.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append_data(&mut header, path, *contents).unwrap();
        }
        builder.into_inner().unwrap()
    }

    #[test]
    fn flash_dir_only_is_not_qdl() {
        // A tar carrying a flash/ dir and a disk-sdcard.img name but neither of
        // the two required QDL files must NOT be detected as QDL.
        let tar = build_tar(&[
            ("arduino-images/flash/some-other.xml", b"<data/>"),
            ("arduino-images/disk-sdcard.img.root", b"rootfs-bytes"),
        ]);
        assert!(!check_tar_for_qdl(&tar[..]));
    }

    #[test]
    fn both_required_files_present_is_qdl() {
        // rawprogram0.xml + prog_firehose_ddr.elf together => QDL.
        let tar = build_tar(&[
            ("arduino-images/flash/rawprogram0.xml", b"<data/>"),
            ("arduino-images/flash/prog_firehose_ddr.elf", b"\x7fELF"),
        ]);
        assert!(check_tar_for_qdl(&tar[..]));
    }

    #[test]
    fn only_rawprogram_is_not_qdl() {
        // rawprogram0.xml alone (no firehose elf) must NOT be QDL.
        let tar = build_tar(&[("flash/rawprogram0.xml", b"<data/>")]);
        assert!(!check_tar_for_qdl(&tar[..]));
    }
}
