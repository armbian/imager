// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn test_get_cache_dir() {
    let cache = get_cache_dir("test-app");
    assert!(cache.to_string_lossy().contains("test-app"));
}

#[test]
fn only_a_linux_package_is_updated_by_hand() {
    for (os, appimage, updates) in [
        ("linux", false, false),
        ("linux", true, true),
        ("macos", false, true),
        ("windows", false, true),
    ] {
        assert_eq!(
            replaces_its_own_file(os, appimage),
            updates,
            "{os} {appimage}"
        );
    }
}
