// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! macOS-specific flash implementation: Security.framework AuthorizationCreate + authopen `-extauth`
//! for privilege escalation when writing to block devices.

mod authorization;
mod bindings;
mod writer;

pub use authorization::request_authorization;
pub(crate) use authorization::{claim_saved_authorization, SavedAuthorization};
pub(crate) use writer::flash_image;
#[cfg(debug_assertions)]
pub(crate) use writer::flash_to_vdisk;
