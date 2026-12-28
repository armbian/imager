// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn test_get_cpu_cores() {
    let cores = get_cpu_cores();
    assert!(cores >= 1);
}

#[test]
fn test_get_recommended_threads() {
    let threads = get_recommended_threads();
    assert!(threads >= 1);
    assert!(threads <= get_cpu_cores());
}

#[test]
fn test_get_cache_dir() {
    let cache = get_cache_dir("test-app");
    assert!(cache.to_string_lossy().contains("test-app"));
}
