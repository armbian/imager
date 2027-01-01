// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

use std::collections::BTreeSet;

use serde_json::{json, Value};
use ErrorCode::*;

const CATALOG: &str = include_str!("../../catalog/errors.json");

// The match has no other arm, so a new code does not compile until it has its sample here.
macro_rules! samples {
    ($($code:ident $({ $($value:ident: $sample:literal),+ })?,)+) => {
        fn samples() -> Vec<ErrorCode> {
            let _every_code_has_one = |code: ErrorCode| match code {
                $($code { .. } => (),)+
            };
            vec![$($code $({ $($value: $sample),+ })?),+]
        }
    };
}

samples! {
    Unknown,
    DeviceInvalidPath,
    DeviceNotFound,
    DeviceChanged,
    DeviceReadOnly,
    DeviceInUse,
    DeviceSystemBlocked,
    DeviceTooSmall { needed: 8_000_000_000, available: 4_000_000_000 },
    DeviceOpenFailed,
    DeviceNotWritable,
    FlashBusy,
    AuthCancelled,
    AuthFailed,
    WriteFailed { offset: 1_048_576 },
    VerifyMismatch,
    VerifyReadFailed,
    Cancelled,
    DownloadFailed,
    ShaMismatch,
    ShaUnavailable,
    DecompressFailed,
    ImageDamaged,
    ImageInvalid,
    ImageMissing,
    ImageReadFailed,
    ImageNotSaved,
    NoSpace,
    InvalidFileName,
    AutoconfigNotArmbian,
    AutoconfigUserNameInvalid,
    AutoconfigUserNameTaken,
    AutoconfigUsersUnreadable,
    AutoconfigExistingUser,
    AutoconfigWifiKeyInvalid,
    AutoconfigUserNameOldImage,
    AutoconfigWifiKeyOldImage,
    AutoconfigWifiSsidInvalid,
    AutoconfigLocaleInvalid,
    AutoconfigUnsafeTarget,
    AutoconfigFailed,
    QdlAutoconfigFailed,
    AutoconfigNoSpace,
    SshKeysNetwork,
    SshKeysNotFound,
    SshKeysNone,
    SshKeysInvalidKey,
    SshKeysTooLarge,
    SshKeysInvalidInput,
    QdlDisconnected,
    QdlDeviceNotFound,
    QdlConnectionFailed,
    QdlDriverMissing,
    QdlPermissionDenied,
    QdlUfsBlank,
    QdlError,
    QdlMultipleDevices,
    QdlLoaderUnavailable,
    QdlCancelled,
    CatalogUnavailable,
    CatalogServerError,
    LogsUploadFailed,
    LogsUnreadable,
    CacheUnreadable,
    ReleaseNotesUnavailable,
}

#[test]
fn rust_and_the_catalog_know_the_same_codes_and_values() {
    let catalog: serde_json::Map<String, Value> = serde_json::from_str(CATALOG).unwrap();
    let expected: BTreeSet<(String, Vec<String>)> = catalog
        .into_iter()
        .filter(|(_, entry)| entry["raisedBy"] != "interface")
        .map(|(name, entry)| {
            let params = entry["params"].as_array().cloned().unwrap_or_default();
            let params = params.iter().map(|p| p.as_str().unwrap().to_string());
            (name, params.collect())
        })
        .collect();

    let ours: BTreeSet<(String, Vec<String>)> = samples()
        .into_iter()
        .map(|code| {
            let params = code.params().into_iter().map(|(name, _)| name.to_string());
            (code.as_str().to_string(), params.collect())
        })
        .collect();

    assert_eq!(ours, expected);
}

#[test]
fn the_printed_text_has_the_code_first_and_an_unknown_error_has_none() {
    for (code, text) in [
        (
            WriteFailed { offset: 1_048_576 },
            "[WRITE_FAILED:1048576] why",
        ),
        (
            DeviceTooSmall {
                needed: 8,
                available: 4,
            },
            "[DEVICE_TOO_SMALL:8:4] why",
        ),
        (NoSpace, "[NO_SPACE] why"),
        (Unknown, "why"),
    ] {
        assert_eq!(AppError::new(code, "why").to_string(), text);
    }
    assert_eq!(
        AppError::new(SshKeysNone, "").to_string(),
        "[SSH_KEYS_NONE]"
    );
}

#[test]
fn the_interface_gets_the_code_its_values_and_the_detail() {
    for (error, expected) in [
        (
            AppError::new(WriteFailed { offset: 1_048_576 }, "Input/output error"),
            json!({ "code": "WRITE_FAILED", "params": { "offset": 1_048_576 }, "detail": "Input/output error" }),
        ),
        (
            AppError::new(
                DeviceTooSmall {
                    needed: 8,
                    available: 4,
                },
                "too small",
            ),
            json!({ "code": "DEVICE_TOO_SMALL", "params": { "needed": 8, "available": 4 }, "detail": "too small" }),
        ),
        (
            AppError::new(Unknown, "why"),
            json!({ "code": "UNKNOWN", "params": {}, "detail": "why" }),
        ),
    ] {
        assert_eq!(serde_json::to_value(error).unwrap(), expected);
    }
}

#[test]
fn context_changes_the_words_and_never_the_code() {
    let error = AppError::new(LogsUnreadable, "denied").context("Failed to open log file");
    assert_eq!(
        error,
        AppError::new(LogsUnreadable, "Failed to open log file: denied")
    );
}
