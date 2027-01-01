// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn asset_path_keeps_real_slugs_inside_their_folder() {
    let base = Path::new("assets");
    for slug in [
        "radxa-dragon-q6a",
        "arduino-uno-q",
        "rock-5b",
        "orangepi5-plus",
    ] {
        assert_eq!(
            asset_path(base, "boards", slug),
            Some(base.join("boards").join(format!("{slug}.png")))
        );
    }
}

#[test]
fn asset_path_refuses_keys_that_escape_or_name_a_device() {
    let base = Path::new("assets");
    for key in ["C:x", "CON", "nul", "../x", "a/b", "..\\x", "x\0"] {
        assert_eq!(asset_path(base, "boards", key), None, "{key:?}");
    }
    assert_eq!(asset_path(base, "..", "rock-5b"), None);
    assert_eq!(asset_path(base, "C:", "rock-5b"), None);
}
