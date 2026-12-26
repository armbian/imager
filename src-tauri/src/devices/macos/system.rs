// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Which disk the running system lives on.

pub(super) fn get_system_disk() -> Option<String> {
    let output = std::process::Command::new("diskutil")
        .args(["info", "/"])
        .output()
        .ok()?;

    let info = String::from_utf8_lossy(&output.stdout);
    for line in info.lines() {
        if line.contains("Part of Whole:") {
            return line.split(':').nth(1).map(|s| s.trim().to_string());
        }
    }
    None
}
