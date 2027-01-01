// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use udisks2::Error;

// Every user can open it, like a `disk` group user can open a card.
const OPEN_TO_ALL: &str = "/dev/null";

#[test]
fn a_device_that_was_asked_for_is_never_opened_another_way() {
    for error in [
        Error::NotAuthorizedDismissed,
        Error::NotAuthorized,
        Error::NotAuthorizedCanObtain,
        Error::Failed,
        Error::Zbus(udisks2::zbus::Error::InterfaceNotFound),
    ] {
        let failure = UdisksFailure::Asked(open_error(&error));
        assert!(
            open_after_udisks(failure, OPEN_TO_ALL).is_err(),
            "{error:?}"
        );
    }
}

#[test]
fn without_udisks_the_kernel_decides() {
    let absent = || UdisksFailure::NotAsked("no UDisks2".into());
    assert!(open_after_udisks(absent(), OPEN_TO_ALL).is_ok());
    let gone = open_after_udisks(absent(), "/dev/no-such-disk").unwrap_err();
    assert_eq!(gone.code(), ErrorCode::DeviceOpenFailed, "{gone}");
}

#[test]
fn a_refusal_says_how_it_went() {
    for (error, code) in [
        (Error::NotAuthorizedDismissed, ErrorCode::AuthCancelled),
        (Error::NotAuthorized, ErrorCode::AuthFailed),
        (Error::NotAuthorizedCanObtain, ErrorCode::AuthFailed),
        (Error::Failed, ErrorCode::DeviceOpenFailed),
    ] {
        assert_eq!(open_error(&error).code(), code, "{error:?}");
    }
}
