// SPDX-License-Identifier: MIT
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn writes_are_read_back_at_once_and_a_failed_flush_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image");
    std::fs::write(&path, vec![7u8; 4 * 4096]).unwrap();
    let base = 4096;
    let across = [1u8; 600];

    let read_only = PartDev::new(std::fs::File::open(&path).unwrap(), base);
    read_only.write_offset(4000, &across);
    assert_eq!(read_only.read_offset(4000)[..600], across);
    assert_eq!(read_only.read_offset(4000)[600..], [7u8; 4096 - 600]);
    assert!(read_only.flush().is_err());
    assert_eq!(std::fs::read(&path).unwrap(), vec![7u8; 4 * 4096]);

    let options = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path);
    let writable = PartDev::new(options.unwrap(), base);
    writable.write_offset(4000, &across);
    writable.flush().unwrap();
    let mut expected = vec![7u8; 4 * 4096];
    expected[4096 + 4000..4096 + 4600].copy_from_slice(&across);
    assert_eq!(std::fs::read(&path).unwrap(), expected);
}
