// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! macOS authorization requests and storage.

use once_cell::sync::Lazy;
use std::sync::Mutex;

use crate::devices::FlashTarget;
use crate::flash::reject_simulated;
use crate::{log_debug, log_error, log_info};

use super::bindings::{
    AuthorizationCreate, AuthorizationExternalForm, AuthorizationFree, AuthorizationItem,
    AuthorizationMakeExternalForm, AuthorizationRef, AuthorizationRights, SafeAuthRef,
    K_AUTHORIZATION_FLAG_EXTEND_RIGHTS, K_AUTHORIZATION_FLAG_INTERACTION_ALLOWED,
    K_AUTHORIZATION_FLAG_PRE_AUTHORIZE,
};

const MODULE: &str = "flash::macos::auth";

/// Saved authorization state between request and flash
pub(crate) struct SavedAuthorization {
    pub(super) auth_ref: SafeAuthRef,
    pub(super) external_form: AuthorizationExternalForm,
    pub(super) device_path: String,
}

impl Drop for SavedAuthorization {
    fn drop(&mut self) {
        if !self.auth_ref.0.is_null() {
            unsafe { AuthorizationFree(self.auth_ref.0, 0) };
        }
    }
}

static SAVED_AUTH: Lazy<Mutex<Option<SavedAuthorization>>> = Lazy::new(|| Mutex::new(None));

pub(crate) fn claim_saved_authorization(device_path: &str) -> Option<SavedAuthorization> {
    let raw_device = raw_device_path(device_path);
    take_matching_authorization(&SAVED_AUTH, &raw_device)
}

fn take_matching_authorization(
    storage: &Mutex<Option<SavedAuthorization>>,
    raw_device: &str,
) -> Option<SavedAuthorization> {
    let mut saved = storage.lock().unwrap_or_else(|p| p.into_inner());
    if saved
        .as_ref()
        .is_some_and(|auth| auth.device_path == raw_device)
    {
        saved.take()
    } else {
        None
    }
}

pub(super) fn raw_device_path(path: &str) -> String {
    path.replace("/dev/disk", "/dev/rdisk")
}

/// Show the auth dialog up front (on Write click) so the prompt precedes the download.
pub fn request_authorization(target: &FlashTarget) -> Result<bool, String> {
    reject_simulated(target.path())?;
    let raw_device = raw_device_path(target.path());

    unsafe {
        let right_name = format!("sys.openfile.readwrite.{}", raw_device);
        let right_name_cstr = std::ffi::CString::new(right_name.clone())
            .map_err(|_| "Invalid device path: contains null byte".to_string())?;

        let mut item = AuthorizationItem {
            name: right_name_cstr.as_ptr(),
            value_length: 0,
            value: std::ptr::null_mut(),
            flags: 0,
        };

        let rights = AuthorizationRights {
            count: 1,
            items: &mut item,
        };

        let flags = K_AUTHORIZATION_FLAG_INTERACTION_ALLOWED
            | K_AUTHORIZATION_FLAG_EXTEND_RIGHTS
            | K_AUTHORIZATION_FLAG_PRE_AUTHORIZE;

        let mut auth_ref: AuthorizationRef = std::ptr::null_mut();

        log_info!(
            MODULE,
            "Requesting authorization for device: {}",
            raw_device
        );
        log_debug!(MODULE, "Right name: {}", right_name);

        let status = AuthorizationCreate(
            &rights as *const AuthorizationRights,
            std::ptr::null(),
            flags,
            &mut auth_ref,
        );

        log_debug!(MODULE, "AuthorizationCreate returned status: {}", status);

        if status != 0 {
            // Non-zero status means the user cancelled or auth failed.
            return Ok(false);
        }

        let mut external_form = AuthorizationExternalForm::default();
        let status = AuthorizationMakeExternalForm(auth_ref, &mut external_form);

        if status != 0 {
            AuthorizationFree(auth_ref, 0);
            log_error!(MODULE, "AuthorizationMakeExternalForm failed: {}", status);
            return Err(format!("Failed to create authorization: {}", status));
        }

        // Keep auth_ref alive: the saved external form is only valid while it lives.
        let replaced = SAVED_AUTH
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .replace(SavedAuthorization {
                auth_ref: SafeAuthRef(auth_ref),
                external_form,
                device_path: raw_device,
            });
        drop(replaced);

        log_info!(MODULE, "Authorization saved successfully");
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inert_grant(device_path: &str, marker: u8) -> SavedAuthorization {
        SavedAuthorization {
            auth_ref: SafeAuthRef(std::ptr::null_mut()),
            external_form: AuthorizationExternalForm {
                bytes: [marker; 32],
            },
            device_path: device_path.into(),
        }
    }

    #[test]
    fn refusing_an_attempt_leaves_later_and_other_target_grants_alone() {
        use crate::flash::{FlashSessions, SessionRefusal};
        use std::sync::Arc;

        let target = "/dev/rdisk99";
        let storage = Mutex::new(Some(inert_grant(target, 1)));
        assert!(take_matching_authorization(&storage, "/dev/rdisk98").is_none());
        let claimed = take_matching_authorization(&storage, target).unwrap();
        assert_eq!(claimed.external_form.bytes[0], 1);
        assert!(take_matching_authorization(&storage, target).is_none());

        *storage.lock().unwrap() = Some(inert_grant(target, 2));
        let sessions = Arc::new(FlashSessions::default());
        let operation_id = Some("cancelled-before-register".into());
        sessions.cancel(operation_id.clone()).unwrap();
        assert!(matches!(
            sessions.register(operation_id),
            Err(SessionRefusal::Cancelled)
        ));
        drop(claimed);
        let later = take_matching_authorization(&storage, target).unwrap();
        assert_eq!(later.external_form.bytes[0], 2);
    }
}
