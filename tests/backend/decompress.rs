// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::test_archives::{compressed, in_two_parts};

fn state() -> Arc<DownloadState> {
    Arc::new(DownloadState::new())
}

#[test]
fn missing_input_is_tagged() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out.img");
    let err = decompress_with("gz", &tmp.path().join("missing.gz"), &out, &state()).unwrap_err();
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
    let err = decompress_with("gz", &input, &tmp.path().join("out.img"), &state()).unwrap_err();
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
    let err = decompress_with("gz", &input, &tmp.path().join("out.img"), &st).unwrap_err();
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

#[test]
fn every_name_of_a_compressed_image_is_unpacked_before_a_write() {
    for (name, ext) in [
        ("a.img.xz", "xz"),
        ("a.img.gz", "gz"),
        ("a.img.gzip", "gz"),
        ("a.img.bz2", "bz2"),
        ("a.img.zst", "zst"),
        ("a.img.zstd", "zst"),
        ("A.IMG.ZSTD", "zst"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join(name);
        std::fs::write(&input, compressed(&[5u8; 4096], ext)).unwrap();

        assert!(needs_decompression(&input), "{name}");
        let path = decompress_local_file_in(&input, &tmp.path().join("out"), &state()).unwrap();

        assert_eq!(std::fs::read(path).unwrap(), [5u8; 4096], "{name}");
    }
    assert!(!needs_decompression(Path::new("a.img")));
}

#[test]
fn an_archive_in_two_parts_is_read_to_its_end() {
    let image: Vec<u8> = (0..200_000u32).flat_map(u32::to_le_bytes).collect();
    for ext in ["gz", "bz2", "xz", "zst"] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join(format!("a.img.{ext}"));
        std::fs::write(&input, in_two_parts(&image, ext)).unwrap();

        let path = decompress_local_file_in(&input, &tmp.path().join("out"), &state()).unwrap();

        assert!(std::fs::read(path).unwrap() == image, "{ext}: image cut");
    }
}

#[test]
fn the_head_of_an_image_goes_on_into_the_second_part() {
    let image: Vec<u8> = (0..2_000u32).flat_map(u32::to_le_bytes).collect();
    for ext in ["gz", "bz2", "xz", "zst"] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join(format!("a.img.{ext}"));
        std::fs::write(&input, in_two_parts(&image, ext)).unwrap();

        assert!(
            read_image_head(&input, image.len()).unwrap() == image,
            "{ext}"
        );
    }
}

#[test]
fn an_archive_cut_in_its_second_part_is_refused() {
    let image = vec![7u8; 100_000];
    for ext in ["gz", "bz2", "xz", "zst"] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join(format!("a.img.{ext}"));
        let mut archive = in_two_parts(&image, ext);
        archive.truncate(archive.len() - 6);
        std::fs::write(&input, archive).unwrap();
        let out = tmp.path().join("out");

        let err = decompress_local_file_in(&input, &out, &state()).unwrap_err();

        assert!(err.starts_with(TAG_DECOMPRESS_FAILED), "{ext}: {err}");
        assert_eq!(entries(&out), 0, "{ext}: a cut image was left");
    }
}

#[test]
fn a_damaged_archive_is_refused() {
    // Bytes that do not compress: a changed one still unpacks, only the checksum knows.
    let mut seed = 1u32;
    let image: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    })
    .take(300_000)
    .collect();
    for ext in ["gz", "bz2", "xz"] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join(format!("a.img.{ext}"));
        let mut archive = compressed(&image, ext);
        let middle = archive.len() / 2;
        archive[middle] ^= 1;
        std::fs::write(&input, archive).unwrap();
        let out = tmp.path().join("out");

        let err = decompress_local_file_in(&input, &out, &state()).unwrap_err();

        assert!(err.starts_with(TAG_DECOMPRESS_FAILED), "{ext}: {err}");
        assert_eq!(entries(&out), 0, "{ext}: a damaged image was left");
    }
}
