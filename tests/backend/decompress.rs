// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;

fn state() -> Arc<DownloadState> {
    Arc::new(DownloadState::new())
}

#[test]
fn missing_input_is_tagged() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out.img");
    let err = decompress_with_gz(&tmp.path().join("missing.gz"), &out, &state()).unwrap_err();
    assert!(
        err.starts_with(&format!("{TAG_DECOMPRESS_FAILED} {OPEN_INPUT_FAILED}: ")),
        "{err}"
    );
}

#[test]
fn corrupt_archive_is_tagged() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("bad.gz");
    std::fs::write(&input, b"not a gzip stream at all").unwrap();
    let err = decompress_with_gz(&input, &tmp.path().join("out.img"), &state()).unwrap_err();
    assert!(
        err.starts_with("[DECOMPRESS_FAILED] gz decompression error: "),
        "{err}"
    );
}

#[test]
fn cancel_is_tagged_and_still_says_cancelled() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("bad.gz");
    std::fs::write(&input, b"x").unwrap();
    let st = state();
    st.is_cancelled.store(true, Ordering::SeqCst);
    let err = decompress_with_gz(&input, &tmp.path().join("out.img"), &st).unwrap_err();
    assert_eq!(err, "[CANCELLED] Decompression cancelled");
}

fn entries(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.count())
}

#[test]
fn a_valid_archive_of_nothing_is_refused_and_removed() {
    use flate2::{write::GzEncoder, Compression};
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("empty.img.gz");
    let gz = GzEncoder::new(Vec::new(), Compression::default())
        .finish()
        .unwrap();
    std::fs::write(&input, gz).unwrap();
    let out = tmp.path().join("out");

    let err = decompress_local_file_in(&input, &out, &state()).unwrap_err();

    assert!(err.starts_with(crate::utils::TAG_IMAGE_INVALID), "{err}");
    assert_eq!(entries(&out), 0, "the empty output must be deleted");
}

#[test]
fn an_empty_input_is_refused_before_any_output() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("empty.img.xz");
    std::fs::write(&input, b"").unwrap();
    let out = tmp.path().join("out");

    let err = decompress_local_file_in(&input, &out, &state()).unwrap_err();

    assert!(err.starts_with(crate::utils::TAG_IMAGE_INVALID), "{err}");
    assert!(!out.exists());
}

#[test]
fn a_failed_decompression_leaves_no_output() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("bad.img.gz");
    std::fs::write(&input, b"not a gzip stream at all").unwrap();
    let out = tmp.path().join("out");
    let st = state();

    let err = decompress_local_file_in(&input, &out, &st).unwrap_err();

    assert!(err.starts_with(TAG_DECOMPRESS_FAILED), "{err}");
    assert_eq!(entries(&out), 0);
    assert!(!st.is_decompressing.load(Ordering::SeqCst));
}

#[test]
fn a_real_archive_still_decompresses() {
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write as _;
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("a.img.gz");
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&[5u8; 4096]).unwrap();
    std::fs::write(&input, enc.finish().unwrap()).unwrap();
    let out = tmp.path().join("out");

    let path = decompress_local_file_in(&input, &out, &state()).unwrap();

    assert_eq!(std::fs::read(path).unwrap(), vec![5u8; 4096]);
}
