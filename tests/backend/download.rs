// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::TAG_INVALID_FILE_NAME;

fn refused(r: Result<&str, String>) -> bool {
    r.is_err_and(|e| e.starts_with(TAG_INVALID_FILE_NAME))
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

    assert!(error.starts_with("[IMAGE_NOT_SAVED] "), "{error}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn sha_mismatch_keeps_tag_at_start_of_final_error() {
    let e = sha_mismatch_err("aa", "bb");
    assert_eq!(e, "[SHA_MISMATCH] SHA256 mismatch: expected aa, got bb");
    assert_eq!(sha_failure_err(&e), e);
}

#[test]
fn sha_unavailable_wording_is_unchanged() {
    let e = "[SHA_UNAVAILABLE] Invalid SHA file format";
    assert_eq!(
        sha_failure_err(e),
        "SHA256 verification failed: [SHA_UNAVAILABLE] Invalid SHA file format"
    );
}
