// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn create_list_open_delete() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path();
    let path = create_in(cache, "disk-1", 2).unwrap();
    assert!(path.ends_with("dev-vdisks/disk-1.vdisk.img"));
    assert_eq!(size_in(cache, "disk-1"), Some(2 * MB));
    assert!(
        create_in(cache, "disk-1", 2).is_err(),
        "overwrote an existing disk"
    );

    let listed = list_in(cache);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "disk-1");

    let (file, opened) = open_in(cache, "disk-1").unwrap();
    assert!(file.metadata().unwrap().is_file());
    assert_eq!(opened, path.canonicalize().unwrap());

    delete_in(cache, "disk-1").unwrap();
    assert!(size_in(cache, "disk-1").is_none());
    assert!(open_in(cache, "disk-1").is_err(), "open must not create");
    assert!(delete_in(cache, "disk-1").is_err());
}

#[test]
fn refuses_bad_ids_and_sizes() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path();
    for id in ["", "../x", "A", "a/b", "a.b"] {
        assert!(create_in(cache, id, 1).is_err(), "{id:?} created");
        assert!(open_in(cache, id).is_err());
        assert!(delete_in(cache, id).is_err());
    }
    assert!(create_in(cache, "a", 0).is_err());
    assert!(create_in(cache, "a", dev::MAX_VDISK_MB + 1).is_err());
}

#[test]
fn refuses_symlinks_in_place_of_a_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path();
    let dir = owned_dir_in(cache, dev::VDISK_DIR, true).unwrap();
    let victim = cache.join("victim");
    std::fs::write(&victim, b"keep").unwrap();
    std::os::unix::fs::symlink(&victim, dir.join(file_name("evil"))).unwrap();

    assert!(open_in(cache, "evil").is_err());
    assert!(delete_in(cache, "evil").is_err());
    assert!(size_in(cache, "evil").is_none());
    assert!(create_in(cache, "evil", 1).is_err());
    assert!(list_in(cache).is_empty());
    assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
}

#[test]
fn refuses_a_directory_in_place_of_a_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path();
    let dir = owned_dir_in(cache, dev::VDISK_DIR, true).unwrap();
    std::fs::create_dir(dir.join(file_name("d"))).unwrap();
    assert!(open_in(cache, "d").is_err());
    assert!(delete_in(cache, "d").is_err());
}

#[test]
fn refuses_a_symlinked_vdisk_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path();
    let outside_dir = tempfile::tempdir().unwrap();
    let outside = outside_dir.path();
    std::fs::write(outside.join(file_name("x")), vec![0u8; 1024]).unwrap();
    std::os::unix::fs::symlink(outside, cache.join(dev::VDISK_DIR)).unwrap();
    assert!(open_in(cache, "x").is_err());
    assert!(delete_in(cache, "x").is_err());
    assert!(create_in(cache, "y", 1).is_err());
    assert!(outside.join(file_name("x")).exists());
}
