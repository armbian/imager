// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[cfg(target_os = "linux")]
const HOST_PATH: &str = "/dev/sdb";
#[cfg(target_os = "macos")]
const HOST_PATH: &str = "/dev/disk4";
#[cfg(target_os = "windows")]
const HOST_PATH: &str = r"\\.\PhysicalDrive1";

const SIZE: u64 = 31_914_983_424;

fn device(path: &str, size: u64, is_system: bool, is_read_only: bool) -> BlockDevice {
    BlockDevice {
        path: path.to_string(),
        name: "test".to_string(),
        size,
        size_formatted: String::new(),
        model: "Test".to_string(),
        is_removable: !is_system,
        is_system,
        bus_type: Some(if is_system { "NVMe" } else { "USB" }.to_string()),
        is_read_only,
    }
}

fn removable() -> Vec<BlockDevice> {
    vec![device(HOST_PATH, SIZE, false, false)]
}

#[test]
fn only_the_very_same_disk_is_unchanged() {
    let picked = device(HOST_PATH, SIZE, false, false);
    let identity = DiskIdentity::of(&picked);
    assert_eq!(identity.check_unchanged(&DiskIdentity::of(&picked)), Ok(()));

    let other = |change: fn(&mut BlockDevice)| {
        let mut now = picked.clone();
        change(&mut now);
        identity
            .check_unchanged(&DiskIdentity::of(&now))
            .unwrap_err()
    };
    for refusal in [
        other(|d| d.path.push('1')),
        other(|d| d.size -= 512),
        other(|d| d.model = "Another".into()),
        other(|d| d.is_system = true),
    ] {
        assert_eq!(refusal.code(), ErrorCode::DeviceChanged, "{refusal}");
    }
}

#[test]
fn linux_path_forms() {
    assert!(is_linux_device_path("/dev/sdb"));
    assert!(is_linux_device_path("/dev/mmcblk0"));
    assert!(is_linux_device_path("/dev/nvme0n1"));
    assert!(is_linux_device_path("/dev/sdb1"));
    assert!(!is_linux_device_path("/dev/"));
    assert!(!is_linux_device_path("/dev/../etc/passwd"));
    assert!(!is_linux_device_path("/dev/disk/by-id/usb-x"));
    assert!(!is_linux_device_path("/dev/sdb "));
    assert!(!is_linux_device_path("/dev/sdb\n"));
    assert!(!is_linux_device_path("/dev/sd\0b"));
    assert!(!is_linux_device_path("/tmp/x"));
    assert!(!is_linux_device_path(""));
}

#[test]
fn macos_path_forms() {
    assert!(is_macos_device_path("/dev/disk2"));
    assert!(is_macos_device_path("/dev/disk0"));
    assert!(!is_macos_device_path("/dev/rdisk2"));
    assert!(!is_macos_device_path("/dev/disk2s1"));
    assert!(!is_macos_device_path("/dev/disk02"));
    assert!(!is_macos_device_path("/dev/disk"));
    assert!(!is_macos_device_path("/dev/disk2 "));
    assert!(!is_macos_device_path("/dev/disk2\n"));
    assert!(!is_macos_device_path("/dev/disk\u{0}2"));
    assert!(!is_macos_device_path(""));
}

#[test]
fn windows_path_forms() {
    assert!(is_windows_device_path(r"\\.\PhysicalDrive1"));
    assert!(is_windows_device_path(r"\\.\PhysicalDrive0"));
    assert!(!is_windows_device_path(r"\\?\PhysicalDrive1"));
    assert!(!is_windows_device_path(r"\\.\physicaldrive1"));
    assert!(!is_windows_device_path(r"\\.\PhysicalDrive01"));
    assert!(!is_windows_device_path(r"\\.\PhysicalDrive"));
    assert!(!is_windows_device_path("\\\\.\\PhysicalDrive1 "));
    assert!(!is_windows_device_path("\\\\.\\PhysicalDrive1\n"));
    assert!(!is_windows_device_path("\\\\.\\PhysicalDrive\u{0}1"));
    assert!(!is_windows_device_path(""));
}

#[test]
fn accepts_detected_removable_device() {
    let target = select_flash_target(HOST_PATH, SIZE, &removable(), false).unwrap();
    assert_eq!(target.path(), HOST_PATH);
    assert_eq!(target.size(), SIZE);
}

#[test]
fn refuses_paths_that_are_not_byte_identical() {
    let devices = removable();
    for path in [
        format!("{HOST_PATH} "),
        format!("{HOST_PATH}\n"),
        format!(" {HOST_PATH}"),
        HOST_PATH.to_uppercase(),
        String::new(),
        "devsim://DevSim-1".to_string(),
        "qdl://1/5".to_string(),
        "/dev/sdb1".to_string(),
        "/dev/rdisk4".to_string(),
        "/dev/disk4s1".to_string(),
        r"\\?\PhysicalDrive1".to_string(),
        r"\\.\physicaldrive1".to_string(),
        r"\\.\PhysicalDrive01".to_string(),
        format!("{HOST_PATH}\0"),
    ] {
        assert!(
            select_flash_target(&path, SIZE, &devices, true).is_err(),
            "{path:?} was accepted"
        );
    }
}

fn refused_with(devices: &[BlockDevice], expected_size: u64, allow: bool) -> AppError {
    match select_flash_target(HOST_PATH, expected_size, devices, allow).unwrap_err() {
        TargetRefusal::Refused(error) => error,
        other => panic!("expected Refused, got {other:?}"),
    }
}

#[test]
fn refuses_undetected_device_as_not_found() {
    let refusal = select_flash_target(HOST_PATH, SIZE, &[], true).unwrap_err();
    assert!(
        matches!(&refusal, TargetRefusal::NotFound(e) if e.code() == ErrorCode::DeviceNotFound)
    );
}

#[test]
fn refuses_zero_expected_size() {
    assert_eq!(
        refused_with(&removable(), 0, true).code(),
        ErrorCode::DeviceInvalidPath
    );
}

#[test]
fn refuses_size_mismatch() {
    let error = refused_with(&removable(), SIZE - 512, true);
    assert_eq!(error, device_changed_error(HOST_PATH, SIZE - 512, SIZE));
    assert_eq!(error.code(), ErrorCode::DeviceChanged);
}

#[test]
fn refuses_read_only_even_when_system_allowed() {
    let devices = vec![device(HOST_PATH, SIZE, false, true)];
    assert_eq!(
        refused_with(&devices, SIZE, true).code(),
        ErrorCode::DeviceReadOnly
    );
}

#[test]
fn refuses_system_disk_unless_allowed() {
    let devices = vec![device(HOST_PATH, SIZE, true, false)];
    assert_eq!(
        refused_with(&devices, SIZE, false).code(),
        ErrorCode::DeviceSystemBlocked
    );
    assert!(select_flash_target(HOST_PATH, SIZE, &devices, true).is_ok());
}

#[test]
fn refuses_path_matching_several_devices() {
    let devices = vec![
        device(HOST_PATH, SIZE, false, false),
        device(HOST_PATH, SIZE, false, false),
    ];
    assert_eq!(
        refused_with(&devices, SIZE, true).code(),
        ErrorCode::DeviceInvalidPath
    );
}

#[test]
fn check_target_applies_guards_without_path_form() {
    let dev = device("devsim://sd", SIZE, false, false);
    assert!(check_target(&dev, SIZE, false).is_ok());
    assert!(check_target(&dev, 0, true).is_err());
    let ro = device("devsim://ro", SIZE, false, true);
    assert_eq!(
        check_target(&ro, SIZE, true).unwrap_err().code(),
        ErrorCode::DeviceReadOnly
    );
    let sys = device("devsim://nvme", SIZE, true, false);
    assert_eq!(
        check_target(&sys, SIZE, false).unwrap_err().code(),
        ErrorCode::DeviceSystemBlocked
    );
    assert!(check_target(&sys, SIZE, true).is_ok());
}
