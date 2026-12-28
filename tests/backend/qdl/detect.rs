// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

const PRODUCT_A: &str = "QUSB__BULK_CID:0402_SN:ABCD1234";
const PRODUCT_B: &str = "QUSB__BULK_CID:0402_SN:FFFF0000";

fn candidate(bus: &str, addr: u8, product: Option<&str>) -> EdlCandidate {
    EdlCandidate {
        path: qdl_device_path(bus, addr),
        product: product.map(str::to_string),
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
    assert!(select_edl_serial("qdl://1/6", &c)
        .unwrap_err()
        .starts_with(TAG_QDL_DEVICE_NOT_FOUND));
    assert!(select_edl_serial("qdl://1/5", &[])
        .unwrap_err()
        .starts_with(TAG_QDL_DEVICE_NOT_FOUND));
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
        assert!(select_edl_serial(path, &c)
            .unwrap_err()
            .starts_with(TAG_INVALID_PATH));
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
    assert!(select_edl_serial("qdl://1/5", &c)
        .unwrap_err()
        .starts_with(TAG_QDL_MULTIPLE_DEVICES));
}

#[test]
fn other_product_string_without_marker_is_refused() {
    let c = vec![
        candidate("1", 5, Some(PRODUCT_A)),
        candidate("1", 6, Some("QUSB__BULK")),
    ];
    assert!(select_edl_serial("qdl://1/5", &c)
        .unwrap_err()
        .starts_with(TAG_QDL_MULTIPLE_DEVICES));
}

#[test]
fn case_duplicate_serials_are_refused() {
    let c = vec![
        candidate("1", 5, Some("QUSB__BULK_SN:abcd1234")),
        candidate("1", 6, Some(PRODUCT_A)),
    ];
    assert!(select_edl_serial("qdl://1/6", &c)
        .unwrap_err()
        .starts_with(TAG_QDL_MULTIPLE_DEVICES));
}

#[test]
fn two_devices_on_the_same_path_are_refused() {
    let c = vec![
        candidate("", 5, Some(PRODUCT_A)),
        candidate("", 5, Some(PRODUCT_B)),
    ];
    assert!(select_edl_serial("qdl:///5", &c)
        .unwrap_err()
        .starts_with(TAG_QDL_MULTIPLE_DEVICES));
}
