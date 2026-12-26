// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Tauri command handlers for QDL (Qualcomm EDL) device detection and flashing.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

use crate::autoconfig::{prepare_flash_copy, PrepError};
use crate::flash::{reject_simulated, FlashSession, FlashState, SessionRefusal};
use crate::qdl;
use crate::qdl::QdlDevice;
use crate::utils::{autoconfig_temp_dir, ensure_regular_nonempty, qdl_temp_dir};
use crate::{log_error, log_info};

use super::state::AppState;

fn worker_error(reason: &str) -> String {
    format!("{} QDL flash worker {reason}", qdl::TAG_QDL_ERROR)
}

fn join_error(error: tokio::task::JoinError) -> String {
    worker_error(if error.is_cancelled() {
        "did not run"
    } else {
        "panicked"
    })
}

fn log_outcome(result: Result<(), String>) -> Result<(), String> {
    match &result {
        Ok(()) => log_info!("qdl_operations", "QDL flash completed successfully"),
        Err(e) => log_error!("qdl_operations", "QDL flash failed: {e}"),
    }
    result
}

async fn run_flash_task<C, F>(
    session: FlashSession,
    cleanup: C,
    flash_state: Arc<FlashState>,
    flash: F,
) -> Result<(), String>
where
    C: Send + 'static,
    F: FnOnce(Arc<FlashState>) -> Result<(), String> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let _session = session;
        let result = {
            let _cleanup = cleanup;
            catch_unwind(AssertUnwindSafe(|| flash(flash_state)))
                .unwrap_or_else(|_| Err(worker_error("panicked")))
        };
        log_outcome(result)
    })
    .await
    .map_err(join_error)?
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
    qdl::detect::get_qdl_devices()
}

/// Fail fast before extraction or downloads; the flash re-resolves right before connecting.
fn check_edl_target(device_path: &str) -> Result<(), String> {
    reject_simulated(device_path)
        .and_then(|_| qdl::detect::resolve_edl_device(device_path))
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

/// Flash a QDL image (TAR archive) to the EDL device at `device_path` (`qdl://...` from
/// `get_qdl_devices`). Pipeline: Extract TAR -> Connect USB -> Sahara -> Firehose -> Reset.
#[tauri::command]
pub async fn flash_qdl_image(
    tar_path: String,
    device_path: String,
    autoconfig: Option<crate::autoconfig::AutoconfigConfig>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    log_info!(
        "qdl_operations",
        "Starting QDL flash: {} -> {}",
        tar_path,
        device_path
    );

    let flash_state = state.flash_state.clone();
    let session = begin_qdl_session(&flash_state).await?;

    #[cfg(debug_assertions)]
    if let Some(result) = super::dev_scenarios::intercept_qdl_flash(
        crate::dev_scenarios::flash_sim::QdlKind::Tar,
        std::path::Path::new(&tar_path),
        &device_path,
        flash_state.clone(),
    )
    .await
    {
        return result;
    }

    run_flash_task(session, (), flash_state, move |state| {
        qdl::flash::check_cancelled(&state)?;
        check_edl_target(&device_path)?;
        let tar_path = PathBuf::from(tar_path);
        ensure_regular_nonempty(&tar_path)?;
        let extract_dir = qdl_temp_dir();
        let _extraction = ExtractionCleanup(extract_dir.clone());
        let flash_dir = qdl::extract::extract_qdl_archive(&tar_path, &extract_dir)
            .map_err(|e| format!("TAR extraction failed: {e}"))?;
        qdl::flash::check_cancelled(&state)?;
        let extract_root = qdl::extract::extraction_dir(&extract_dir);
        qdl::flash::qdl_flash(&flash_dir, &extract_root, &device_path, autoconfig, state)
    })
    .await
}

/// Flash a UFS image (a downloaded + decompressed `.img`) to the EDL device at `device_path`
/// via a single raw Firehose write. The loader is resolved from `soc`, then from `board_slug`,
/// since the Armbian API reports `soc` as null for these boards.
#[tauri::command]
pub async fn flash_qdl_ufs_image(
    image_path: String,
    soc: String,
    board_slug: String,
    device_path: String,
    autoconfig: Option<crate::autoconfig::AutoconfigConfig>,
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

    let image_path = PathBuf::from(&image_path);

    #[cfg(debug_assertions)]
    if let Some(result) = super::dev_scenarios::intercept_qdl_flash(
        crate::dev_scenarios::flash_sim::QdlKind::Ufs,
        std::path::Path::new(&image_path),
        &device_path,
        flash_state.clone(),
    )
    .await
    {
        return result;
    }

    // Its temporary copy and flash slot must outlive a dropped IPC caller.
    tokio::spawn(async move {
        let prep = async {
            check_edl_target(&device_path)?;
            ensure_regular_nonempty(&image_path)?;
            qdl::flash::check_cancelled(&flash_state)?;
            let resolved = qdl::registry::resolve(&board_slug).await.ok_or_else(|| {
                format!(
                    "{} No QDL metadata for board '{board_slug}' (SoC hint '{soc}')",
                    qdl::TAG_QDL_ERROR
                )
            })?;
            if resolved.storage != qdl::QdlStorage::Ufs {
                return Err(format!(
                    "{} Board '{board_slug}' is not a UFS QDL target",
                    qdl::TAG_QDL_ERROR
                ));
            }
            qdl::flash::check_cancelled(&flash_state)?;
            let loader_path = qdl::loader::ensure_loader(&resolved)
                .await
                .map_err(|e| format!("Firehose loader unavailable: {e}"))?;
            qdl::flash::check_cancelled(&flash_state)?;
            let has_provisioning_docs =
                resolved.provision_rel.is_some() || resolved.provision_sha256.is_some();

            let working_copy = match autoconfig {
                Some(cfg) => Some(
                    prepare_flash_copy(
                        image_path.clone(),
                        autoconfig_temp_dir(),
                        cfg,
                        true,
                        flash_state.clone(),
                    )
                    .await
                    .map_err(|e| match e {
                        PrepError::Cancelled => qdl::QDL_CANCELLED_ERROR.to_string(),
                        PrepError::Failed(message) => {
                            format!("{} {message}", qdl::TAG_QDL_AUTOCONFIG_FAILED)
                        }
                    })?,
                ),
                None => None,
            };
            qdl::flash::check_cancelled(&flash_state)?;
            let write_path = working_copy
                .as_ref()
                .map_or(image_path, |copy| copy.path().to_path_buf());
            Ok((write_path, loader_path, has_provisioning_docs, working_copy))
        }
        .await;
        let (write_path, loader_path, has_provisioning_docs, working_copy) = match prep {
            Ok(prep) => prep,
            Err(e) => return log_outcome(Err(e)),
        };
        run_flash_task(session, working_copy, flash_state, move |state| {
            qdl::flash::qdl_flash_ufs(
                &write_path,
                &loader_path,
                &device_path,
                has_provisioning_docs,
                state,
            )
        })
        .await
    })
    .await
    .map_err(join_error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use tokio::sync::oneshot;

    const TEST_TIMEOUT: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn a_late_cancel_cannot_relabel_a_wire_failure_or_success() {
        for expected in [
            Ok(()),
            Err(qdl::TAG_QDL_DISCONNECTED.to_string()),
            Err(qdl::QDL_CANCELLED_ERROR.to_string()),
        ] {
            let state = Arc::new(FlashState::new());
            let session = state.begin_session().await.unwrap();
            let result = expected.clone();
            assert_eq!(
                run_flash_task(session, (), state, move |state| {
                    state.is_cancelled.store(true, Ordering::SeqCst);
                    result
                })
                .await,
                expected
            );
        }
    }

    #[tokio::test]
    async fn panic_text_and_cancel_flag_are_not_transport_evidence() {
        let state = Arc::new(FlashState::new());
        let session = state.begin_session().await.unwrap();
        let err = run_flash_task(session, (), state.clone(), move |state| {
            state.is_cancelled.store(true, Ordering::SeqCst);
            panic!("[QDL_DISCONNECTED] Error receiving data");
        })
        .await
        .unwrap_err();
        assert_eq!(err, worker_error("panicked"));
        assert!(state.begin_session().await.is_ok());
    }

    struct FileCleanup(PathBuf);

    impl Drop for FileCleanup {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).unwrap();
        }
    }

    #[tokio::test]
    async fn cleanup_precedes_retry_even_after_the_waiting_caller_drops() {
        let dir = tempfile::tempdir().unwrap();
        let extract_dir = dir.path().join("qdl-extract");
        let working_copy = dir.path().join("working.img");
        std::fs::create_dir_all(extract_dir.join("flash")).unwrap();
        std::fs::write(&working_copy, b"profile image").unwrap();
        let state = Arc::new(FlashState::new());
        let session = state.begin_session().await.unwrap();
        let (entered_tx, entered_rx) = oneshot::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();
        let held_copy = working_copy.clone();
        let held_extract = extract_dir.clone();
        let caller = tokio::spawn(run_flash_task(
            session,
            (
                ExtractionCleanup(held_extract.clone()),
                FileCleanup(held_copy.clone()),
            ),
            state.clone(),
            move |_| {
                entered_tx.send(()).unwrap();
                resume_rx.recv_timeout(TEST_TIMEOUT).unwrap();
                assert!(held_copy.is_file());
                assert!(held_extract.is_dir());
                Ok(())
            },
        ));
        tokio::time::timeout(TEST_TIMEOUT, entered_rx)
            .await
            .unwrap()
            .unwrap();
        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());
        assert!(extract_dir.is_dir());
        assert!(working_copy.is_file());
        resume_tx.send(()).unwrap();
        let _retry = tokio::time::timeout(TEST_TIMEOUT, state.begin_session())
            .await
            .unwrap()
            .unwrap();
        assert!(!extract_dir.exists());
        assert!(!working_copy.exists());
    }
}
