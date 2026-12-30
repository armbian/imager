// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Machine tags on error strings; src/utils/errorUtils.ts maps them to translated messages.

use std::fmt::Display;
use std::io::{Error, ErrorKind};

pub const TAG_CANCELLED: &str = "[CANCELLED]";
pub const TAG_FLASH_BUSY: &str = "[FLASH_BUSY]";
pub const TAG_IMAGE_INVALID: &str = "[IMAGE_INVALID]";
/// What the file holds is wrong or cut short. In the cache it costs the file, so nothing else may carry it.
pub const TAG_IMAGE_DAMAGED: &str = "[IMAGE_DAMAGED]";
pub const TAG_DISK_FULL: &str = "[NO_SPACE]";
pub const TAG_IMAGE_NOT_SAVED: &str = "[IMAGE_NOT_SAVED]";

/// Prefix `detail` with a machine tag, keeping the human text for the logs.
pub fn tagged(tag: &str, detail: impl Display) -> String {
    format!("{tag} {detail}")
}

pub fn is_disk_full(e: &Error) -> bool {
    matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}

/// An image file on this computer that could not be created, written or renamed.
pub fn save_failed(what: &str, e: &Error) -> String {
    let tag = if is_disk_full(e) {
        TAG_DISK_FULL
    } else {
        TAG_IMAGE_NOT_SAVED
    };
    tagged(tag, format!("{what}: {e}"))
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/errors.rs"]
mod tests;
