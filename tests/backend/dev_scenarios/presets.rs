// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use std::collections::HashSet;

#[test]
fn every_preset_validates_and_ids_are_unique() {
    let all = presets();
    let mut ids = HashSet::new();
    for preset in &all {
        assert!(ids.insert(preset.id), "duplicate preset {}", preset.id);
        preset
            .scenario
            .validate()
            .unwrap_or_else(|e| panic!("{}: {e}", preset.id));
    }
    assert_eq!(all[0].id, "clean");
    assert!(!all[0].scenario.is_active());
}

#[test]
fn device_presets_hide_real_devices() {
    for preset in presets() {
        let s = &preset.scenario;
        if !s.devices.is_empty() || !s.edl_devices.is_empty() {
            assert!(s.hide_real_devices, "{} shows real devices", preset.id);
        }
    }
}

#[test]
fn presets_serialize_camel_case() {
    let json = serde_json::to_value(presets()).unwrap();
    assert_eq!(json[1]["scenario"]["hideRealDevices"], true);
    assert_eq!(
        json[1]["scenario"]["devices"][0]["sizeBytes"],
        PRESET_SD_32G_BYTES
    );
}
