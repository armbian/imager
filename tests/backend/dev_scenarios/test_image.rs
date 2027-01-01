// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn size_limits() {
    assert!(test_image_len(0, false).is_err());
    assert!(test_image_len(dev::MAX_TEST_IMAGE_MB + 1, false).is_err());
    assert_eq!(
        test_image_len(dev::MAX_TEST_IMAGE_MB, false).unwrap(),
        32 * 1024 * MB
    );
    assert_eq!(test_image_len(1, true).unwrap() % dev::SIM_SECTOR_SIZE, 300);
}

#[test]
fn names_carry_only_numbers() {
    assert_eq!(test_image_name(64, false), "devsim-test-64mb.img");
    assert_eq!(test_image_name(64, true), "devsim-test-64mb-unaligned.img");
}

#[test]
fn writes_pattern_at_both_ends_and_replaces() {
    let cache = tempfile::tempdir().unwrap();
    let path = make_test_image_in(cache.path(), 3, true).unwrap();
    let data = std::fs::read(&path).unwrap();
    assert_eq!(data.len() as u64, 3 * MB + dev::UNALIGNED_TAIL_BYTES);
    assert_eq!(&data[..16], &pattern(0, 16)[..]);
    let end = data.len() as u64;
    assert_eq!(&data[data.len() - 16..], &pattern(end - 16, 16)[..]);
    assert!(data[(MB as usize) + 10..(MB as usize) + 20]
        .iter()
        .all(|b| *b == 0));
    assert_eq!(make_test_image_in(cache.path(), 3, true).unwrap(), path);
}

#[cfg(unix)]
#[test]
fn refuses_a_symlink_at_the_image_path() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path();
    let dir = owned_dir_in(cache, dev::TEST_IMAGE_DIR, true).unwrap();
    let target = cache.join("victim");
    std::fs::write(&target, b"keep").unwrap();
    std::os::unix::fs::symlink(&target, dir.join(test_image_name(1, false))).unwrap();
    assert!(make_test_image_in(cache, 1, false).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"keep");
}
