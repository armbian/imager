// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Tauri command handlers for QDL (Qualcomm EDL) device detection and flashing.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::State;

use crate::autoconfig::{resolve_profile, AutoconfigConfig, ResolvedProfile};
use crate::config::flash as cfg;
#[cfg(debug_assertions)]
use crate::dev_scenarios::flash_sim::QdlKind;
use crate::flash::{reject_simulated, FlashSession, FlashState, SessionRefusal};
use crate::qdl;
use crate::qdl::flash::{InjectableRootfs, TarProgram};
use crate::qdl::QdlDevice;
use crate::utils::{ensure_regular_nonempty, qdl_temp_dir, tagged, working_copies_dir};
use crate::working_copy::{PrepError, PrepStageGuard};
use crate::{log_error, log_info, log_warn};

use super::prepare::{discard_if_damaged, prepare_image, ImageJob};
use super::state::AppState;

fn tag_join_error(e: tokio::task::JoinError) -> String {
    log_error!("qdl_operations", "QDL task stopped: {}", e);
    format!("{} {e}", qdl::TAG_QDL_ERROR)
}

struct ExtractionCleanup(PathBuf);

impl Drop for ExtractionCleanup {
    fn drop(&mut self) {
        qdl::extract::cleanup_extraction(&self.0);
    }
}

/// One flash at a time, as for block devices; a cancel maps to the QDL cancel error.
async fn begin_qdl_session(flash_state: &FlashState) -> Result<FlashSession, String> {
    flash_state.begin_session().await.map_err(|refusal| {
        let message = match refusal {
            SessionRefusal::Cancelled(_) => qdl::QDL_CANCELLED_ERROR.to_string(),
            SessionRefusal::Busy(_) => refusal.message(),
        };
        log_error!("qdl_operations", "QDL flash not started: {}", message);
        message
    })
}

/// Detect connected USB devices in Qualcomm EDL mode (VID:PID 05c6:9008); empty list if none.
#[tauri::command]
pub async fn get_qdl_devices() -> Result<Vec<QdlDevice>, String> {
    #[cfg(debug_assertions)]
    if let Some(devices) = super::dev_scenarios::qdl_devices_override() {
        return Ok(devices);
    }
    tokio::task::spawn_blocking(qdl::detect::get_qdl_devices)
        .await
        .map_err(tag_join_error)?
}

/// False when the person closes the password window.
#[tauri::command]
pub async fn allow_edl_access(state: State<'_, AppState>) -> Result<bool, String> {
    #[cfg(debug_assertions)]
    if let Some(result) = super::dev_scenarios::allow_edl_access_override().await {
        return result;
    }
    let _session = begin_qdl_session(&state.flash_state).await?;
    allow_connected_boards().await.map_err(|e| {
        log_error!("qdl_operations", "USB permission not set up: {}", e);
        e
    })
}

#[cfg(target_os = "linux")]
async fn allow_connected_boards() -> Result<bool, String> {
    tokio::task::spawn_blocking(qdl::detect::allow_access)
        .await
        .map_err(tag_join_error)?
}

#[cfg(not(target_os = "linux"))]
async fn allow_connected_boards() -> Result<bool, String> {
    Err(format!(
        "{} only Linux needs a permission for USB boards",
        qdl::TAG_QDL_ERROR
    ))
}

fn qdl_prep_error(e: PrepError) -> String {
    match e {
        PrepError::Cancelled => qdl::QDL_CANCELLED_ERROR.to_string(),
        PrepError::Image(message) => message,
        PrepError::Failed(message) => tagged(qdl::TAG_QDL_AUTOCONFIG_FAILED, message),
    }
}

/// Fail fast before extraction or downloads; the flash re-resolves right before connecting.
fn check_edl_target(device_path: &str) -> Result<(), String> {
    reject_simulated(device_path)
        .and_then(|_| qdl::detect::resolve_edl_serial(device_path))
        .map(|_| ())
        .map_err(|e| {
            log_error!(
                "qdl_operations",
                "Refusing EDL target {:?}: {}",
                device_path,
                e
            );
            e
        })
}

struct ExtractedTar {
    _extraction: ExtractionCleanup,
    _session: FlashSession,
    flash_dir: PathBuf,
    program: TarProgram,
}

impl ExtractedTar {
    fn open(
        tar_path: &Path,
        extract_dir: &Path,
        session: FlashSession,
        flash_state: &FlashState,
    ) -> Result<Self, String> {
        qdl::flash::check_cancelled(flash_state)?;
        let extract_root = qdl::extract::extraction_dir(extract_dir);
        qdl::extract::validate_extraction_paths(extract_dir, &extract_root)?;
        let source = tar_path
            .canonicalize()
            .map_err(|e| format!("Could not resolve the TAR source: {e}"))?;
        if extract_root
            .canonicalize()
            .is_ok_and(|root| source.starts_with(root))
        {
            return Err("Refusing to use a TAR source inside the QDL extraction directory".into());
        }
        // Keep the cleanup ahead of the session release on early return or unwind.
        let cleanup = ExtractionCleanup(extract_root.clone());
        let extracted = {
            let _stage = PrepStageGuard::start(flash_state, cfg::PREP_STAGE_EXTRACTING);
            qdl::extract::extract_qdl_archive(tar_path, extract_dir, &flash_state.is_cancelled)
        };
        // A cancel ends the extraction with an error of its own, which must not be told as a bad archive.
        qdl::flash::check_cancelled(flash_state)?;
        let flash_dir = extracted.inspect_err(|e| discard_if_damaged(tar_path, e))?;
        let program = TarProgram::read(&flash_dir, &extract_root)?;
        Ok(Self {
            _extraction: cleanup,
            _session: session,
            flash_dir,
            program,
        })
    }

    fn flash(
        self,
        profile: Option<TarProfile>,
        device_path: &str,
        state: Arc<FlashState>,
    ) -> Result<(), String> {
        inject_then_write(profile, &state, || {
            qdl::flash::qdl_flash(&self.flash_dir, &self.program, device_path, state.clone())
        })
    }
}

type TarProfile = (InjectableRootfs, ResolvedProfile);

/// An archive that cannot take the profile is refused here, before USB is touched.
fn preflight_tar_profile(
    program: &TarProgram,
    config: &AutoconfigConfig,
) -> Result<InjectableRootfs, String> {
    let rootfs = program
        .injectable_rootfs()
        .map_err(|e| tagged(qdl::TAG_QDL_AUTOCONFIG_FAILED, e))?;
    rootfs.preflight(config)?;
    Ok(rootfs)
}

async fn resolve_tar_profile<F: Future<Output = Result<ResolvedProfile, PrepError>>>(
    preflight: Option<Preflight>,
    flash_state: Arc<FlashState>,
    resolve: impl FnOnce(AutoconfigConfig, Arc<FlashState>) -> F,
) -> Result<Option<TarProfile>, String> {
    qdl::flash::check_cancelled(&flash_state)?;
    let Some((config, rootfs)) = preflight else {
        return Ok(None);
    };
    let profile = resolve(config, flash_state).await.map_err(qdl_prep_error)?;
    Ok(Some((rootfs, profile)))
}

fn inject_then_write(
    profile: Option<TarProfile>,
    flash_state: &FlashState,
    write: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    qdl::flash::check_cancelled(flash_state)?;
    if let Some((rootfs, profile)) = profile {
        let _stage = PrepStageGuard::start(flash_state, cfg::PREP_STAGE_APPLYING_PROFILE);
        rootfs.inject(&profile)?;
    }
    qdl::flash::check_cancelled(flash_state)?;
    write()
}

#[tauri::command]
pub async fn flash_qdl_image(
    tar_path: String,
    device_path: String,
    autoconfig: Option<AutoconfigConfig>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    log_info!(
        "qdl_operations",
        "Starting QDL flash: {tar_path} -> {device_path}"
    );

    let flash_state = state.flash_state.clone();
    let session = begin_qdl_session(&flash_state).await?;

    let result = flash_tar(tar_path, device_path, autoconfig, flash_state, session).await;
    match &result {
        Ok(()) => log_info!("qdl_operations", "QDL flash completed"),
        Err(e) => log_error!("qdl_operations", "QDL flash failed: {e}"),
    }
    result
}

async fn flash_tar(
    tar_path: String,
    device_path: String,
    autoconfig: Option<AutoconfigConfig>,
    flash_state: Arc<FlashState>,
    session: FlashSession,
) -> Result<(), String> {
    let tar_path = PathBuf::from(tar_path);
    #[cfg(debug_assertions)]
    if let Some(board) = super::dev_scenarios::simulated_board(&device_path) {
        let (board, size) = (board?, ensure_regular_nonempty(&tar_path)?);
        let _extracted = extract_tar(tar_path, None, session, flash_state.clone()).await?;
        return super::dev_scenarios::write_board(board, QdlKind::Tar, size, flash_state).await;
    }

    check_edl_target(&device_path)?;
    let (tar, preflight) = extract_tar(tar_path, autoconfig, session, flash_state.clone()).await?;

    let profile = resolve_tar_profile(preflight, flash_state.clone(), resolve_profile).await?;
    tokio::task::spawn_blocking(move || tar.flash(profile, &device_path, flash_state))
        .await
        .map_err(tag_join_error)?
}

type Preflight = (AutoconfigConfig, InjectableRootfs);

async fn extract_tar(
    tar_path: PathBuf,
    autoconfig: Option<AutoconfigConfig>,
    session: FlashSession,
    flash_state: Arc<FlashState>,
) -> Result<(ExtractedTar, Option<Preflight>), String> {
    ensure_regular_nonempty(&tar_path)?;
    tokio::task::spawn_blocking(move || {
        let tar = ExtractedTar::open(&tar_path, &qdl_temp_dir(), session, &flash_state)?;
        let preflight = autoconfig
            .map(|config| {
                preflight_tar_profile(&tar.program, &config).map(|rootfs| (config, rootfs))
            })
            .transpose()?;
        Ok((tar, preflight))
    })
    .await
    .map_err(tag_join_error)?
}

/// Flash a UFS image, unpacked first when it is compressed, to the EDL device at `device_path`
/// via a single raw Firehose write. The loader is resolved from `soc`, then from `board_slug`,
/// since the Armbian API reports `soc` as null for these boards.
#[tauri::command]
pub async fn flash_qdl_ufs_image(
    image_path: String,
    soc: String,
    board_slug: String,
    device_path: String,
    autoconfig: Option<AutoconfigConfig>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    log_info!(
        "qdl_operations",
        "Starting QDL UFS flash: {} -> {}",
        image_path,
        device_path
    );

    let flash_state = state.flash_state.clone();
    let session = begin_qdl_session(&flash_state).await?;

    let job = ImageJob {
        image: PathBuf::from(&image_path),
        copies: working_copies_dir(),
        profile: autoconfig,
        state: flash_state.clone(),
    };

    #[cfg(debug_assertions)]
    if let Some(board) = super::dev_scenarios::simulated_board(&device_path) {
        let board = board?;
        // A test image is often empty and could not take a profile.
        let job = ImageJob {
            profile: None,
            ..job
        };
        let image = prepare_image(job, None).await.map_err(qdl_prep_error)?;
        let size = ensure_regular_nonempty(image.path())?;
        return super::dev_scenarios::write_board(board, QdlKind::Ufs, size, flash_state).await;
    }

    check_edl_target(&device_path)?;

    let image = prepare_image(job, None).await.map_err(qdl_prep_error)?;
    qdl::flash::check_cancelled(&flash_state)?;
    // Resolve the board's QDL facts from the API (bundled fallback), then fetch the
    // loader and provisioning descriptor from the API blob proxy with digest checks.
    let resolved = qdl::registry::resolve(&board_slug).await.ok_or_else(|| {
        let msg = format!("No QDL metadata for board '{board_slug}' (SoC hint '{soc}')");
        log_error!("qdl_operations", "{}", msg);
        format!("{} {msg}", qdl::TAG_QDL_ERROR)
    })?;

    if resolved.storage != qdl::QdlStorage::Ufs {
        let msg = format!("Board '{board_slug}' is not a UFS QDL target");
        log_error!("qdl_operations", "{}", msg);
        return Err(format!("{} {msg}", qdl::TAG_QDL_ERROR));
    }

    let loader_path = qdl::loader::ensure_loader(&resolved).await.map_err(|e| {
        log_error!("qdl_operations", "Firehose loader unavailable: {}", e);
        tagged(qdl::TAG_QDL_LOADER_UNAVAILABLE, e)
    })?;

    // Provisioning descriptor for setting up a brand-new (unprovisioned) module.
    let provision = qdl::provision::ensure_provision_xml(&resolved).await;
    if let qdl::provision::ProvisionSource::Unavailable(reason) = &provision {
        log_warn!("qdl_operations", "Provision XML unavailable: {}", reason);
    }
    qdl::flash::check_cancelled(&flash_state)?;

    let result = tokio::task::spawn_blocking(move || {
        let _session = session;
        let image = image;
        qdl::flash::qdl_flash_ufs(
            image.path(),
            &loader_path,
            &device_path,
            provision,
            flash_state,
        )
    })
    .await
    .map_err(tag_join_error)?;

    match &result {
        Ok(()) => log_info!("qdl_operations", "QDL UFS flash completed successfully"),
        Err(e) => log_error!("qdl_operations", "QDL UFS flash failed: {}", e),
    }
    result
}

#[cfg(test)]
#[path = "../../../tests/backend/commands/qdl_operations.rs"]
mod tests;
