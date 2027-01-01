// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn a_full_disk_is_named_and_any_other_failure_to_save_is_not() {
    for (kind, tag) in [
        (ErrorKind::StorageFull, "[NO_SPACE]"),
        (ErrorKind::QuotaExceeded, "[NO_SPACE]"),
        (ErrorKind::PermissionDenied, "[IMAGE_NOT_SAVED]"),
        (ErrorKind::Other, "[IMAGE_NOT_SAVED]"),
    ] {
        let error = Error::new(kind, "why");
        let text = format!("{tag} Failed to move file: why");
        assert_eq!(not_saved("Failed to move file", &error).to_string(), text);
    }
}

#[test]
fn only_a_file_that_is_gone_is_missing() {
    for (kind, code) in [
        (ErrorKind::NotFound, ErrorCode::ImageMissing),
        (ErrorKind::PermissionDenied, ErrorCode::DecompressFailed),
        (ErrorKind::InvalidData, ErrorCode::DecompressFailed),
    ] {
        let error = Error::from(kind);
        assert_eq!(
            missing_or(ErrorCode::DecompressFailed, &error),
            code,
            "{kind:?}"
        );
    }
    // ENOENT, and ERROR_FILE_NOT_FOUND on Windows.
    let gone = Error::from_raw_os_error(2);
    assert_eq!(
        missing_or(ErrorCode::Unknown, &gone),
        ErrorCode::ImageMissing
    );
}
