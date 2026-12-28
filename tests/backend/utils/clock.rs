// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::config::log_files::{FILE_NAME_TIME, FULL_TIME, PRECISE_TIME, SHORT_TIME};
use time::macros::datetime;
use time::UtcOffset;

#[test]
fn a_time_is_written_with_every_digit_in_its_place() {
    let early = datetime!(2026-01-02 03:04:05.006_999 +1);
    for (name, format, expected) in [
        ("file name", FILE_NAME_TIME, "20260102_030405"),
        ("log line", SHORT_TIME, "03:04:05"),
        ("precise", PRECISE_TIME, "2026-01-02 03:04:05.006"),
        ("upload", FULL_TIME, "2026-01-02 03:04:05"),
    ] {
        assert_eq!(stamp(early, format), expected, "{name}");
    }
}

#[test]
fn the_time_is_the_local_one_from_another_thread_too() {
    let here = UtcOffset::current_local_offset().unwrap();
    let there = std::thread::spawn(local_now).join().unwrap();
    assert_eq!(there.offset(), here);
}
