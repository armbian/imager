// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::{
    autoconfig_rule, check_tar_for_qdl, is_live_image, remove_decompressed_image, AutoconfigRule,
    ISO9660_HEAD_LEN, OUTSIDE_DECOMPRESS_DIR,
};
use std::io::Write;

#[test]
fn a_live_image_is_known_by_its_content_not_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut iso = vec![0u8; 2 * ISO9660_HEAD_LEN];
    iso[ISO9660_HEAD_LEN - 5..ISO9660_HEAD_LEN].copy_from_slice(b"CD001");
    let disk = vec![0u8; iso.len()];
    let xz = |data: &[u8]| {
        let mut out = liblzma::write::XzEncoder::new(Vec::new(), 1);
        out.write_all(data).unwrap();
        out.finish().unwrap()
    };
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&iso).unwrap();
    let mut bz2 = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    bz2.write_all(&iso).unwrap();
    let zst = zstd::encode_all(&iso[..], 1).unwrap();
    let packed = xz(&iso);

    let warned = [
        ("live.iso", iso.clone()),
        ("renamed.img", iso.clone()),
        ("live.iso-1766840000000", iso.clone()),
        ("renamed.img.xz", packed.clone()),
        ("RENAMED.IMG.XZ", packed.clone()),
        ("renamed.img.gz", gz.finish().unwrap()),
        ("renamed.img.bz2", bz2.finish().unwrap()),
        ("renamed.img.zst", zst),
        ("cut.img.xz", packed[..packed.len() / 2].to_vec()),
    ];
    let quiet = [
        ("disk.img", disk.clone()),
        ("disk.iso", disk.clone()),
        ("disk.img.xz", xz(&disk)),
        ("short.iso", iso[..ISO9660_HEAD_LEN - 1].to_vec()),
        ("empty.img", Vec::new()),
    ];
    let path = dir.path().join("missing.img");
    assert!(is_live_image(&path));
    for (expected, cases) in [(true, &warned[..]), (false, &quiet[..])] {
        for (name, content) in cases {
            let path = dir.path().join(name);
            std::fs::write(&path, content).unwrap();
            assert_eq!(is_live_image(&path), expected, "{name}");
        }
    }
}

fn decompress_fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("custom-decompress");
    std::fs::create_dir_all(&dir).unwrap();
    let outside = root.path().join("victim.img");
    std::fs::write(&outside, b"keep").unwrap();
    (root, dir, outside)
}

#[test]
fn decompressed_delete_refuses_a_parent_escape() {
    let (_root, dir, outside) = decompress_fixture();
    let escape = dir.join("..").join("victim.img");
    assert_eq!(
        remove_decompressed_image(&escape, &dir),
        Err(OUTSIDE_DECOMPRESS_DIR.to_string())
    );
    assert!(outside.exists());
}

#[test]
fn decompressed_delete_refuses_an_absolute_path_outside() {
    let (_root, dir, outside) = decompress_fixture();
    assert_eq!(
        remove_decompressed_image(&outside, &dir),
        Err(OUTSIDE_DECOMPRESS_DIR.to_string())
    );
    assert!(outside.exists());
}

#[cfg(unix)]
#[test]
fn decompressed_delete_refuses_a_symlink_out() {
    let (_root, dir, outside) = decompress_fixture();
    let link = dir.join("link.img");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert_eq!(
        remove_decompressed_image(&link, &dir),
        Err(OUTSIDE_DECOMPRESS_DIR.to_string())
    );
    assert!(outside.exists());
    assert!(link.symlink_metadata().is_ok());
}

#[test]
fn decompressed_delete_refuses_a_directory() {
    let (_root, dir, _outside) = decompress_fixture();
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    assert_eq!(
        remove_decompressed_image(&sub, &dir),
        Err(OUTSIDE_DECOMPRESS_DIR.to_string())
    );
    assert!(sub.exists());
}

#[cfg(unix)]
#[test]
fn decompressed_delete_refuses_a_file_behind_a_linked_dir() {
    let (root, dir, _outside) = decompress_fixture();
    let outside_dir = root.path().join("outside");
    std::fs::create_dir_all(&outside_dir).unwrap();
    let victim = outside_dir.join("victim.img");
    std::fs::write(&victim, b"keep").unwrap();
    std::os::unix::fs::symlink(&outside_dir, dir.join("sub")).unwrap();
    assert_eq!(
        remove_decompressed_image(&dir.join("sub/victim.img"), &dir),
        Err(OUTSIDE_DECOMPRESS_DIR.to_string())
    );
    assert!(victim.exists());
}

#[test]
fn decompressed_delete_removes_a_file_inside() {
    let (_root, dir, outside) = decompress_fixture();
    let image = dir.join("board.img");
    std::fs::write(&image, b"x").unwrap();
    assert_eq!(remove_decompressed_image(&image, &dir), Ok(true));
    assert!(!image.exists());
    assert_eq!(remove_decompressed_image(&image, &dir), Ok(false));
    assert!(outside.exists());
}

#[test]
fn custom_profiles_follow_name_format_and_board() {
    use AutoconfigRule::*;
    let armbian = "Armbian-unofficial_26.05.0-trunk_Nanopi-r76s_trixie_edge_7.0.10_minimal";
    assert_eq!(
        autoconfig_rule(&format!("{armbian}.img"), false, false),
        Allowed
    );
    assert_eq!(
        autoconfig_rule(&format!("{armbian}.img.xz"), false, false),
        Allowed
    );
    assert_eq!(
        autoconfig_rule(&format!("{armbian}.img.gz"), false, false),
        Refused
    );
    assert_eq!(
        autoconfig_rule(&format!("{armbian}.img.qcow2"), false, false),
        Refused
    );
    assert_eq!(
        autoconfig_rule(&format!("{armbian}.iso"), false, false),
        Allowed
    );
    // The marker check cannot read the root of an ISO.
    assert_eq!(autoconfig_rule("my-build.iso", false, false), Refused);
    assert_eq!(autoconfig_rule("my-build.IMG", false, false), ProbeMarker);
    assert_eq!(autoconfig_rule("my-build.img.xz", false, false), Refused);
    assert_eq!(autoconfig_rule("rootfs.tar.xz", false, false), Refused);
    assert_eq!(
        autoconfig_rule(&format!("{armbian}.tar.xz"), true, false),
        Refused
    );
    assert_eq!(autoconfig_rule("anything.tar.xz", true, true), Allowed);
    assert_eq!(autoconfig_rule("renamed.img.gz", false, true), Allowed);
}

/// Build an in-memory uncompressed tar from `(path, contents)` entries.
fn build_tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, contents) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, path, *contents).unwrap();
    }
    builder.into_inner().unwrap()
}

#[test]
fn flash_dir_only_is_not_qdl() {
    // A tar carrying a flash/ dir and a disk-sdcard.img name but neither of
    // the two required QDL files must NOT be detected as QDL.
    let tar = build_tar(&[
        ("arduino-images/flash/some-other.xml", b"<data/>"),
        ("arduino-images/disk-sdcard.img.root", b"rootfs-bytes"),
    ]);
    assert!(!check_tar_for_qdl(&tar[..]));
}

#[test]
fn both_required_files_present_is_qdl() {
    // rawprogram0.xml + prog_firehose_ddr.elf together => QDL.
    let tar = build_tar(&[
        ("arduino-images/flash/rawprogram0.xml", b"<data/>"),
        ("arduino-images/flash/prog_firehose_ddr.elf", b"\x7fELF"),
    ]);
    assert!(check_tar_for_qdl(&tar[..]));
}

#[test]
fn only_rawprogram_is_not_qdl() {
    // rawprogram0.xml alone (no firehose elf) must NOT be QDL.
    let tar = build_tar(&[("flash/rawprogram0.xml", b"<data/>")]);
    assert!(!check_tar_for_qdl(&tar[..]));
}
