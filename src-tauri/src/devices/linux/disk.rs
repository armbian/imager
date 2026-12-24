// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! What lsblk and sysfs say about one disk.

use std::fs;

use crate::devices::types::{normalize_bus_type, BlockDevice};
use crate::utils::format_size;

/// Read one lsblk entry; None for partitions, unknown devices and empty readers.
pub(super) fn read_disk(dev: &serde_json::Value, system_disks: &[String]) -> Option<BlockDevice> {
    let path = dev["name"].as_str().unwrap_or("");

    if !path.starts_with("/dev/sd")
        && !path.starts_with("/dev/hd")
        && !path.starts_with("/dev/vd")
        && !path.starts_with("/dev/nvme")
        && !path.starts_with("/dev/mmcblk")
    {
        return None;
    }

    if path.contains("boot") || path.contains("rpmb") {
        return None;
    }

    let dev_name = path.strip_prefix("/dev/").unwrap_or(path);

    // The disk backing the running root/boot mounts is always treated as system.
    let is_running_system = system_disks
        .iter()
        .any(|sys| sys.starts_with(dev_name) || dev_name.starts_with(sys));

    // lsblk JSON may encode size as a number or a string.
    let size: u64 = match &dev["size"] {
        serde_json::Value::Number(n) => n.as_u64().unwrap_or(0),
        serde_json::Value::String(s) => s.parse().unwrap_or(0),
        _ => 0,
    };
    if size == 0 {
        return None;
    }

    let model = dev["model"].as_str().unwrap_or("").trim().to_string();

    // RM is "1"/true when the device is removable.
    let is_removable = match &dev["rm"] {
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::String(s) => s == "1",
        serde_json::Value::Number(n) => n.as_u64() == Some(1),
        _ => false,
    };

    // Fallback signal for the unknown-bus case below.
    let is_hotplug = match &dev["hotplug"] {
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::String(s) => s == "1",
        serde_json::Value::Number(n) => n.as_u64() == Some(1),
        _ => false,
    };

    // Prefer the TRAN field, then infer the bus from the device path.
    let tran = dev["tran"].as_str().unwrap_or("");
    let bus_type = normalize_bus_type(tran).or_else(|| {
        if path.contains("mmcblk") {
            Some("SD".to_string())
        } else if path.contains("nvme") {
            Some("NVMe".to_string())
        } else {
            None
        }
    });

    // Internal buses are system; USB/SD stay selectable; the running OS disk always wins.
    let is_system = match bus_type.as_deref() {
        Some("USB") | Some("SD") => false,
        Some(_) => true,
        None => !(is_removable || is_hotplug),
    } || is_running_system;

    let is_read_only = is_device_read_only(dev_name);

    Some(BlockDevice {
        path: path.to_string(),
        name: dev_name.to_string(),
        size,
        size_formatted: format_size(size),
        model,
        is_removable,
        is_system,
        bus_type,
        is_read_only,
    })
}

/// Whether a device is write-protected, per /sys/block/{device}/ro.
fn is_device_read_only(device_name: &str) -> bool {
    let base_name = device_name
        .trim_start_matches("/dev/")
        .split('p')
        .next()
        .unwrap_or(device_name);

    let ro_path = format!("/sys/block/{}/ro", base_name);

    fs::read_to_string(&ro_path)
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}
