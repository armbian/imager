// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use std::io::{Cursor, Error};

fn run_with_total(
    image: &[u8],
    total: u64,
    device: &mut impl Read,
    cancelled: bool,
) -> Result<(), AppError> {
    let state = Arc::new(FlashState::new());
    state.total_bytes.store(total, Ordering::SeqCst);
    state.is_cancelled.store(cancelled, Ordering::SeqCst);
    verify_data(&mut Cursor::new(image.to_vec()), device, state)
}

fn run(image: &[u8], device: &mut impl Read, cancelled: bool) -> Result<(), AppError> {
    run_with_total(image, image.len() as u64, device, cancelled)
}

struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(Error::other("boom"))
    }
}

#[test]
fn matching_data_passes() {
    assert!(run(&[7u8; 1024], &mut Cursor::new(vec![7u8; 1024]), false).is_ok());
}

#[test]
fn data_mismatch_has_its_code() {
    let err = run(&[7u8; 1024], &mut Cursor::new(vec![8u8; 1024]), false).unwrap_err();
    assert_eq!(
        err.to_string(),
        "[VERIFY_MISMATCH] Verification failed: data mismatch at byte 0"
    );
}

#[test]
fn a_device_that_gives_less_was_not_compared() {
    let err = run(&[7u8; 1024], &mut Cursor::new(vec![7u8; 10]), false).unwrap_err();
    assert_eq!(err.code(), ErrorCode::VerifyReadFailed, "{err}");
    assert!(err
        .to_string()
        .contains("size mismatch at byte 0 (expected 1024, got 10)"));
}

#[test]
fn device_read_failure_has_its_code() {
    let err = run(&[7u8; 1024], &mut FailingReader, false).unwrap_err();
    assert_eq!(
        err.to_string(),
        "[VERIFY_READ_FAILED] Failed to read device: boom"
    );
}

#[test]
fn an_image_that_cannot_be_read_back_is_not_blamed_on_the_disk() {
    let state = Arc::new(FlashState::new());
    state.total_bytes.store(1024, Ordering::SeqCst);
    let err =
        verify_data(&mut FailingReader, &mut Cursor::new(vec![7u8; 1024]), state).unwrap_err();
    assert_eq!(
        err.to_string(),
        "[IMAGE_READ_FAILED] Failed to read image: boom"
    );
}

#[test]
fn an_image_shorter_than_the_written_length_fails() {
    let err =
        run_with_total(&[7u8; 1024], 4096, &mut Cursor::new(vec![7u8; 4096]), false).unwrap_err();
    assert_eq!(err.code(), ErrorCode::ImageInvalid, "{err}");
    assert!(
        err.to_string()
            .contains("delivered 1024 bytes, expected 4096"),
        "{err}"
    );
}

#[test]
fn nothing_to_verify_is_refused() {
    let err = run_with_total(&[], 0, &mut Cursor::new(Vec::new()), false).unwrap_err();
    assert_eq!(err.code(), ErrorCode::ImageInvalid, "{err}");
}

#[test]
fn cancel_has_its_code_and_still_says_cancelled() {
    let err = run(&[7u8; 1024], &mut Cursor::new(vec![7u8; 1024]), true).unwrap_err();
    assert_eq!(err.to_string(), "[CANCELLED] Verification cancelled");
}
