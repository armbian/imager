// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::dev_scenarios::model::Scenario;
use crate::errors::ErrorCode;
use crate::qdl::EdlObstacle;
use std::collections::BTreeSet;

pub fn view(scenario: Scenario, elapsed_ms: u64) -> View {
    View {
        scenario,
        elapsed_ms,
        unplugged: BTreeSet::new(),
    }
}

pub fn fake(id: &str, size: u64) -> FakeDevice {
    FakeDevice {
        id: id.to_string(),
        size_bytes: size,
        bus_type: Some("SD".to_string()),
        is_removable: true,
        ..Default::default()
    }
}

pub fn real_disk() -> BlockDevice {
    BlockDevice {
        path: "/dev/disk4".to_string(),
        name: "disk4".to_string(),
        size: 64_021_856_256,
        size_formatted: "59.6 GB".to_string(),
        model: "Real reader".to_string(),
        is_removable: true,
        is_system: true,
        bus_type: Some("USB".to_string()),
        is_read_only: true,
    }
}

fn no_vdisk(_: &str) -> Option<u64> {
    None
}

#[test]
fn appends_fakes_and_keeps_real_devices_untouched() {
    let v = view(
        Scenario {
            devices: vec![fake("sd", 1024)],
            ..Default::default()
        },
        0,
    );
    let list = list_block_devices(&v, || Ok(vec![real_disk()]), no_vdisk).unwrap();
    assert_eq!(list.len(), 2);
    let real = &list[0];
    let expected = real_disk();
    assert_eq!(real.path, expected.path);
    assert_eq!(real.size, expected.size);
    assert_eq!(real.is_system, expected.is_system);
    assert_eq!(real.is_read_only, expected.is_read_only);
    assert_eq!(real.bus_type, expected.bus_type);
    assert_eq!(list[1].path, "devsim://sd");
    assert_eq!(list[1].model, dev::DEFAULT_MODEL);
    assert_eq!(list[1].size_formatted, format_size(1024));
}

#[test]
fn hidden_real_devices_are_not_scanned() {
    let v = view(
        Scenario {
            hide_real_devices: true,
            devices: vec![fake("sd", 1024)],
            ..Default::default()
        },
        0,
    );
    let list = list_block_devices(&v, || panic!("real scan ran"), no_vdisk).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].path, "devsim://sd");
}

#[test]
fn inactive_scenario_is_the_real_scan() {
    let v = view(Scenario::default(), 0);
    let list = list_block_devices(&v, || Ok(vec![real_disk()]), no_vdisk).unwrap();
    assert_eq!(list.len(), 1);
    let failed = AppError::new(ErrorCode::Unknown, "scan failed");
    assert_eq!(
        list_block_devices(&v, || Err(failed.clone()), no_vdisk).unwrap_err(),
        failed
    );
}

#[test]
fn hot_plug_and_unplug_change_the_list() {
    let scenario = Scenario {
        hide_real_devices: true,
        devices: vec![
            FakeDevice {
                appear_after_ms: Some(1000),
                ..fake("late", 1024)
            },
            FakeDevice {
                disappear_after_ms: Some(1000),
                ..fake("early", 1024)
            },
        ],
        ..Default::default()
    };
    let ids = |v: &View| -> Vec<String> {
        list_block_devices(v, || unreachable!(), no_vdisk)
            .unwrap()
            .into_iter()
            .map(|d| d.name)
            .collect()
    };
    assert_eq!(ids(&view(scenario.clone(), 0)), vec!["early"]);
    assert_eq!(ids(&view(scenario.clone(), 1000)), vec!["late"]);
    let mut unplugged = view(scenario, 1000);
    unplugged.unplugged.insert("late".to_string());
    assert!(ids(&unplugged).is_empty());
}

#[test]
fn vdisk_devices_need_their_file() {
    let v = view(
        Scenario {
            devices: vec![FakeDevice {
                vdisk: true,
                ..fake("v", 0)
            }],
            ..Default::default()
        },
        0,
    );
    assert!(find_block_device(&v, "v", no_vdisk).is_none());
    let (_, block) = find_block_device(&v, "v", |_| Some(4096)).unwrap();
    assert_eq!(block.size, 4096);
}

fn route(v: &View, path: &str) -> Result<Option<String>, AppError> {
    route_block(v, path, no_vdisk).map(|r| r.map(|(_, block)| block.path))
}

#[test]
fn simulated_paths_never_fall_through() {
    let empty = view(Scenario::default(), 0);
    for path in [
        "devsim://sd",
        "DEVSIM://sd",
        " devsim://sd",
        "devsim://",
        "devsim://SD",
        "devsim://sd/../x",
        "devsim://edl-q6a",
    ] {
        assert!(route(&empty, path).is_err(), "{path:?} fell through");
    }

    let v = view(
        Scenario {
            devices: vec![fake("sd", 1024)],
            edl_devices: vec![FakeEdlDevice {
                id: "edl-q6a".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        },
        0,
    );
    assert_eq!(
        route(&v, "devsim://sd").unwrap().as_deref(),
        Some("devsim://sd")
    );
    for (path, code) in [
        ("devsim://other", ErrorCode::DeviceNotFound),
        ("DEVSIM://sd", ErrorCode::DeviceInvalidPath),
    ] {
        assert_eq!(route(&v, path).unwrap_err().code(), code, "{path}");
    }
    assert!(route(&v, "devsim://edl-q6a").is_err());
    assert_eq!(route(&v, "/dev/disk4").unwrap(), None);
}

#[test]
fn absent_or_unplugged_fakes_are_not_found() {
    let scenario = Scenario {
        devices: vec![FakeDevice {
            appear_after_ms: Some(100),
            ..fake("sd", 1024)
        }],
        ..Default::default()
    };
    assert!(route(&view(scenario.clone(), 0), "devsim://sd").is_err());
    let mut gone = view(scenario, 100);
    assert!(route(&gone, "devsim://sd").is_ok());
    gone.unplugged.insert("sd".to_string());
    assert!(route(&gone, "devsim://sd").is_err());
}

#[test]
fn hidden_real_devices_refuse_real_paths() {
    let v = view(
        Scenario {
            hide_real_devices: true,
            devices: vec![fake("sd", 1024)],
            ..Default::default()
        },
        0,
    );
    for path in ["/dev/disk4", "/dev/sdb", r"\\.\PhysicalDrive1", ""] {
        let refused = route(&v, path).unwrap_err();
        assert_eq!(refused.code(), ErrorCode::DeviceInvalidPath, "{path:?}");
    }
    assert!(route(&v, "devsim://sd").is_ok());
}

#[test]
fn edl_routing_blocks_real_boards_while_faked() {
    let fake_edl = view(
        Scenario {
            edl_devices: vec![FakeEdlDevice {
                id: "edl-q6a".to_string(),
                ..Default::default()
            }],
            devices: vec![fake("sd", 1024)],
            ..Default::default()
        },
        0,
    );
    assert_eq!(
        route_edl(&fake_edl, "devsim://edl-q6a")
            .unwrap()
            .unwrap()
            .path,
        "devsim://edl-q6a"
    );
    assert_eq!(
        route_edl(&fake_edl, "devsim://edl-other")
            .unwrap_err()
            .code(),
        ErrorCode::QdlDeviceNotFound
    );
    assert!(route_edl(&fake_edl, "devsim://sd").is_err());
    assert!(route_edl(&fake_edl, "qdl://1/5").is_err());
    assert!(route_edl(&fake_edl, "DEVSIM://edl-q6a").is_err());

    let hidden = view(
        Scenario {
            hide_real_devices: true,
            ..Default::default()
        },
        0,
    );
    assert!(route_edl(&hidden, "qdl://1/5").is_err());
    assert!(route_edl(&view(Scenario::default(), 0), "qdl://1/5")
        .unwrap()
        .is_none());
    assert!(route_edl(&view(Scenario::default(), 0), "devsim://edl-q6a").is_err());
}

#[test]
fn a_fake_board_with_an_obstacle_is_refused_like_a_real_one() {
    for (obstacle, code) in [
        (EdlObstacle::Driver, ErrorCode::QdlDriverMissing),
        (EdlObstacle::Permission, ErrorCode::QdlPermissionDenied),
        (EdlObstacle::PermissionStuck, ErrorCode::QdlPermissionDenied),
    ] {
        let v = view(
            Scenario {
                edl_devices: vec![FakeEdlDevice {
                    id: "edl-q6a".to_string(),
                    obstacle: Some(obstacle),
                    ..Default::default()
                }],
                ..Default::default()
            },
            0,
        );
        assert_eq!(edl_override(&v).unwrap()[0].obstacle, Some(obstacle));
        assert_eq!(route_edl(&v, "devsim://edl-q6a").unwrap_err().code(), code);
    }
}

#[test]
fn edl_override_only_when_real_edl_is_out_of_play() {
    assert!(edl_override(&view(Scenario::default(), 0)).is_none());

    let hidden = view(
        Scenario {
            hide_real_devices: true,
            ..Default::default()
        },
        0,
    );
    assert_eq!(edl_override(&hidden).unwrap().len(), 0);

    let fake_edl = view(
        Scenario {
            edl_devices: vec![FakeEdlDevice {
                id: "edl-q6a".to_string(),
                appear_after_ms: Some(500),
                ..Default::default()
            }],
            ..Default::default()
        },
        0,
    );
    assert!(real_edl_blocked(&fake_edl));
    assert_eq!(edl_override(&fake_edl).unwrap().len(), 0);
    let later = View {
        elapsed_ms: 500,
        ..fake_edl
    };
    let devices = edl_override(&later).unwrap();
    assert_eq!(devices[0].path, "devsim://edl-q6a");
    assert_eq!(devices[0].description, dev::DEFAULT_EDL_DESCRIPTION);
}
