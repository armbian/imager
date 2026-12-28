// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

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
    assert!(gone.starts_with(TAG_OPEN_FAILED), "{gone}");
}

#[test]
fn a_refusal_says_how_it_went() {
    for (error, tag) in [
        (Error::NotAuthorizedDismissed, TAG_AUTH_CANCELLED),
        (Error::NotAuthorized, TAG_AUTH_FAILED),
        (Error::NotAuthorizedCanObtain, TAG_AUTH_FAILED),
        (Error::Failed, TAG_OPEN_FAILED),
    ] {
        assert!(open_error(&error).starts_with(tag), "{error:?}");
    }
}
