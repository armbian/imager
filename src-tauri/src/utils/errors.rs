// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Which code a failure of the file system gets.

use std::io::{Error, ErrorKind};

use crate::errors::{AppError, ErrorCode};

pub fn is_disk_full(e: &Error) -> bool {
    matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}

/// An image file on this computer that could not be created, written or renamed.
pub fn not_saved(what: &str, e: &Error) -> AppError {
    let code = if is_disk_full(e) {
        ErrorCode::NoSpace
    } else {
        ErrorCode::ImageNotSaved
    };
    AppError::new(code, e).context(what)
}

/// The code of an image that did not open: `other`, unless the file is not there any more.
pub fn missing_or(other: ErrorCode, e: &Error) -> ErrorCode {
    match e.kind() {
        ErrorKind::NotFound => ErrorCode::ImageMissing,
        _ => other,
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/errors.rs"]
mod tests;
