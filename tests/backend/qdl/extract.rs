// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

use crate::utils::test_archives::{compressed, in_two_parts};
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

#[test]
fn a_damaged_board_archive_is_refused_and_a_padded_one_is_not() {
    // Bytes that do not compress: a changed one still unpacks, only the checksum at the end knows.
    let mut seed = 1u32;
    let rootfs: Vec<u8> = std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    })
    .take(300_000)
    .collect();
    let mut header = tar::Header::new_gnu();
    header.set_size(rootfs.len() as u64);
    header.set_mode(0o644);
    let mut files = tar::Builder::new(Vec::new());
    files
        .append_data(&mut header, "flash/rootfs.img", rootfs.as_slice())
        .unwrap();
    let files = files.into_inner().unwrap();

    for ext in ["gz", "bz2", "xz"] {
        let dir = test_scratch_dir("damaged");
        let archive = dir.join(format!("board.tar.{ext}"));
        let whole = compressed(&files, ext);
        fs::write(&archive, &whole).unwrap();
        safe_unpack(open_tar_reader(&archive).unwrap(), &dir).unwrap();

        let mut padded = whole.clone();
        padded.resize(whole.len() + 512, 0);
        fs::write(&archive, padded).unwrap();
        safe_unpack(open_tar_reader(&archive).unwrap(), &dir).unwrap();

        let mut damaged = whole;
        let middle = damaged.len() / 2;
        damaged[middle] ^= 1;
        fs::write(&archive, damaged).unwrap();

        let unpacked = safe_unpack(open_tar_reader(&archive).unwrap(), &dir);

        let refused = unpacked.expect_err("a damaged archive was accepted");
        // Only an xz is ever kept in the cache, so only there the difference counts.
        let code = if ext == "xz" {
            ErrorCode::ImageDamaged
        } else {
            ErrorCode::ImageInvalid
        };
        assert_eq!(refused.code(), code, "{ext}: {refused}");
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn a_cut_archive_is_damaged_and_a_wrong_or_cancelled_one_is_not() {
    let files = tar_with(tar::EntryType::Regular, "flash/patch0.xml");
    let whole = compressed(&files, "xz");
    for (what, content, cancelled, damaged) in [
        ("cut", &whole[..whole.len() - 20], false, true),
        ("empty", &compressed(b"", "xz")[..], false, true),
        ("whole, without the loader", &whole[..], false, false),
        ("not a tar", &compressed(&[7; 5000], "xz")[..], false, false),
        ("cancelled", &whole[..], true, false),
    ] {
        let dir = test_scratch_dir("board-damage");
        let archive = dir.join("board.tar.xz");
        fs::write(&archive, content).unwrap();

        let error = extract_qdl_archive(&archive, &dir, &AtomicBool::new(cancelled)).unwrap_err();

        let extracted = extraction_dir(&dir).join("flash/rawprogram0.xml").exists();
        assert!(!(cancelled && extracted), "{what}: it went on");
        assert_eq!(
            error.code() == ErrorCode::ImageDamaged,
            damaged,
            "{what}: {error}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn an_unpacked_folder_does_not_take_the_date_of_the_archive() {
    let dir = test_scratch_dir("folder-date");
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Directory);
    header.set_size(0);
    header.set_mode(0o755);
    header.set_mtime(1_000_000_000);
    let mut files = tar::Builder::new(Vec::new());
    files
        .append_data(&mut header, "flash/", std::io::empty())
        .unwrap();

    safe_unpack(files.into_inner().unwrap().as_slice(), &dir).unwrap();

    let dated = fs::metadata(dir.join("flash")).unwrap().modified().unwrap();
    let archive_date = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    assert!(dated > archive_date + std::time::Duration::from_secs(1));
    fs::remove_dir_all(&dir).unwrap();
}
