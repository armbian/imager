// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use serde_json::json;

fn sd(id: &str) -> FakeDevice {
    FakeDevice {
        id: id.to_string(),
        size_bytes: 31_914_983_424,
        ..Default::default()
    }
}

fn edl(id: &str) -> FakeEdlDevice {
    FakeEdlDevice {
        id: id.to_string(),
        ..Default::default()
    }
}

#[test]
fn id_charset_and_length() {
    for ok in ["a", "sd-32g", "0", "edl-q6a", &"x".repeat(dev::ID_MAX_LEN)] {
        assert!(validate_id(ok).is_ok(), "{ok:?} refused");
    }
    for bad in [
        "",
        "SD",
        "sd_1",
        "sd/1",
        "../x",
        "sd 1",
        "sd.img",
        "é",
        &"x".repeat(dev::ID_MAX_LEN + 1),
    ] {
        assert!(validate_id(bad).is_err(), "{bad:?} accepted");
    }
}

#[test]
fn hot_plug_window() {
    assert!(visible_at(None, None, 0));
    assert!(!visible_at(Some(1000), None, 999));
    assert!(visible_at(Some(1000), None, 1000));
    assert!(visible_at(None, Some(500), 499));
    assert!(!visible_at(None, Some(500), 500));
    assert!(visible_at(Some(10), Some(20), 15));
    assert!(!visible_at(Some(10), Some(20), 25));
}

#[test]
fn default_scenario_is_inactive_and_valid() {
    let s = Scenario::default();
    assert!(!s.is_active());
    assert!(s.validate().is_ok());
}

#[test]
fn json_is_camel_case_and_strict() {
    let parsed: Scenario = serde_json::from_value(json!({
        "hideRealDevices": true,
        "devices": [{ "id": "sd", "sizeBytes": 1024, "busType": "SD", "appearAfterMs": 5 }],
        "flash": { "outcome": "verifyMismatch" },
        "network": { "api": "serverError", "download": "shaMismatch" }
    }))
    .unwrap();
    assert!(parsed.hide_real_devices);
    assert_eq!(parsed.devices[0].appear_after_ms, Some(5));
    assert_eq!(parsed.flash.outcome, FlashOutcome::VerifyMismatch);
    assert_eq!(parsed.flash.write_mb_per_sec, dev::DEFAULT_WRITE_MB_PER_SEC);
    assert_eq!(parsed.network.api, ApiFault::ServerError);
    assert!(parsed.validate().is_ok());

    let out = serde_json::to_value(&parsed).unwrap();
    assert_eq!(out["devices"][0]["sizeBytes"], json!(1024));
    assert_eq!(out["edlDevices"], json!([]));

    assert!(serde_json::from_value::<Scenario>(json!({ "hide_real_devices": true })).is_err());
    assert!(serde_json::from_value::<Scenario>(
        json!({ "devices": [{ "id": "a", "path": "/dev/disk0" }] })
    )
    .is_err());
    assert!(
        serde_json::from_value::<Scenario>(json!({ "flash": { "outcome": "explode" } })).is_err()
    );
}

#[test]
fn refuses_duplicate_ids_across_kinds() {
    let s = Scenario {
        devices: vec![sd("a"), sd("a")],
        ..Default::default()
    };
    assert!(s.validate().unwrap_err().contains("duplicate"));
}

#[test]
fn edl_prefix_is_reserved() {
    let block_with_prefix = Scenario {
        devices: vec![sd("edl-x")],
        ..Default::default()
    };
    assert!(block_with_prefix.validate().is_err());
    let edl_without_prefix = Scenario {
        edl_devices: vec![edl("q6a")],
        ..Default::default()
    };
    assert!(edl_without_prefix.validate().is_err());
    let ok = Scenario {
        devices: vec![sd("x")],
        edl_devices: vec![edl("edl-x")],
        ..Default::default()
    };
    assert!(ok.validate().is_ok());
}

#[test]
fn block_sizes_must_be_whole_sectors() {
    for size in [0, 1, 513] {
        let s = Scenario {
            devices: vec![FakeDevice {
                size_bytes: size,
                ..sd("a")
            }],
            ..Default::default()
        };
        assert!(s.validate().is_err(), "{size} accepted");
    }
}

#[test]
fn vdisk_size_comes_from_the_file() {
    let vdisk = FakeDevice {
        vdisk: true,
        size_bytes: 0,
        ..sd("v")
    };
    let ok = Scenario {
        devices: vec![vdisk.clone()],
        ..Default::default()
    };
    assert!(ok.validate().is_ok());
    let sized = Scenario {
        devices: vec![FakeDevice {
            size_bytes: 512,
            ..vdisk
        }],
        ..Default::default()
    };
    assert!(sized.validate().is_err());
}

#[test]
fn refuses_bad_limits() {
    let mut s = Scenario {
        devices: vec![sd("a")],
        ..Default::default()
    };
    s.flash.fail_at_percent = 100;
    assert!(s.validate().is_err());
    s.flash.fail_at_percent = 40;
    s.flash.write_mb_per_sec = 0;
    assert!(s.validate().is_err());
    s.flash.write_mb_per_sec = 1;
    s.network.download_kb_per_sec = 0;
    assert!(s.validate().is_err());
    s.network.download_kb_per_sec = 1;
    s.devices[0].bus_type = Some("Floppy".to_string());
    assert!(s.validate().is_err());
    s.devices[0].bus_type = Some("USB".to_string());
    s.devices[0].appear_after_ms = Some(5);
    s.devices[0].disappear_after_ms = Some(5);
    assert!(s.validate().is_err());
    s.devices[0].disappear_after_ms = Some(6);
    assert!(s.validate().is_ok());
    s.devices[0].model = "x\n".to_string();
    assert!(s.validate().is_err());
}

fn host(board: &str, board_name: &str) -> Scenario {
    Scenario {
        armbian_host: Some(ArmbianReleaseInfo {
            board: board.to_string(),
            board_name: board_name.to_string(),
        }),
        ..Default::default()
    }
}

#[test]
fn armbian_host_activates_the_scenario() {
    let s = host("orangepi-5", "Orange Pi 5");
    assert!(s.is_active());
    assert!(s.validate().is_ok());
    assert!(host("rock-5b", "").validate().is_ok());
}

#[test]
fn armbian_host_refuses_bad_values() {
    for (board, name) in [
        ("", "Orange Pi 5"),
        ("orange pi", "Orange Pi 5"),
        ("orangepi-5\n", "Orange Pi 5"),
        ("orangepi-5", "Orange\u{7}Pi"),
    ] {
        assert!(host(board, name).validate().is_err(), "{board:?} accepted");
    }
    let long = "x".repeat(dev::MAX_LABEL_LEN + 1);
    assert!(host(&long, "x").validate().is_err());
    assert!(host("x", &long).validate().is_err());
}

#[test]
fn armbian_host_json_matches_the_release_info_shape() {
    let parsed: Scenario = serde_json::from_value(json!({
        "armbianHost": { "board": "rock-5b", "board_name": "Radxa ROCK 5B" }
    }))
    .unwrap();
    assert_eq!(parsed, host("rock-5b", "Radxa ROCK 5B"));
    assert_eq!(
        serde_json::to_value(Scenario::default()).unwrap()["armbianHost"],
        json!(null)
    );
    assert!(serde_json::from_value::<Scenario>(
        json!({ "armbianHost": { "boardName": "Radxa ROCK 5B" } })
    )
    .is_err());
}

#[test]
fn caps_the_device_count() {
    let s = Scenario {
        devices: (0..=dev::MAX_FAKE_DEVICES)
            .map(|i| sd(&format!("d{i}")))
            .collect(),
        ..Default::default()
    };
    assert!(s.validate().is_err());
}
