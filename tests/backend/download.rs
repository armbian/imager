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
fn decompressed_name_cannot_collapse_to_a_dot_entry() {
    assert_eq!(decompressed_name("x.img.xz"), Ok("x.img"));
    assert_eq!(decompressed_name("x.img"), Ok("x.img"));
    assert!(refused(decompressed_name("...xz")));
    assert!(refused(decompressed_name("..xz")));
    assert!(refused(decompressed_name(".xz")));
}

fn xz(data: &[u8]) -> Vec<u8> {
    let mut encoder = liblzma::write::XzEncoder::new(Vec::new(), 0);
    std::io::Write::write_all(&mut encoder, data).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn a_finished_image_leaves_only_itself() {
    let dir = tempfile::tempdir().unwrap();
    for (name, content) in [("a.img.xz", xz(&[7; 5000])), ("b.iso", vec![7; 5000])] {
        let temp = dir.path().join(format!("{name}.downloading"));
        std::fs::write(&temp, content).unwrap();
        let output = dir.path().join(decompressed_name(name).unwrap());

        finish_image(&temp, name, &output, &Arc::new(DownloadState::new())).unwrap();

        assert_eq!(std::fs::read(&output).unwrap(), [7; 5000]);
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn a_refused_image_goes_before_its_archive_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let cut = dir.path().join("cut.img");
    std::fs::write(&cut, b"half").unwrap();

    remove_refused_image(&cut).unwrap();
    assert!(!cut.exists());
    remove_refused_image(&cut).unwrap();

    std::fs::create_dir(&cut).unwrap();
    assert!(
        remove_refused_image(&cut).is_err(),
        "no download while it is there"
    );
}

#[test]
fn a_failed_unpack_never_touches_the_final_name() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join("a.img.xz.downloading");
    let noise: Vec<u8> = (0..400_000u32)
        .flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect();
    let mut packed = xz(&noise);
    packed.truncate(packed.len() / 2);
    std::fs::write(&temp, packed).unwrap();
    let output = dir.path().join("a.img");
    std::fs::write(&output, b"old").unwrap();

    assert!(finish_image(&temp, "a.img.xz", &output, &Arc::new(DownloadState::new())).is_err());

    assert_eq!(std::fs::read(&output).unwrap(), b"old");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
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
