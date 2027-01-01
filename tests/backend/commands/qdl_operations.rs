// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::test_archives::compressed;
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
    assert_eq!(refusal.code(), ErrorCode::QdlAutoconfigFailed, "{refusal}");

    let none = resolve_tar_profile(None, state.clone(), |_, _| async {
        panic!("no profile, no keys")
    })
    .await
    .unwrap();
    let failed = inject_then_write(none, &state, || Err(qdl::failed("fixture write failed")));
    assert_eq!(failed.unwrap_err(), qdl::failed("fixture write failed"));
    inject_then_write(None, &state, || Ok(())).unwrap();

    assert_eq!(std::fs::read(&tar_path).unwrap(), original);
    drop(tar);
    assert!(!qdl::extract::extraction_dir(&output).exists());
    assert_eq!(state.prep_stage(), None);
}

#[tokio::test]
async fn tar_account_preflight_refuses_before_resolution_and_rechecks_before_the_writer() {
    use crate::autoconfig::tests::{fixture_rootfs, NEW_FIRSTLOGIN};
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
    for (passwd, group, marker, code) in [
        (
            occupied.as_str(),
            root_group,
            Some(NEW_FIRSTLOGIN),
            ErrorCode::AutoconfigExistingUser,
        ),
        (
            clean.as_str(),
            "root:x:0:\nimager:x:115:\n",
            Some(NEW_FIRSTLOGIN),
            ErrorCode::AutoconfigUserNameTaken,
        ),
        (
            root,
            "malformed group",
            Some(NEW_FIRSTLOGIN),
            ErrorCode::AutoconfigUsersUnreadable,
        ),
        (root, root_group, None, ErrorCode::AutoconfigNotArmbian),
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
        assert_eq!(refusal.code(), code, "{refusal}");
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
        assert_eq!(
            refusal.code(),
            ErrorCode::QdlAutoconfigFailed,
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
    assert_eq!(err.code(), ErrorCode::AutoconfigExistingUser, "{err}");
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

/// `end_edl_flash` as the interface sees it.
fn told(error: AppError) -> (ErrorCode, String) {
    let error = end_edl_flash(Err(error)).unwrap_err();
    (error.code(), error.to_string())
}

#[test]
fn an_edl_flash_never_ends_in_an_error_without_a_code_or_with_another_file_as_the_way_out() {
    for (error, code, line) in [
        (
            AppError::new(ErrorCode::Unknown, "Failed to enumerate USB devices: gone"),
            ErrorCode::QdlError,
            "[QDL_ERROR] Failed to enumerate USB devices: gone",
        ),
        (
            AppError::new(ErrorCode::Unknown, "\"/a: [CANCELLED]\" is gone"),
            ErrorCode::QdlError,
            "[QDL_ERROR] \"/a: [CANCELLED]\" is gone",
        ),
        (
            AppError::new(ErrorCode::ImageMissing, "gone"),
            ErrorCode::QdlError,
            "[QDL_ERROR] [IMAGE_MISSING] gone",
        ),
        (
            AppError::new(ErrorCode::ImageDamaged, "corrupt xz stream"),
            ErrorCode::ImageDamaged,
            "[IMAGE_DAMAGED] corrupt xz stream",
        ),
        (
            AppError::new(ErrorCode::NoSpace, "full"),
            ErrorCode::NoSpace,
            "[NO_SPACE] full",
        ),
        (
            qdl::cancelled(),
            ErrorCode::QdlCancelled,
            "[QDL_CANCELLED] Flash cancelled by user",
        ),
        (
            SessionRefusal::Busy(1).error(),
            ErrorCode::FlashBusy,
            "[FLASH_BUSY] ",
        ),
    ] {
        let (told_code, told_line) = told(error);
        assert_eq!(told_code, code, "{told_line}");
        assert!(told_line.starts_with(line), "{told_line}");
    }
    assert_eq!(end_edl_flash(Ok(())), Ok(()));
}

#[test]
fn a_failed_preparation_keeps_its_code_and_a_cancelled_one_is_a_cancel_of_the_board() {
    for code in [
        ErrorCode::AutoconfigUserNameTaken,
        ErrorCode::AutoconfigNoSpace,
        ErrorCode::AutoconfigFailed,
        ErrorCode::SshKeysNone,
    ] {
        let profile = AppError::new(code, "why");
        let crossing = qdl_prep_error(PrepError::Failed(profile));
        assert_eq!(told(crossing).0, code);
    }
    let image = AppError::new(ErrorCode::DecompressFailed, "why");
    let crossing = qdl_prep_error(PrepError::Image(image));
    assert_eq!(told(crossing).0, ErrorCode::DecompressFailed);
    let crossing = qdl_prep_error(PrepError::Cancelled);
    assert_eq!(told(crossing).0, ErrorCode::QdlCancelled);
}

#[test]
fn of_the_board_archives_that_do_not_open_only_the_damaged_one_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let tar_path = dir.path().join("source.tar");
    tar_fixture(&tar_path, b"rootfs", 8, "");
    let good = compressed(&std::fs::read(&tar_path).unwrap(), "xz");
    let mut link = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Symlink);
    header.set_size(0);
    link.append_link(&mut header, "an x: [IMAGE_DAMAGED] y", "z")
        .unwrap();
    let quoting = compressed(&link.into_inner().unwrap(), "xz");

    let file = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let damaged = file("damaged.tar.xz", &good[..good.len() / 2]);
    let quoting = file("quoting.tar.xz", &quoting);
    let missing = dir.path().join("missing.tar.xz");
    // The system reads no bytes from a folder, as from a disk that fails.
    let unreadable = dir.path().join("unreadable.tar.xz");
    std::fs::create_dir(&unreadable).unwrap();

    let output = dir.path().join("extraction");
    let state = FlashState::new();
    for (archive, code, deleted) in [
        (&damaged, ErrorCode::ImageDamaged, true),
        (&quoting, ErrorCode::ImageInvalid, false),
        (&missing, ErrorCode::ImageInvalid, false),
        (&unreadable, ErrorCode::ImageInvalid, false),
    ] {
        let mut removed = false;
        let error = extract_or_discard(archive, &output, &state, |path| {
            assert_eq!(path, archive);
            removed = true;
        })
        .unwrap_err();
        assert_eq!(error.code(), code, "{error}");
        assert_eq!(removed, deleted, "{error}");
    }

    state.cancel();
    let cancelled = extract_or_discard(&damaged, &output, &state, |_| {
        panic!("a cancel says nothing about the archive")
    });
    assert_eq!(cancelled.unwrap_err(), qdl::cancelled());
}
