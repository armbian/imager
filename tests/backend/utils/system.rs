// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn test_get_cache_dir() {
    let cache = get_cache_dir("test-app");
    assert!(cache.to_string_lossy().contains("test-app"));
}
