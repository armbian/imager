// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn test_log_level_ordering() {
    assert!(LogLevel::Debug < LogLevel::Info);
    assert!(LogLevel::Info < LogLevel::Warn);
    assert!(LogLevel::Warn < LogLevel::Error);
}

#[test]
fn test_log_dir() {
    let log_dir = get_log_dir();
    assert!(log_dir.to_string_lossy().contains("armbian-imager"));
    assert!(log_dir.to_string_lossy().contains("logs"));
}
