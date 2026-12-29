// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

use crate::utils::test_archives::in_two_parts;
use crate::utils::test_scratch_dir;

// Arduino UNO Q: flash files in `arduino-images/flash/`, the rootfs one level up (`../disk-sdcard.img.root`).
fn arduino_layout(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = test_scratch_dir(tag);
    let root = extraction_dir(&dir);
    let flash_dir = root.join("arduino-images").join("flash");
    fs::create_dir_all(&flash_dir).unwrap();
    fs::write(
        root.join("arduino-images").join("disk-sdcard.img.root"),
        b"rootfs",
    )
    .unwrap();
    (dir, root, flash_dir)
}

#[test]
fn rawprogram_files_resolve_only_inside_the_extraction() {
    let (dir, root, flash_dir) = arduino_layout("resolve");
    let rootfs = resolve_flash_file(&root, &flash_dir, "../disk-sdcard.img.root").unwrap();
    assert_eq!(
        rootfs,
        root.canonicalize()
            .unwrap()
            .join("arduino-images")
            .join("disk-sdcard.img.root")
    );
    assert!(resolve_flash_file(&root, &flash_dir, "./gpt_main0.bin").is_ok());
    assert!(resolve_flash_file(&root, &flash_dir, "missing.bin").is_ok());
    for escape in ["../../../outside.img", "/etc/passwd"] {
        assert!(
            resolve_flash_file(&root, &flash_dir, escape).is_err(),
            "{escape}"
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_extraction_is_refused() {
    let (dir, root, flash_dir) = arduino_layout("resolve-link");
    let victim = dir.join("user.img");
    fs::write(&victim, b"mine").unwrap();
    std::os::unix::fs::symlink(&victim, flash_dir.join("rootfs.img")).unwrap();
    assert!(resolve_flash_file(&root, &flash_dir, "rootfs.img").is_err());
    fs::remove_dir_all(&dir).unwrap();
}

fn tar_with(entry_type: tar::EntryType, path: &str) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut file = tar::Header::new_gnu();
    file.set_size(4);
    file.set_mode(0o644);
    file.set_cksum();
    builder
        .append_data(&mut file, "flash/rawprogram0.xml", &b"<x/>"[..])
        .unwrap();
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(entry_type);
    header.set_size(0);
    header.set_mode(0o644);
    if matches!(entry_type, tar::EntryType::Symlink | tar::EntryType::Link) {
        builder
            .append_link(&mut header, path, "flash/rawprogram0.xml")
            .unwrap();
    } else {
        header.set_cksum();
        builder.append_data(&mut header, path, &b""[..]).unwrap();
    }
    builder.into_inner().unwrap()
}

#[test]
fn only_files_and_directories_are_unpacked() {
    let dir = test_scratch_dir("allowlist");
    let unpack = |entry_type, path: &str| {
        let target = dir.join(format!("{entry_type:?}"));
        fs::create_dir_all(&target).unwrap();
        safe_unpack(&tar_with(entry_type, path)[..], &target)
    };
    assert!(unpack(tar::EntryType::Regular, "flash/patch0.xml").is_ok());
    assert!(unpack(tar::EntryType::Directory, "flash/sub").is_ok());
    for refused in [
        tar::EntryType::Symlink,
        tar::EntryType::Link,
        tar::EntryType::Fifo,
        tar::EntryType::Char,
        tar::EntryType::Block,
    ] {
        assert!(
            unpack(refused, "flash/disk-sdcard.img.root").is_err(),
            "{refused:?}"
        );
    }
    assert!(!dir
        .join("Symlink")
        .join("flash")
        .join("disk-sdcard.img.root")
        .exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_board_archive_in_two_parts_is_read_to_its_end() {
    let dir = test_scratch_dir("two-parts");
    let files = tar_with(tar::EntryType::Regular, "flash/patch0.xml");
    for ext in ["gz", "bz2", "xz", "zst"] {
        let archive = dir.join(format!("board.tar.{ext}"));
        fs::write(&archive, in_two_parts(&files, ext)).unwrap();
        let mut read = Vec::new();

        open_tar_reader(&archive)
            .unwrap()
            .read_to_end(&mut read)
            .unwrap();

        assert!(read == files, "{ext}: archive cut");
    }
    fs::remove_dir_all(&dir).unwrap();
}
