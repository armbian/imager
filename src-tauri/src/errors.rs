// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! The one error a command returns. What the interface does with each code is in catalog/errors.json.

use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

macro_rules! error_codes {
    ($($(#[$attribute:meta])* $code:ident $({ $($value:ident),+ })? = $name:literal,)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ErrorCode {
            $($(#[$attribute])* $code $({ $($value: u64),+ })?,)+
        }

        impl ErrorCode {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$code { .. } => $name,)+
                }
            }

            fn params(self) -> Vec<(&'static str, u64)> {
                match self {
                    $(Self::$code $({ $($value),+ })? => {
                        vec![$($((stringify!($value), $value)),+)?]
                    })+
                }
            }
        }
    };
}

error_codes! {
    AutoconfigNotArmbian = "AUTOCONFIG_NOT_ARMBIAN",
    AutoconfigUserNameInvalid = "AUTOCONFIG_USER_NAME_INVALID",
    AutoconfigUserNameTaken = "AUTOCONFIG_USER_NAME_TAKEN",
    AutoconfigUsersUnreadable = "AUTOCONFIG_USERS_UNREADABLE",
    AutoconfigExistingUser = "AUTOCONFIG_EXISTING_USER",
    AutoconfigWifiKeyInvalid = "AUTOCONFIG_WIFI_KEY_INVALID",
    AutoconfigUserNameOldImage = "AUTOCONFIG_USER_NAME_OLD_IMAGE",
    AutoconfigWifiKeyOldImage = "AUTOCONFIG_WIFI_KEY_OLD_IMAGE",
    AutoconfigNoSpace = "AUTOCONFIG_NO_SPACE",
    AutoconfigWifiSsidInvalid = "AUTOCONFIG_WIFI_SSID_INVALID",
    AutoconfigLocaleInvalid = "AUTOCONFIG_LOCALE_INVALID",
    AutoconfigUnsafeTarget = "AUTOCONFIG_UNSAFE_TARGET",
    SshKeysInvalidKey = "SSH_KEYS_INVALID_KEY",
    SshKeysNotFound = "SSH_KEYS_NOT_FOUND",
    SshKeysNone = "SSH_KEYS_NONE",
    SshKeysTooLarge = "SSH_KEYS_TOO_LARGE",
    SshKeysNetwork = "SSH_KEYS_NETWORK",
    SshKeysInvalidInput = "SSH_KEYS_INVALID_INPUT",
    AutoconfigFailed = "AUTOCONFIG_FAILED",
    QdlAutoconfigFailed = "QDL_AUTOCONFIG_FAILED",

    DeviceTooSmall { needed, available } = "DEVICE_TOO_SMALL",
    DeviceInvalidPath = "DEVICE_INVALID_PATH",
    DeviceNotFound = "DEVICE_NOT_FOUND",
    DeviceChanged = "DEVICE_CHANGED",
    DeviceReadOnly = "DEVICE_READ_ONLY",
    DeviceInUse = "DEVICE_IN_USE",
    DeviceSystemBlocked = "DEVICE_SYSTEM_BLOCKED",
    FlashBusy = "FLASH_BUSY",
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    AuthCancelled = "AUTH_CANCELLED",
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    AuthFailed = "AUTH_FAILED",
    DeviceOpenFailed = "DEVICE_OPEN_FAILED",
    DeviceNotWritable = "DEVICE_NOT_WRITABLE",
    WriteFailed { offset } = "WRITE_FAILED",

    Cancelled = "CANCELLED",
    ShaMismatch = "SHA_MISMATCH",
    ShaUnavailable = "SHA_UNAVAILABLE",
    VerifyMismatch = "VERIFY_MISMATCH",
    VerifyReadFailed = "VERIFY_READ_FAILED",
    DecompressFailed = "DECOMPRESS_FAILED",
    ImageDamaged = "IMAGE_DAMAGED",
    ImageMissing = "IMAGE_MISSING",
    ImageInvalid = "IMAGE_INVALID",
    NoSpace = "NO_SPACE",
    ImageNotSaved = "IMAGE_NOT_SAVED",
    DownloadFailed = "DOWNLOAD_FAILED",

    QdlDisconnected = "QDL_DISCONNECTED",
    QdlCancelled = "QDL_CANCELLED",
    QdlPermissionDenied = "QDL_PERMISSION_DENIED",
    QdlConnectionFailed = "QDL_CONNECTION_FAILED",
    QdlDeviceNotFound = "QDL_DEVICE_NOT_FOUND",
    QdlDriverMissing = "QDL_DRIVER_MISSING",
    QdlMultipleDevices = "QDL_MULTIPLE_DEVICES",
    QdlLoaderUnavailable = "QDL_LOADER_UNAVAILABLE",
    QdlUfsBlank = "QDL_UFS_BLANK",
    QdlError = "QDL_ERROR",

    InvalidFileName = "INVALID_FILE_NAME",
    ImageReadFailed = "IMAGE_READ_FAILED",
    CatalogUnavailable = "CATALOG_UNAVAILABLE",
    CatalogServerError = "CATALOG_SERVER_ERROR",
    LogsUploadFailed = "LOGS_UPLOAD_FAILED",
    LogsUnreadable = "LOGS_UNREADABLE",
    CacheUnreadable = "CACHE_UNREADABLE",
    ReleaseNotesUnavailable = "RELEASE_NOTES_UNAVAILABLE",
    Unknown = "UNKNOWN",
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    code: ErrorCode,
    /// English, for the logs only.
    detail: String,
}

impl AppError {
    pub fn new(code: ErrorCode, detail: impl Display) -> Self {
        Self {
            code,
            detail: detail.to_string(),
        }
    }

    pub fn code(&self) -> ErrorCode {
        self.code
    }

    pub fn context(mut self, what: &str) -> Self {
        self.detail = format!("{what}: {}", self.detail);
        self
    }
}

/// The log line of an error: its code in brackets, then the detail.
impl Display for AppError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.code == ErrorCode::Unknown {
            return f.write_str(&self.detail);
        }
        write!(f, "[{}", self.code.as_str())?;
        for (_, value) in self.code.params() {
            write!(f, ":{value}")?;
        }
        f.write_str("]")?;
        if self.detail.is_empty() {
            return Ok(());
        }
        write!(f, " {}", self.detail)
    }
}

/// An `io::Error` can carry it through a library.
impl std::error::Error for AppError {}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let params: BTreeMap<_, _> = self.code.params().into_iter().collect();
        let mut error = serializer.serialize_struct("AppError", 3)?;
        error.serialize_field("code", self.code.as_str())?;
        error.serialize_field("params", &params)?;
        error.serialize_field("detail", &self.detail)?;
        error.end()
    }
}

#[cfg(test)]
#[path = "../../tests/backend/errors.rs"]
mod tests;
