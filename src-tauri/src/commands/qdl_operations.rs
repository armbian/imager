// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Tauri command handlers for QDL (Qualcomm EDL) device detection and flashing.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::autoconfig::{
    prepare_flash_copy, resolve_profile, AutoconfigConfig, PrepError, PrepStageGuard,
    ResolvedProfile,
};
use crate::config::flash as cfg;
use crate::flash::{reject_simulated, FlashSession, FlashState, SessionRefusal};
use crate::qdl;
use crate::qdl::flash::{InjectableRootfs, TarProgram};
use crate::qdl::QdlDevice;
use crate::utils::{autoconfig_temp_dir, ensure_regular_nonempty, qdl_temp_dir};
use crate::{log_error, log_info, log_warn};

use super::state::AppState;

/// Tag error codes so the frontend can map them to i18n keys.
fn tag_join_error(e: tokio::task::JoinError) -> String {
    let msg = e.to_string();
    if msg.contains("Error sending data") || msg.contains("Error receiving data") {
        qdl::TAG_QDL_DISCONNECTED.to_string()
    } else if msg.contains("cancelled") || msg.contains("Interrupted") {
        qdl::TAG_QDL_CANCELLED.to_string()
    } else {
        format!("{} {}", qdl::TAG_QDL_ERROR, msg)
    }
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

fn qdl_prep_error(e: PrepError) -> String {
    match e {
        PrepError::Cancelled => qdl::QDL_CANCELLED_ERROR.to_string(),
        PrepError::Failed(message) => format!("{} {message}", qdl::TAG_QDL_AUTOCONFIG_FAILED),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileSkipReason {
    UnsupportedRootfsLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum QdlFlashCompletion {
    Completed,
    ProfileSkipped { reason: ProfileSkipReason },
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
        let flash_dir = {
            let _stage = PrepStageGuard::start(flash_state, cfg::PREP_STAGE_EXTRACTING);
            qdl::extract::extract_qdl_archive(tar_path, extract_dir)?
        };
        qdl::flash::check_cancelled(flash_state)?;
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
        profile: TarProfile,
        device_path: &str,
        state: Arc<FlashState>,
    ) -> Result<QdlFlashCompletion, String> {
        profile.finish(&state, || {
            qdl::flash::qdl_flash(&self.flash_dir, &self.program, device_path, state.clone())
        })
    }
}

enum TarProfile {
    NotRequested,
    UnsupportedLayout,
    Ready(InjectableRootfs, Box<ResolvedProfile>),
}

fn preflight_tar_profile(
    program: &TarProgram,
    config: &AutoconfigConfig,
) -> Result<Option<InjectableRootfs>, String> {
    let rootfs = program
        .injectable_rootfs()
        .map_err(|e| format!("{} {e}", qdl::TAG_QDL_AUTOCONFIG_FAILED))?;
    if let Some(rootfs) = &rootfs {
        rootfs.preflight(config)?;
    }
    Ok(rootfs)
}

async fn resolve_tar_profile<F: Future<Output = Result<ResolvedProfile, PrepError>>>(
    preflight: Option<(AutoconfigConfig, Option<InjectableRootfs>)>,
    flash_state: Arc<FlashState>,
    resolve: impl FnOnce(AutoconfigConfig, Arc<FlashState>) -> F,
) -> Result<TarProfile, String> {
    qdl::flash::check_cancelled(&flash_state)?;
    match preflight {
        None => Ok(TarProfile::NotRequested),
        Some((config, Some(rootfs))) => {
            let profile = resolve(config, flash_state).await.map_err(qdl_prep_error)?;
            Ok(TarProfile::Ready(rootfs, Box::new(profile)))
        }
        Some((_, None)) => {
            log_warn!(
                "qdl_operations",
                "TAR rootfs layout does not support autoconfig; flashing unchanged"
            );
            Ok(TarProfile::UnsupportedLayout)
        }
    }
}

impl TarProfile {
    fn finish(
        self,
        flash_state: &FlashState,
        write: impl FnOnce() -> Result<(), String>,
    ) -> Result<QdlFlashCompletion, String> {
        qdl::flash::check_cancelled(flash_state)?;
        let completion = match self {
            Self::NotRequested => QdlFlashCompletion::Completed,
            Self::UnsupportedLayout => QdlFlashCompletion::ProfileSkipped {
                reason: ProfileSkipReason::UnsupportedRootfsLayout,
            },
            Self::Ready(rootfs, profile) => {
                let _stage = PrepStageGuard::start(flash_state, cfg::PREP_STAGE_APPLYING_PROFILE);
                rootfs.inject(&profile)?;
                QdlFlashCompletion::Completed
            }
        };
        qdl::flash::check_cancelled(flash_state)?;
        write()?;
        Ok(completion)
    }
}

#[tauri::command]
pub async fn flash_qdl_image(
    tar_path: String,
    device_path: String,
    autoconfig: Option<AutoconfigConfig>,
    state: State<'_, AppState>,
) -> Result<QdlFlashCompletion, String> {
    log_info!(
        "qdl_operations",
        "Starting QDL flash: {tar_path} -> {device_path}"
    );

    let flash_state = state.flash_state.clone();
    let session = begin_qdl_session(&flash_state).await?;

    let result = flash_tar(tar_path, device_path, autoconfig, flash_state, session).await;
    match &result {
        Ok(completion) => log_info!("qdl_operations", "QDL flash completed: {completion:?}"),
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
) -> Result<QdlFlashCompletion, String> {
    #[cfg(debug_assertions)]
    if let Some(result) = super::dev_scenarios::intercept_qdl_flash(
        crate::dev_scenarios::flash_sim::QdlKind::Tar,
        Path::new(&tar_path),
        &device_path,
        flash_state.clone(),
    )
    .await
    {
        return result.map(|()| QdlFlashCompletion::Completed);
    }

    check_edl_target(&device_path)?;
    let tar_path = PathBuf::from(tar_path);
    ensure_regular_nonempty(&tar_path)?;
    let preflight_state = flash_state.clone();
    let (tar, preflight) = tokio::task::spawn_blocking(move || {
        let tar = ExtractedTar::open(&tar_path, &qdl_temp_dir(), session, &preflight_state)?;
        let preflight = autoconfig
            .map(|config| {
                preflight_tar_profile(&tar.program, &config).map(|rootfs| (config, rootfs))
            })
            .transpose()?;
        Ok::<_, String>((tar, preflight))
    })
    .await
    .map_err(tag_join_error)??;

    let profile = resolve_tar_profile(preflight, flash_state.clone(), resolve_profile).await?;
    tokio::task::spawn_blocking(move || tar.flash(profile, &device_path, flash_state))
        .await
        .map_err(tag_join_error)?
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

    check_edl_target(&device_path)?;
    ensure_regular_nonempty(&image_path)?;

    // Inject into a per-flash copy before connecting, so the cached image stays pristine.
    let working_copy = match autoconfig {
        Some(cfg) => Some(
            // Catalog images always carry the script, so the marker probe only refuses custom images built without it.
            prepare_flash_copy(
                image_path.clone(),
                autoconfig_temp_dir(),
                cfg,
                true,
                flash_state.clone(),
            )
            .await
            .map_err(qdl_prep_error)?,
        ),
        None => None,
    };
    qdl::flash::check_cancelled(&flash_state)?;
    // Resolve the board's QDL facts from the API (bundled fallback), then fetch the
    // loader and provisioning descriptor from the API blob proxy with digest checks.
    let resolved = qdl::registry::resolve(&board_slug).await.ok_or_else(|| {
        let msg = format!("No QDL metadata for board '{board_slug}' (SoC hint '{soc}')");
        log_error!("qdl_operations", "{}", msg);
        format!("{} {msg}", qdl::TAG_QDL_ERROR)
    })?;

    if resolved.storage != qdl::QdlStorage::Ufs {
        return Err(format!(
            "{} Board '{board_slug}' is not a UFS QDL target",
            qdl::TAG_QDL_ERROR
        ));
    }

    let loader_path = qdl::loader::ensure_loader(&resolved).await.map_err(|e| {
        log_error!("qdl_operations", "Firehose loader unavailable: {}", e);
        e
    })?;

    // Provisioning descriptor for setting up a brand-new (unprovisioned) module.
    let provision = qdl::provision::ensure_provision_xml(&resolved).await;
    if let qdl::provision::ProvisionSource::Unavailable(reason) = &provision {
        log_warn!("qdl_operations", "Provision XML unavailable: {}", reason);
    }
    qdl::flash::check_cancelled(&flash_state)?;

    let result = tokio::task::spawn_blocking(move || {
        let _session = session;
        let copy = working_copy;
        let write_path = copy
            .as_ref()
            .map_or(image_path.as_path(), |copy| copy.path());
        qdl::flash::qdl_flash_ufs(
            write_path,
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
mod tests {
    use super::*;
    use std::time::Duration;

    fn tar_fixture(path: &Path, rootfs: &[u8], window: u64, attrs: &str) {
        let xml = format!(
            r#"<data><program label="rootfs" live="1" filename="../root.img" num_partition_sectors="{window}" {attrs}/></data>"#
        );
        let mut tar = tar::Builder::new(std::fs::File::create(path).unwrap());
        for (name, body) in [
            ("flash/rawprogram0.xml", xml.as_bytes()),
            ("flash/prog_firehose_ddr.elf", b"fixture ELF"),
            ("root.img", rootfs),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o600);
            tar.append_data(&mut header, name, body).unwrap();
        }
        tar.finish().unwrap();
    }

    fn profile() -> AutoconfigConfig {
        serde_json::from_value(serde_json::json!({
            "userName": "imager", "userPassword": "test only", "userKeyUrl": "https://example.test/public.keys"
        })).unwrap()
    }

    #[tokio::test]
    async fn unsupported_tar_is_unchanged_and_reports_only_after_success_without_resolving() {
        let dir = tempfile::tempdir().unwrap();
        let tar_path = dir.path().join("source.tar");
        let output = dir.path().join("extraction");
        let source = b"not ext4";
        tar_fixture(&tar_path, source, 8, "");
        let original = std::fs::read(&tar_path).unwrap();
        let state = Arc::new(FlashState::new());
        let session = state.begin_session().await.unwrap();
        let tar = ExtractedTar::open(&tar_path, &output, session, &state).unwrap();

        for write_ok in [true, false] {
            let config = profile();
            let layout = preflight_tar_profile(&tar.program, &config).unwrap();
            let profile =
                resolve_tar_profile(Some((config, layout)), state.clone(), |_, _| async {
                    panic!("unsupported TAR must not resolve keys")
                })
                .await
                .unwrap();
            let result = profile.finish(&state, || {
                assert_eq!(
                    std::fs::read(tar.flash_dir.join("../root.img")).unwrap(),
                    source
                );
                assert_eq!(state.prep_stage(), None);
                if write_ok {
                    Ok(())
                } else {
                    Err("fixture write failed".into())
                }
            });
            if write_ok {
                assert_eq!(
                    serde_json::to_value(result.unwrap()).unwrap(),
                    serde_json::json!({
                        "status": "profileSkipped", "reason": "unsupportedRootfsLayout"
                    })
                );
            } else {
                assert_eq!(result.unwrap_err(), "fixture write failed");
            }
        }
        assert_eq!(std::fs::read(&tar_path).unwrap(), original);
        drop(tar);
        assert!(!qdl::extract::extraction_dir(&output).exists());
        assert_eq!(state.prep_stage(), None);
        assert_eq!(
            serde_json::to_value(QdlFlashCompletion::Completed).unwrap(),
            serde_json::json!({"status": "completed"})
        );
    }

    #[tokio::test]
    async fn tar_account_preflight_refuses_before_resolution_and_rechecks_before_the_writer() {
        use crate::autoconfig::{self, tests::fixture_rootfs};
        use armbian_write_conf::read_bare_ext4_file_capped;

        let dir = tempfile::tempdir().unwrap();
        let root = "root:x:0:0:root:/root:/bin/bash\n";
        let root_group = "root:x:0:\n";
        let nobody = "nobody:x:65534:65534::/nonexistent:/usr/sbin/nologin\n";
        let occupied = format!("{root}other:x:1000:1000::/home/other:/bin/bash\n");
        let clean = format!("{root}{nobody}");
        let Some(image) = fixture_rootfs(dir.path(), &occupied, root_group, true) else {
            return;
        };
        let occupied_bytes = std::fs::read(image).unwrap();
        let tar_path = dir.path().join("source.tar");
        let output = dir.path().join("extraction");
        let sector_size = qdl::QdlStorage::Emmc.sector_size() as u64;
        let state = Arc::new(FlashState::new());
        let config = profile();
        for (passwd, group, marker, tag) in [
            (
                occupied.as_str(),
                root_group,
                true,
                autoconfig::TAG_EXISTING_USER,
            ),
            (
                clean.as_str(),
                "root:x:0:\nimager:x:115:\n",
                true,
                autoconfig::TAG_USER_NAME_TAKEN,
            ),
            (
                root,
                "malformed group",
                true,
                autoconfig::TAG_USERS_UNREADABLE,
            ),
            (root, root_group, false, autoconfig::TAG_NOT_ARMBIAN),
        ] {
            let image = fixture_rootfs(dir.path(), passwd, group, marker).unwrap();
            let bytes = std::fs::read(image).unwrap();
            tar_fixture(
                &tar_path,
                &bytes,
                (bytes.len() as u64).div_ceil(sector_size),
                "",
            );
            let session = state.begin_session().await.unwrap();
            let tar = ExtractedTar::open(&tar_path, &output, session, &state).unwrap();
            let refusal = preflight_tar_profile(&tar.program, &config)
                .err()
                .expect("preflight must refuse");
            assert!(
                refusal.starts_with(qdl::TAG_QDL_AUTOCONFIG_FAILED) && refusal.contains(tag),
                "{refusal}"
            );
            assert!(std::fs::read(tar.flash_dir.join("../root.img")).unwrap() == bytes);
        }

        let image = fixture_rootfs(dir.path(), &clean, root_group, true).unwrap();
        let bytes = std::fs::read(image).unwrap();
        let window = (bytes.len() as u64).div_ceil(sector_size);
        for (attrs, window) in [
            ("SECTOR_SIZE_IN_BYTES=\"4096\"", window),
            ("file_sector_offset=\"1\"", window),
            ("file_sector_offset=\"4294967296\"", window),
            ("sparse=\"true\"", window),
            ("read_back_verify=\"1\"", window),
            ("", window - 1),
        ] {
            tar_fixture(&tar_path, &bytes, window, attrs);
            let session = state.begin_session().await.unwrap();
            let tar = ExtractedTar::open(&tar_path, &output, session, &state).unwrap();
            let layout = preflight_tar_profile(&tar.program, &config).unwrap();
            assert!(layout.is_none(), "{attrs}, {window}");
        }

        tar_fixture(&tar_path, &bytes, window, "");
        let original = std::fs::read(&tar_path).unwrap();
        let session = state.begin_session().await.unwrap();
        let tar = ExtractedTar::open(&tar_path, &output, session, &state).unwrap();
        let rootfs = tar.flash_dir.join("../root.img");
        let ready = preflight_tar_profile(&tar.program, &config).unwrap();
        assert!(ready.is_some());
        let profile =
            resolve_tar_profile(Some((config.clone(), ready)), state.clone(), fake_resolve)
                .await
                .unwrap();
        let completion = profile.finish(&state, || {
            let preset =
                read_bare_ext4_file_capped(&rootfs, crate::config::autoconfig::PRESET_PATH, 4096)
                    .unwrap();
            assert!(std::str::from_utf8(&preset)
                .unwrap()
                .contains("PRESET_USER_NAME=\"imager\"\n"));
            assert_eq!(state.prep_stage(), None);
            Ok(())
        });
        assert_eq!(completion.unwrap(), QdlFlashCompletion::Completed);

        let ready = preflight_tar_profile(&tar.program, &config).unwrap();
        let profile = resolve_tar_profile(
            Some((config, ready)),
            state.clone(),
            |config, state| async {
                std::fs::write(&rootfs, &occupied_bytes).unwrap();
                fake_resolve(config, state).await
            },
        )
        .await
        .unwrap();
        let err = profile
            .finish(&state, || panic!("refusal must precede the writer"))
            .unwrap_err();
        assert!(err.contains(autoconfig::TAG_EXISTING_USER), "{err}");
        assert!(std::fs::read(rootfs).unwrap() == occupied_bytes);
        assert!(std::fs::read(tar_path).unwrap() == original);
    }

    async fn fake_resolve(
        config: AutoconfigConfig,
        _: Arc<FlashState>,
    ) -> Result<ResolvedProfile, PrepError> {
        ResolvedProfile::new(config, None, None, crate::autoconfig::HostRegion::detect())
            .map_err(PrepError::Failed)
    }

    #[tokio::test]
    async fn a_tar_source_in_the_disposable_extraction_is_refused_without_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path();
        let root = qdl::extract::extraction_dir(output);
        std::fs::create_dir(&root).unwrap();
        let source = root.join("keep.tar");
        std::fs::write(&source, b"existing input").unwrap();
        let state = Arc::new(FlashState::new());
        let session = state.begin_session().await.unwrap();
        assert!(ExtractedTar::open(&source, output, session, &state).is_err());
        assert_eq!(std::fs::read(&source).unwrap(), b"existing input");
    }

    #[tokio::test]
    async fn the_extraction_is_gone_before_the_next_flash_starts() {
        let dir = tempfile::tempdir().unwrap();
        let extract_dir = dir.path().join("qdl-extract");
        std::fs::create_dir_all(extract_dir.join("flash")).unwrap();
        let state = Arc::new(FlashState::new());
        let session = state.begin_session().await.unwrap();
        let next = {
            let state = state.clone();
            let extract_dir = extract_dir.clone();
            tokio::spawn(async move {
                let next = state.begin_session().await;
                (next.is_ok(), extract_dir.exists())
            })
        };

        let held = extract_dir.clone();
        tokio::task::spawn_blocking(move || {
            let _session = session;
            let _extraction = ExtractionCleanup(held);
            std::thread::sleep(Duration::from_millis(300));
        })
        .await
        .unwrap();

        assert_eq!(next.await.unwrap(), (true, false));
    }
}
