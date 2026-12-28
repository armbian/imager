// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn tag_leads_and_detail_is_kept() {
    let msg = tagged(TAG_CANCELLED, "Decompression cancelled");
    assert_eq!(msg, "[CANCELLED] Decompression cancelled");
    assert!(msg.starts_with(TAG_CANCELLED));
}
