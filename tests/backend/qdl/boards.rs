// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn finds_board_by_slug_substring() {
    let b = find("radxa-dragon-q6a").expect("dragon-q6a is registered");
    assert_eq!(b.soc, "QCS6490");
    assert!(b.provision_rel.is_some());
    assert!(find("orangepi-5").is_none());
    assert!(find("arduino-uno-q")
        .expect("registered")
        .provision_rel
        .is_none());
}

// Its boot firmware is on the same UFS module, so a blank one must not be provisioned.
#[test]
fn airbox_q900_is_never_provisioned() {
    let board = find("radxa-airbox-q900").expect("registered");
    assert!(board.provision_rel.is_none());
}

#[test]
fn published_ufs_names_give_their_board() {
    for (name, slug) in [
        (
            "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.img.xz",
            "radxa-dragon-q6a",
        ),
        (
            "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11_gnome-ufs_desktop.img",
            "radxa-dragon-q6a",
        ),
        (
            "Armbian_26.11.3_Radxa-dragon-q8b_resolute_vendor_7.0.11-ufs_minimal.img",
            "radxa-dragon-q8b",
        ),
        (
            "Armbian-unofficial_27.02.0-trunk_Radxa-airbox-q900_trixie_current_7.3.11-ufs_minimal.img",
            "radxa-airbox-q900",
        ),
    ] {
        assert_eq!(ufs_build_slug(name).as_deref(), Some(slug), "{name}");
    }
}

#[test]
fn sd_builds_and_other_names_give_no_ufs_board() {
    for name in [
        "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11_gnome_desktop.img",
        "ubuntu-24.04-ufs.img",
        "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.qdl.tar.xz",
        "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.tar.xz",
        "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.tar",
    ] {
        assert!(ufs_build_slug(name).is_none(), "{name}");
    }
}

#[test]
fn ufs_marker_in_kernel_or_variant_is_a_ufs_build() {
    for name in [
        "Armbian_26.8.1_Radxa-dragon-q6a_resolute_current_6.18.2-ufs_minimal.img",
        "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2-ufs_minimal.img",
        "Armbian_26.8.1_Radxa-dragon-q6a_resolute_current_6.18.2_gnome-ufs_desktop.img",
        "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2_cinnamon-ufs_desktop.img",
        "Armbian_26.02.0_Arduino-uno-q_trixie_edge_6.19.4_minimal-ufs.img",
    ] {
        assert!(is_ufs_build_filename(name), "{name}");
    }
}

#[test]
fn non_ufs_builds_are_not_ufs_builds() {
    for name in [
        "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2-kali.img",
        "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2-omv_minimal.img",
        "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2_gnome_desktop.img",
        "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2_minimal.img",
        "ubuntu-24.04-ufs.img",
    ] {
        assert!(!is_ufs_build_filename(name), "{name}");
    }
}
