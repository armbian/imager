// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::flash::FlashState;
use std::path::PathBuf;

fn image(dir: &std::path::Path, len: usize) -> PathBuf {
    let path = dir.join("image.img");
    let data: Vec<u8> = (0..len).map(|i| (i % 253) as u8 + 1).collect();
    std::fs::write(&path, data).unwrap();
    path
}

fn vdisk(dir: &std::path::Path, len: u64) -> (PathBuf, File) {
    let path = dir.join("disk.vdisk.img");
    let file = File::create(&path).unwrap();
    file.set_len(len).unwrap();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    (path, file)
}

#[tokio::test]
async fn writes_and_verifies_an_unaligned_image() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image_len = 3 * 1024 * 1024 + 300;
    let image = image(dir, image_len);
    let disk_len = 16 * 1024 * 1024;
    let (disk, file) = vdisk(dir, disk_len);
    let state = Arc::new(FlashState::new());

    flash_to_vdisk(&image, "test", file, state.clone(), true)
        .await
        .unwrap();

    let written = std::fs::read(&disk).unwrap();
    assert_eq!(written.len() as u64, disk_len, "the file must not grow");
    assert_eq!(&written[..image_len], &std::fs::read(&image).unwrap()[..]);
    assert!(written[image_len..image_len + 212].iter().all(|b| *b == 0));
    assert_eq!(
        state.verified_bytes.load(Ordering::SeqCst),
        image_len as u64
    );
}

#[tokio::test]
async fn refuses_a_disk_without_room_for_image_and_erase() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image = image(dir, 1024 * 1024);
    let (disk, file) = vdisk(dir, 11 * 1024 * 1024 - 512);
    let err = flash_to_vdisk(&image, "test", file, Arc::new(FlashState::new()), false)
        .await
        .unwrap_err();
    assert!(err.to_string().starts_with("[DEVICE_TOO_SMALL:"), "{err}");
    assert_eq!(
        std::fs::metadata(&disk).unwrap().len(),
        11 * 1024 * 1024 - 512
    );
    assert!(std::fs::read(&disk).unwrap().iter().all(|b| *b == 0));
}

#[tokio::test]
async fn a_cancel_before_the_write_leaves_the_disk_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image = image(dir, 1024 * 1024);
    let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
    let before: Vec<u8> = (0..16 * 1024 * 1024).map(|i| (i % 7) as u8 + 1).collect();
    std::fs::write(&disk, &before).unwrap();
    let state = Arc::new(FlashState::new());
    state.is_cancelled.store(true, Ordering::SeqCst);

    let err = flash_to_vdisk(&image, "test", file, state.clone(), false)
        .await
        .unwrap_err();

    assert_eq!(err, crate::flash::cancelled_err());
    assert!(state.is_cancelled.load(Ordering::SeqCst));
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
    assert!(
        std::fs::read(&disk).unwrap() == before,
        "nothing may be erased"
    );
}

#[tokio::test]
async fn a_cancelled_flash_never_writes_once_the_next_one_starts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image = image(dir, 1024 * 1024);
    let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
    let before: Vec<u8> = (0..16 * 1024 * 1024).map(|i| (i % 5) as u8 + 1).collect();
    std::fs::write(&disk, &before).unwrap();
    let state = Arc::new(FlashState::new());
    let old = state.begin_session().await.unwrap();
    state.cancel();
    let next = {
        let state = state.clone();
        tokio::spawn(async move { state.begin_session().await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    let err = flash_to_vdisk(&image, "test", file, state.clone(), false)
        .await
        .unwrap_err();
    drop(old);
    let next = next.await.unwrap();

    assert_eq!(err, crate::flash::cancelled_err());
    assert!(
        std::fs::read(&disk).unwrap() == before,
        "nothing may be erased"
    );
    assert!(next.is_ok());
    assert!(state.ensure_not_cancelled().is_ok());
}

#[test]
fn a_newer_authorization_is_left_for_its_own_flash() {
    use super::super::authorization::SavedAuthorization;
    use super::super::bindings::{AuthorizationExternalForm, SafeAuthRef};
    *SAVED_AUTH.lock().unwrap() = Some(SavedAuthorization {
        auth_ref: SafeAuthRef(std::ptr::null_mut()),
        external_form: AuthorizationExternalForm { bytes: [0; 32] },
        device_path: "/dev/rdisk99".to_string(),
        saved_at: 7,
    });

    let refused = open_device_with_saved_auth("/dev/rdisk99", 7)
        .err()
        .unwrap();
    assert_eq!(refused.code(), ErrorCode::DeviceOpenFailed);
    let kept = SAVED_AUTH.lock().unwrap().take();
    assert_eq!(kept.map(|auth| auth.saved_at), Some(7));
}

#[test]
fn only_an_open_that_fails_frees_the_authorization() {
    let auth_ref = std::ptr::dangling_mut::<libc::c_void>() as AuthorizationRef;
    let mut freed = Vec::new();
    let refused = keep_authorization(Err(not_opened("authopen failed")), auth_ref, |freed_ref| {
        freed.push(freed_ref)
    });
    assert_eq!(
        refused.err().unwrap().to_string(),
        "[DEVICE_OPEN_FAILED] authopen failed"
    );
    assert_eq!(freed, [auth_ref]);

    let kept = keep_authorization(Ok(tempfile::tempfile().unwrap()), auth_ref, |_| {
        panic!("the open disk needs it")
    });
    assert_eq!(kept.unwrap().auth_ref.0, auth_ref);
}

#[tokio::test]
async fn refuses_anything_but_a_regular_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image = image(dir, 1024);
    let null = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/null")
        .unwrap();
    let err = flash_to_vdisk(
        &image,
        "/dev/null",
        null,
        Arc::new(FlashState::new()),
        false,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), ErrorCode::DeviceInvalidPath, "{err}");
}

fn sentinel(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 11) as u8 + 1).collect()
}

#[tokio::test]
async fn an_empty_image_leaves_the_disk_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image = image(dir, 0);
    let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
    let before = sentinel(16 * 1024 * 1024);
    std::fs::write(&disk, &before).unwrap();
    let state = Arc::new(FlashState::new());

    let err = flash_to_vdisk(&image, "test", file, state.clone(), true)
        .await
        .unwrap_err();

    assert_eq!(err.code(), ErrorCode::ImageInvalid, "{err}");
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
    assert!(
        std::fs::read(&disk).unwrap() == before,
        "nothing may be erased"
    );
}

#[tokio::test]
async fn a_directory_as_image_leaves_the_disk_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image_dir = dir.join("image.img");
    std::fs::create_dir(&image_dir).unwrap();
    let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
    let before = sentinel(16 * 1024 * 1024);
    std::fs::write(&disk, &before).unwrap();

    let err = flash_to_vdisk(&image_dir, "test", file, Arc::new(FlashState::new()), false)
        .await
        .unwrap_err();

    assert_eq!(err.code(), ErrorCode::ImageInvalid, "{err}");
    assert!(
        std::fs::read(&disk).unwrap() == before,
        "nothing may be erased"
    );
}

#[tokio::test]
async fn an_image_shorter_than_its_length_fails_the_write() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image_len = 1024 * 1024;
    let image = image(dir, image_len);
    let (_disk, mut file) = vdisk(dir, 16 * 1024 * 1024);
    let fd = file.as_raw_fd();
    let mut image_file = File::open(&image).unwrap();
    let claimed = image_len as u64 + 4096;

    let err = do_flash_work(
        &mut image_file,
        "test",
        &mut file,
        fd,
        claimed,
        Arc::new(FlashState::new()),
        false,
    )
    .await
    .unwrap_err();

    assert_eq!(
        err,
        crate::flash::image_length_changed_err(image_len as u64, claimed)
    );
}
