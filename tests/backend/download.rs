// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::test_server::{answer_once, client, silent_address};

fn refused(r: Result<&str, AppError>) -> bool {
    r.is_err_and(|e| e.code() == ErrorCode::InvalidFileName)
}

#[test]
fn filename_is_the_last_url_segment() {
    assert_eq!(
        extract_filename("https://dl.armbian.com/a/b/x.img.xz?mirror=1"),
        Ok("x.img.xz")
    );
    assert_eq!(
        extract_filename("https://dl.armbian.com/a/x%5C..img.xz"),
        Ok("x%5C..img.xz")
    );
    assert_eq!(
        extract_filename("https://dl.armbian.com/a/x.img.xz#..\\y"),
        Ok("x.img.xz")
    );
    assert_eq!(
        extract_filename("https://dl.armbian.com/a/x.img.xz#frag?q=1"),
        Ok("x.img.xz")
    );
    assert!(extract_filename("https://dl.armbian.com/a/").is_err());
}

#[test]
fn filename_with_windows_separators_is_refused() {
    assert!(refused(extract_filename(
        "https://dl.armbian.com/a/..\\..\\x.img.xz"
    )));
    assert!(refused(extract_filename(
        "https://dl.armbian.com/a/C:\\x.img.xz"
    )));
    assert!(refused(extract_filename("https://dl.armbian.com/a/..")));
    assert!(refused(extract_filename(
        "https://dl.armbian.com/a/x\0.img"
    )));
}

#[test]
fn a_finished_download_takes_its_name_as_it_came() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join(cache::partial_name("a.img.xz"));
    let output = dir.path().join("a.img.xz");
    std::fs::write(&temp, b"compressed").unwrap();

    finish_image(&temp, &output).unwrap();

    assert_eq!(std::fs::read(&output).unwrap(), b"compressed");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_download_that_cannot_take_its_name_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join(cache::partial_name("a.img.xz"));
    std::fs::write(&temp, b"compressed").unwrap();
    let output = dir.path().join("missing").join("a.img.xz");

    let error = finish_image(&temp, &output).unwrap_err();

    assert_eq!(error.code(), ErrorCode::ImageNotSaved, "{error}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn an_empty_download_is_refused_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join(cache::partial_name("a.img.xz"));
    std::fs::write(&temp, b"").unwrap();

    let empty = finish_image(&temp, &dir.path().join("a.img.xz")).unwrap_err();

    assert_eq!(empty.code(), ErrorCode::ImageInvalid, "{empty}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

struct Refused {
    error: AppError,
    file_kept: bool,
    offered_to_the_person: bool,
}

/// What `refuse_unverified` does with a downloaded file whose check ended in `error`.
async fn refuse(error: AppError, state: &DownloadState) -> Refused {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join(cache::partial_name("a.img.xz"));
    std::fs::write(&temp, b"compressed").unwrap();
    let error = refuse_unverified(state, &temp, error).await;
    let offered_to_the_person = *state.temp_path.lock().await == Some(temp.clone());
    Refused {
        error,
        file_kept: temp.exists(),
        offered_to_the_person,
    }
}

#[tokio::test]
async fn a_file_with_another_sha_is_deleted() {
    let mismatch = sha_mismatch_err("aa", "bb");
    assert_eq!(
        mismatch.to_string(),
        "[SHA_MISMATCH] SHA256 mismatch: expected aa, got bb"
    );

    let refused = refuse(mismatch.clone(), &DownloadState::new()).await;

    assert_eq!(refused.error, mismatch);
    assert!(!refused.file_kept && !refused.offered_to_the_person);
}

#[tokio::test]
async fn a_file_whose_sha_cannot_be_fetched_waits_for_the_choice_of_the_person() {
    let unavailable = sha_unavailable("timed out").context("Failed to fetch SHA");

    let refused = refuse(unavailable, &DownloadState::new()).await;

    assert_eq!(
        refused.error,
        AppError::new(
            ErrorCode::ShaUnavailable,
            "SHA256 verification failed: Failed to fetch SHA: timed out"
        )
    );
    assert!(refused.file_kept && refused.offered_to_the_person);
}

#[tokio::test]
async fn a_file_that_cannot_be_checked_for_another_reason_is_deleted() {
    for code in [
        ErrorCode::ImageNotSaved,
        ErrorCode::NoSpace,
        ErrorCode::Unknown,
    ] {
        let refused = refuse(AppError::new(code, "why"), &DownloadState::new()).await;

        let expected = AppError::new(code, "SHA256 verification failed: why");
        assert_eq!(refused.error, expected);
        assert!(!refused.file_kept && !refused.offered_to_the_person);
    }
}

#[tokio::test]
async fn a_tag_quoted_in_the_words_of_an_error_decides_nothing() {
    let words = "[SHA_UNAVAILABLE] x: [SHA_UNAVAILABLE] y";
    for code in [ErrorCode::ShaMismatch, ErrorCode::ImageNotSaved] {
        let refused = refuse(AppError::new(code, words), &DownloadState::new()).await;
        assert!(!refused.file_kept && !refused.offered_to_the_person);
        assert_eq!(refused.error.code(), code);
    }

    let words = "[SHA_MISMATCH] x: [SHA_MISMATCH] y";
    let unavailable = AppError::new(ErrorCode::ShaUnavailable, words);
    let refused = refuse(unavailable, &DownloadState::new()).await;
    assert!(refused.file_kept && refused.offered_to_the_person);
}

#[tokio::test]
async fn a_cancel_during_the_check_deletes_the_file_whatever_the_check_said() {
    let state = DownloadState::new();
    state.is_cancelled.store(true, Ordering::SeqCst);

    let refused = refuse(sha_unavailable("timed out"), &state).await;

    assert_eq!(refused.error.code(), ErrorCode::Cancelled);
    assert!(!refused.file_kept && !refused.offered_to_the_person);
}

#[tokio::test]
async fn a_sha_that_cannot_be_had_never_costs_the_download() {
    let refused = fetch_expected_sha(&client(), &silent_address()).await;
    assert_eq!(refused.unwrap_err().code(), ErrorCode::ShaUnavailable);

    for answer in [
        "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n",
        "HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n<html></html>",
        "HTTP/1.1 200 OK\r\ncontent-length: 900\r\n\r\nabc",
    ] {
        let (url, server) = answer_once(answer);
        let error = fetch_expected_sha(&client(), &url).await.unwrap_err();
        server.join().unwrap();
        assert_eq!(error.code(), ErrorCode::ShaUnavailable, "{error}");
    }
}
