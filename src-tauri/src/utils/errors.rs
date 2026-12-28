// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Machine tags on error strings; src/utils/errorUtils.ts maps them to translated messages.

use std::fmt::Display;

pub const TAG_CANCELLED: &str = "[CANCELLED]";
pub const TAG_FLASH_BUSY: &str = "[FLASH_BUSY]";
pub const TAG_IMAGE_INVALID: &str = "[IMAGE_INVALID]";

/// Prefix `detail` with a machine tag, keeping the human text for the logs.
pub fn tagged(tag: &str, detail: impl Display) -> String {
    format!("{tag} {detail}")
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/errors.rs"]
mod tests;
