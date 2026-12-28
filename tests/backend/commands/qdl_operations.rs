// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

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
async fn a_tar_that_cannot_take_the_profile_is_refused_and_left_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let tar_path = dir.path().join("source.tar");
    let output = dir.path().join("extraction");
    tar_fixture(&tar_path, b"not ext4", 8, "");
    let original = std::fs::read(&tar_path).unwrap();
    let state = Arc::new(FlashState::new());
    let session = state.begin_session().await.unwrap();
    let tar = ExtractedTar::open(&tar_path, &output, session, &state).unwrap();

    let refusal = preflight_tar_profile(&tar.program, &profile())
        .err()
        .unwrap();
    assert!(refusal.starts_with("[QDL_AUTOCONFIG_FAILED] "), "{refusal}");

    let none = resolve_tar_profile(None, state.clone(), |_, _| async {
        panic!("no profile, no keys")
    })
    .await
    .unwrap();
    let failed = inject_then_write(none, &state, || Err("fixture write failed".into()));
    assert_eq!(failed.unwrap_err(), "fixture write failed");
    inject_then_write(None, &state, || Ok(())).unwrap();

    assert_eq!(std::fs::read(&tar_path).unwrap(), original);
    drop(tar);
    assert!(!qdl::extract::extraction_dir(&output).exists());
    assert_eq!(state.prep_stage(), None);
}

#[tokio::test]
async fn tar_account_preflight_refuses_before_resolution_and_rechecks_before_the_writer() {
    use crate::autoconfig::{
        self,
        tests::{fixture_rootfs, NEW_FIRSTLOGIN},
    };
    use armbian_write_conf::read_bare_ext4_file_capped;

    let dir = tempfile::tempdir().unwrap();
    let root = "root:x:0:0:root:/root:/bin/bash\n";
    let root_group = "root:x:0:\n";
    let nobody = "nobody:x:65534:65534::/nonexistent:/usr/sbin/nologin\n";
    let occupied = format!("{root}other:x:1000:1000::/home/other:/bin/bash\n");
    let clean = format!("{root}{nobody}");
    let Some(image) = fixture_rootfs(dir.path(), &occupied, root_group, Some(NEW_FIRSTLOGIN))
    else {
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
            Some(NEW_FIRSTLOGIN),
            autoconfig::TAG_EXISTING_USER,
        ),
        (
            clean.as_str(),
            "root:x:0:\nimager:x:115:\n",
            Some(NEW_FIRSTLOGIN),
            autoconfig::TAG_USER_NAME_TAKEN,
        ),
        (
            root,
            "malformed group",
            Some(NEW_FIRSTLOGIN),
            autoconfig::TAG_USERS_UNREADABLE,
        ),
        (root, root_group, None, autoconfig::TAG_NOT_ARMBIAN),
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

    let image = fixture_rootfs(dir.path(), &clean, root_group, Some(NEW_FIRSTLOGIN)).unwrap();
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
        let refusal = preflight_tar_profile(&tar.program, &config).err().unwrap();
        assert!(
            refusal.starts_with(qdl::TAG_QDL_AUTOCONFIG_FAILED),
            "{attrs}, {window}: {refusal}"
        );
    }

    tar_fixture(&tar_path, &bytes, window, "");
    let original = std::fs::read(&tar_path).unwrap();
    let session = state.begin_session().await.unwrap();
    let tar = ExtractedTar::open(&tar_path, &output, session, &state).unwrap();
    let rootfs = tar.flash_dir.join("../root.img");
    let ready = preflight_tar_profile(&tar.program, &config).unwrap();
    let profile = resolve_tar_profile(Some((config.clone(), ready)), state.clone(), fake_resolve)
        .await
        .unwrap();
    inject_then_write(profile, &state, || {
        let preset =
            read_bare_ext4_file_capped(&rootfs, crate::config::autoconfig::PRESET_PATH, 4096)
                .unwrap();
        assert!(std::str::from_utf8(&preset)
            .unwrap()
            .contains("PRESET_USER_NAME=\"imager\"\n"));
        assert_eq!(state.prep_stage(), None);
        Ok(())
    })
    .unwrap();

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
    let err = inject_then_write(profile, &state, || {
        panic!("refusal must precede the writer")
    })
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
