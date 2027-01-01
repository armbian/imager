// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::{autoconfig_rule, check_tar_for_qdl, is_live_image, AutoconfigRule, ISO9660_HEAD_LEN};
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
