// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn maps_known_socs_case_insensitively() {
    assert_eq!(family_for_soc("QCS6490"), Some("Kodiak"));
    assert_eq!(family_for_soc("qcm6490"), Some("Kodiak"));
    assert_eq!(family_for_soc("Qualcomm QCS6490"), Some("Kodiak"));
    assert_eq!(family_for_soc("QRB2210"), Some("Agatti"));
    assert_eq!(family_for_soc("QCS9075"), Some("Lemans"));
    assert_eq!(family_for_soc("rk3588"), None);
    assert_eq!(family_for_soc(""), None);
}
