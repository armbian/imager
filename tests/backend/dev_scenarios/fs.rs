// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn creates_and_accepts_a_real_subdirectory() {
    let cache = tempfile::tempdir().unwrap();
    let cache = cache.path();
    let dir = owned_dir_in(cache, "sub", true).unwrap();
    assert_eq!(dir, cache.canonicalize().unwrap().join("sub"));
    assert!(owned_dir_in(cache, "sub", false).is_ok());
    assert!(owned_dir_in(cache, "missing", false).is_err());
}

#[test]
fn refuses_a_file_in_place_of_the_directory() {
    let cache = tempfile::tempdir().unwrap();
    std::fs::write(cache.path().join("sub"), b"x").unwrap();
    assert!(owned_dir_in(cache.path(), "sub", false).is_err());
}

#[cfg(unix)]
#[test]
fn refuses_a_symlinked_directory() {
    let cache = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), cache.path().join("sub")).unwrap();
    assert!(owned_dir_in(cache.path(), "sub", false).is_err());
    assert!(owned_dir_in(cache.path(), "sub", true).is_err());
}
