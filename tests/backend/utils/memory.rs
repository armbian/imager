// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn the_memory_left_on_this_computer_is_known() {
    let memory = available_memory().unwrap();

    // Between 64 MB and 16 TB: another unit would fall outside.
    assert!((1 << 26..1 << 44).contains(&memory), "{memory}");
}

#[cfg(target_os = "linux")]
#[test]
fn the_memory_left_on_linux_is_the_estimate_of_the_kernel() {
    let meminfo = "MemTotal:        2025472 kB\nMemFree:           91234 kB\nMemAvailable:    1687552 kB\nBuffers:           12 kB\n";
    for (name, text, expected) in [
        ("a recent kernel", meminfo, Some(1_728_053_248)),
        (
            "no estimate",
            "MemTotal: 2025472 kB\nMemFree: 91234 kB\n",
            None,
        ),
        ("another unit", "MemAvailable: 1687552 MB\n", None),
        ("empty", "", None),
    ] {
        assert_eq!(mem_available(text), expected, "{name}");
    }
}
