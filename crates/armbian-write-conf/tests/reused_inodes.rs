// SPDX-License-Identifier: MIT
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! New and rewritten inodes whose on-disk bytes past the fixed fields are not zero.

mod common;

use std::path::{Path, PathBuf};

use armbian_write_conf::{write_entries_into_bare_ext4_image, Entry};
use tempfile::{tempdir, TempDir};

const FS_SIZE: u64 = 64 * 1024 * 1024;
const PRESET: &str = "/root/.not_logged_in_yet";

fn entries() -> [Entry<'static>; 3] {
    [
        Entry::dir("/root/.ssh", 0o700, 0, 0),
        Entry::file("/root/.ssh/authorized_keys", b"key\n", 0o600, 0, 0),
        Entry::file(PRESET, b"PRESET_CONNECT_WIRELESS=\"n\"\n", 0o600, 0, 0),
    ]
}

fn image_with(inode_size: &str, setup: &str) -> Option<(TempDir, PathBuf)> {
    let dir = tempdir().unwrap();
    let image = dir.path().join("fs.img");
    let options = ["-b", "4096", "-I", inode_size];
    common::mkfs_ext4_with(&image, FS_SIZE, &options)?;
    let body = dir.path().join("body");
    std::fs::write(&body, b"old\n").unwrap();
    let setup = setup.replace("BODY", &body.display().to_string());
    common::debugfs_write(
        &image,
        &format!("mkdir root\nsif root mode 040700\n{setup}"),
    )?;
    common::assert_e2fsck_clean(&image, 0);
    Some((dir, image))
}

fn write_and_check(image: &Path) {
    let report = write_entries_into_bare_ext4_image(image, &entries()).unwrap();
    assert!(report.validated);
    common::assert_e2fsck_clean(image, 0);
}

const XATTR: &str = "user.note 0123456789012345678901234567890123456789";

#[test]
fn a_reused_inode_starts_without_the_old_attributes() {
    let setup = format!(
        "write BODY root/.not_logged_in_yet\nwrite BODY root/a\nwrite BODY root/b\n\
         ea_set root/a {XATTR}\nea_set root/b {XATTR}\nrm root/a\nrm root/b\n"
    );
    let Some((_dir, image)) = image_with("256", &setup) else {
        return;
    };
    write_and_check(&image);
    for path in ["/root/.ssh", "/root/.ssh/authorized_keys"] {
        let attributes = common::debugfs_read(&image, &format!("ea_list {path}")).unwrap();
        assert!(!attributes.contains("user.note"), "{path}: {attributes}");
    }
}

#[test]
fn a_rewritten_inode_keeps_its_attributes_and_a_valid_checksum() {
    let setup = format!(
        "write BODY root/.not_logged_in_yet\nea_set root/.not_logged_in_yet {XATTR}\n\
         ea_set root {XATTR}\n"
    );
    let Some((_dir, image)) = image_with("256", &setup) else {
        return;
    };
    write_and_check(&image);
    for path in [PRESET, "/root"] {
        let attributes = common::debugfs_read(&image, &format!("ea_list {path}")).unwrap();
        assert!(attributes.contains("user.note"), "{path}: {attributes}");
    }
}

#[test]
fn every_inode_size_is_written_whole() {
    for inode_size in ["256", "512", "1024"] {
        if let Some((_dir, image)) = image_with(inode_size, "") {
            write_and_check(&image);
        }
    }
}
