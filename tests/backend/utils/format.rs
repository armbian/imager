// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn test_format_size() {
    assert_eq!(format_size(0), "0 B");
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(1024), "1 KB");
    assert_eq!(format_size(1536), "2 KB");
    assert_eq!(format_size(1048576), "1 MB");
    assert_eq!(format_size(1073741824), "1.0 GB");
    assert_eq!(format_size(1610612736), "1.5 GB");
}

#[test]
fn test_normalize_slug() {
    assert_eq!(normalize_slug("Orange-Pi-5"), "orange-pi-5");
    assert_eq!(normalize_slug("rock__pi__4"), "rock-pi-4");
    assert_eq!(normalize_slug("Banana PI M5"), "banana-pi-m5");
}

#[test]
fn test_bytes_to_mb() {
    assert!((bytes_to_mb(0) - 0.0).abs() < f64::EPSILON);
    assert!((bytes_to_mb(1048576) - 1.0).abs() < f64::EPSILON);
    assert!((bytes_to_mb(10485760) - 10.0).abs() < f64::EPSILON);
}

#[test]
fn test_bytes_to_gb() {
    assert!((bytes_to_gb(0) - 0.0).abs() < f64::EPSILON);
    assert!((bytes_to_gb(1073741824) - 1.0).abs() < f64::EPSILON);
    assert!((bytes_to_gb(2147483648) - 2.0).abs() < f64::EPSILON);
}

#[test]
fn test_parse_armbian_filename_standard() {
    let info =
        parse_armbian_filename("Armbian_25.02.0_Nanopi-m5_bookworm_current_6.12.8_gnome.img.xz")
            .unwrap();
    assert_eq!(info.board_slug, "nanopi-m5");
    assert_eq!(info.version.as_deref(), Some("25.02.0"));
    assert_eq!(info.distro.as_deref(), Some("bookworm"));
    assert_eq!(info.branch.as_deref(), Some("current"));
    assert_eq!(info.kernel.as_deref(), Some("6.12.8"));
    assert_eq!(info.desktop.as_deref(), Some("gnome"));
}

#[test]
fn test_parse_armbian_filename_community() {
    let info = parse_armbian_filename(
        "Armbian_community_26.2.0-trunk.493_Youyeetoo-r1-v3_trixie_edge_6.19.3_minimal.img",
    )
    .unwrap();
    assert_eq!(info.board_slug, "youyeetoo-r1-v3");
    assert_eq!(info.version.as_deref(), Some("26.2.0-trunk.493"));
    assert_eq!(info.distro.as_deref(), Some("trixie"));
    assert_eq!(info.branch.as_deref(), Some("edge"));
    assert_eq!(info.kernel.as_deref(), Some("6.19.3"));
    assert_eq!(info.desktop.as_deref(), Some("minimal"));
}

#[test]
fn test_parse_armbian_filename_unofficial() {
    let info = parse_armbian_filename(
        "Armbian-unofficial_26.02.0-trunk_Cix-acpi_trixie_edge_6.19.4_minimal.img.xz",
    )
    .unwrap();
    assert_eq!(info.board_slug, "cix-acpi");
    assert_eq!(info.version.as_deref(), Some("26.02.0-trunk"));
    assert_eq!(info.distro.as_deref(), Some("trixie"));
    assert_eq!(info.branch.as_deref(), Some("edge"));
}

#[test]
fn test_parse_armbian_filename_minimal_no_desktop() {
    let info =
        parse_armbian_filename("Armbian_26.2.1_Nanopim4v2_trixie_current_6.18.8_minimal.img")
            .unwrap();
    assert_eq!(info.board_slug, "nanopim4v2");
    assert_eq!(info.desktop.as_deref(), Some("minimal"));
}

#[test]
fn test_parse_armbian_filename_iso() {
    let info = parse_armbian_filename(
        "Armbian_27.02.0-trunk_Uefi-x86_resolute_edge_7.3.8_gnome-crypt_desktop.iso",
    )
    .unwrap();
    assert_eq!(info.board_slug, "uefi-x86");
    assert_eq!(info.desktop.as_deref(), Some("gnome-crypt_desktop"));
}

#[test]
fn test_parse_armbian_filename_not_armbian() {
    assert!(parse_armbian_filename("ubuntu-24.04-desktop.img.xz").is_none());
}

#[test]
fn test_parse_armbian_filename_too_short() {
    assert!(parse_armbian_filename("Armbian_25.02.0.img").is_none());
}
