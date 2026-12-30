// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn tag_leads_and_detail_is_kept() {
    let msg = tagged(TAG_CANCELLED, "Decompression cancelled");
    assert_eq!(msg, "[CANCELLED] Decompression cancelled");
    assert!(msg.starts_with(TAG_CANCELLED));
}

#[test]
fn a_full_disk_is_named_and_any_other_failure_to_save_is_not() {
    for (kind, tag) in [
        (ErrorKind::StorageFull, "[NO_SPACE]"),
        (ErrorKind::QuotaExceeded, "[NO_SPACE]"),
        (ErrorKind::PermissionDenied, "[IMAGE_NOT_SAVED]"),
        (ErrorKind::Other, "[IMAGE_NOT_SAVED]"),
    ] {
        let text = save_failed("Failed to move file", &Error::new(kind, "why"));
        assert_eq!(text, format!("{tag} Failed to move file: why"));
    }
}
