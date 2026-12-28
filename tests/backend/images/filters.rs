// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;

fn api_image(format: &str) -> ApiImage {
    serde_json::from_value(serde_json::json!({
        "id": "1", "board_slug": "uefi-x86", "variant": "minimal", "distribution": "trixie",
        "release": "26.11.11", "kernel_branch": "current", "kernel_version": "7.3.11",
        "application": null, "promoted": false, "stability": "stable", "format": format,
        "storage": null,
        "download": {
            "file_url": "", "direct_url": "", "sha_url": null, "asc_url": null,
            "torrent_url": null, "size_bytes": 1, "updated_at": null
        }
    }))
    .unwrap()
}

#[test]
fn a_pc_is_offered_its_isos_but_not_the_disks_of_virtual_machines() {
    let catalog = ["iso", "qemu", "hyperv", "rootfs", "sd", "block", "qdl"];
    let offered: Vec<String> = map_images(catalog.map(api_image).to_vec())
        .into_iter()
        .map(|image| image.format)
        .collect();
    assert_eq!(offered, ["iso", "sd", "block", "qdl"]);
}
