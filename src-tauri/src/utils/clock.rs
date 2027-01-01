// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! The time on this computer, written for logs and file names.

use time::format_description::StaticFormatDescription;
use time::OffsetDateTime;

/// UTC when the system does not say its time zone: a log line never fails over its date.
pub fn local_now() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

pub fn stamp(at: OffsetDateTime, format: StaticFormatDescription) -> String {
    at.format(format).unwrap_or_default()
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/clock.rs"]
mod tests;
