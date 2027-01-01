// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

const PRODUCT_A: &str = "QUSB__BULK_CID:0402_SN:ABCD1234";
const PRODUCT_B: &str = "QUSB__BULK_CID:0402_SN:FFFF0000";

fn candidate(bus: &str, addr: u8, product: Option<&str>) -> EdlCandidate {
    EdlCandidate {
        path: qdl_device_path(bus, addr),
        product: product.map(str::to_string),
        obstacle: None,
    }
}

#[test]
fn device_path_keeps_bus_id_verbatim() {
    assert_eq!(qdl_device_path("1", 5), "qdl://1/5");
    assert_eq!(qdl_device_path("", 5), "qdl:///5");
    let windows_bus = "PCIROOT(0)#PCI(1400)#USBROOT(0)";
    assert_eq!(
        qdl_device_path(windows_bus, 3),
        format!("qdl://{windows_bus}/3")
    );
}

#[test]
fn product_sn_takes_tail_after_first_marker() {
    assert_eq!(product_sn(PRODUCT_A), Some("ABCD1234"));
    assert_eq!(product_sn("X_SN:A_SN:B"), Some("A_SN:B"));
    assert_eq!(product_sn("QUSB__BULK"), None);
    assert_eq!(product_sn("_SN:"), Some(""));
}

#[test]
fn single_device_with_serial_is_targeted_by_serial() {
    let c = vec![candidate("1", 5, Some(PRODUCT_A))];
    assert_eq!(
        select_edl_serial("qdl://1/5", &c).unwrap(),
        Some("ABCD1234".to_string())
    );
}

#[test]
fn single_device_without_serial_falls_back_to_first() {
    for product in [None, Some("QUSB__BULK"), Some("QUSB__BULK_SN:")] {
        let c = vec![candidate("1", 5, product)];
        assert_eq!(select_edl_serial("qdl://1/5", &c).unwrap(), None);
    }
}

#[test]
fn missing_device_is_refused() {
    let c = vec![candidate("1", 5, Some(PRODUCT_A))];
    assert_eq!(
        select_edl_serial("qdl://1/6", &c).unwrap_err().code(),
        ErrorCode::QdlDeviceNotFound
    );
    assert_eq!(
        select_edl_serial("qdl://1/5", &[]).unwrap_err().code(),
        ErrorCode::QdlDeviceNotFound
    );
}

#[test]
fn path_must_match_exactly() {
    let c = vec![candidate("1", 5, Some(PRODUCT_A))];
    for path in ["qdl://1/5 ", "QDL://1/5", "qdl://1/05", "qdl://01/5"] {
        assert!(
            select_edl_serial(path, &c).is_err(),
            "{path:?} was accepted"
        );
    }
}

#[test]
fn non_qdl_paths_are_refused() {
    let c = vec![candidate("1", 5, Some(PRODUCT_A))];
    for path in ["/dev/disk4", "devsim://edl", ""] {
        assert_eq!(
            select_edl_serial(path, &c).unwrap_err().code(),
            ErrorCode::DeviceInvalidPath
        );
    }
}

#[test]
fn two_devices_with_distinct_serials_are_targeted() {
    let c = vec![
        candidate("1", 5, Some(PRODUCT_A)),
        candidate("1", 6, Some(PRODUCT_B)),
    ];
    assert_eq!(
        select_edl_serial("qdl://1/6", &c).unwrap(),
        Some("FFFF0000".to_string())
    );
}

#[test]
fn other_device_without_product_string_is_tolerated() {
    let c = vec![candidate("1", 5, Some(PRODUCT_A)), candidate("1", 6, None)];
    assert_eq!(
        select_edl_serial("qdl://1/5", &c).unwrap(),
        Some("ABCD1234".to_string())
    );
}

#[test]
fn selected_device_without_serial_among_several_is_refused() {
    let c = vec![candidate("1", 5, None), candidate("1", 6, Some(PRODUCT_B))];
    assert_eq!(
        select_edl_serial("qdl://1/5", &c).unwrap_err().code(),
        ErrorCode::QdlMultipleDevices
    );
}

#[test]
fn other_product_string_without_marker_is_refused() {
    let c = vec![
        candidate("1", 5, Some(PRODUCT_A)),
        candidate("1", 6, Some("QUSB__BULK")),
    ];
    assert_eq!(
        select_edl_serial("qdl://1/5", &c).unwrap_err().code(),
        ErrorCode::QdlMultipleDevices
    );
}

#[test]
fn case_duplicate_serials_are_refused() {
    let c = vec![
        candidate("1", 5, Some("QUSB__BULK_SN:abcd1234")),
        candidate("1", 6, Some(PRODUCT_A)),
    ];
    assert_eq!(
        select_edl_serial("qdl://1/6", &c).unwrap_err().code(),
        ErrorCode::QdlMultipleDevices
    );
}

#[test]
fn two_devices_on_the_same_path_are_refused() {
    let c = vec![
        candidate("", 5, Some(PRODUCT_A)),
        candidate("", 5, Some(PRODUCT_B)),
    ];
    assert_eq!(
        select_edl_serial("qdl:///5", &c).unwrap_err().code(),
        ErrorCode::QdlMultipleDevices
    );
}

#[test]
fn only_the_drivers_the_usb_library_opens_are_usable() {
    for (driver, usable) in [
        (Some("WINUSB"), true),
        (Some("WinUSB"), true),
        (Some("usbccgp"), true),
        (Some("qcwdfserial"), false),
        (Some("qcusbser"), false),
        (Some("libusbK"), false),
        (Some(""), false),
        (None, false),
    ] {
        assert_eq!(is_usable_driver(driver), usable, "{driver:?}");
    }
}

#[test]
fn a_board_without_its_driver_is_refused_before_it_is_opened() {
    let mut board = candidate("1", 5, Some(PRODUCT_A));
    board.obstacle = Some(EdlObstacle::Driver);
    assert_eq!(
        select_edl_serial("qdl://1/5", &[board]).unwrap_err().code(),
        ErrorCode::QdlDriverMissing
    );
}

/// Left out of the candidates, the refused board would make the other one the only choice.
#[test]
fn a_board_without_permission_is_refused_and_the_other_is_never_opened_in_its_place() {
    let mut refused = candidate("1", 5, None);
    refused.obstacle = Some(EdlObstacle::Permission);
    let boards = [refused, candidate("1", 6, None)];
    assert_eq!(
        select_edl_serial("qdl://1/5", &boards).unwrap_err().code(),
        ErrorCode::QdlPermissionDenied
    );
    assert_eq!(
        select_edl_serial("qdl://1/6", &boards).unwrap_err().code(),
        ErrorCode::QdlMultipleDevices
    );
}

#[test]
fn another_board_without_its_driver_does_not_stop_the_selected_one() {
    let mut other = candidate("1", 6, Some(PRODUCT_B));
    other.obstacle = Some(EdlObstacle::Driver);
    assert_eq!(
        select_edl_serial("qdl://1/5", &[candidate("1", 5, Some(PRODUCT_A)), other]).unwrap(),
        Some("ABCD1234".to_string())
    );
}

const BOARD_ID: &str = r"USB\VID_05C6&PID_9008\5&111DD99C&0&12";

#[test]
fn a_board_only_windows_sees_is_shown_as_needing_a_driver_and_cannot_be_written() {
    let boards = boards_without_driver(&[BOARD_ID.to_string()], &[]);
    assert_eq!(boards.len(), 1);
    assert_eq!(boards[0].obstacle, Some(EdlObstacle::Driver));
    assert!(select_edl_serial(&boards[0].path, &[candidate("1", 5, Some(PRODUCT_A))]).is_err());
}

#[test]
fn a_board_the_usb_library_lists_is_not_shown_twice() {
    let listed = [BOARD_ID.to_lowercase()];
    assert!(boards_without_driver(&[BOARD_ID.to_string()], &listed).is_empty());
}

#[test]
fn the_list_of_windows_is_split_at_its_zeros() {
    let raw: Vec<u16> = "one\0two\0\0".encode_utf16().collect();
    assert_eq!(split_ids(&raw), ["one", "two"]);
    assert!(split_ids(&[0]).is_empty());
}

/// Needs a board plugged in: EDL_DRIVER says whether Windows has its driver, "none" or "winusb".
#[cfg(target_os = "windows")]
#[test]
#[ignore]
fn a_connected_board_is_listed_once_with_the_state_of_its_driver() {
    let boards = get_qdl_devices().unwrap();
    assert_eq!(boards.len(), 1);
    assert_eq!(
        boards[0].obstacle == Some(EdlObstacle::Driver),
        std::env::var("EDL_DRIVER").unwrap() == "none"
    );
}
