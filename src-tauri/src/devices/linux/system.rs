// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Which disks the running system lives on.

use std::process::Command;

pub(super) fn get_system_disks() -> Vec<String> {
    let mut system_disks = Vec::new();

    for mount in &["/", "/boot", "/boot/efi"] {
        if let Ok(output) = Command::new("findmnt")
            .args(["-n", "-o", "SOURCE", mount])
            .output()
        {
            let source = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !source.is_empty() {
                if let Ok(pkname_output) = Command::new("lsblk")
                    .args(["-no", "PKNAME", &source])
                    .output()
                {
                    let pkname = String::from_utf8_lossy(&pkname_output.stdout)
                        .trim()
                        .to_string();
                    if !pkname.is_empty() {
                        system_disks.push(pkname);
                    }
                }
                if let Some(name) = source.split('/').next_back() {
                    system_disks.push(name.to_string());
                }
            }
        }
    }

    system_disks.sort();
    system_disks.dedup();
    system_disks
}
