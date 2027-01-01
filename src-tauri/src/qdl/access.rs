// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! USB permission of EDL boards on Linux: udev leaves them to root, a rule gives them to the person at the computer.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::EdlObstacle;
use crate::config::edl_access as cfg;
use crate::errors::{AppError, ErrorCode};
use crate::log_info;

const RULE: &str = include_str!("../../packaging/70-armbian-imager-edl.rules");
const ASK: &str = include_str!("../../packaging/ask-edl-access.sh");
const SCRIPT: &str = include_str!("../../packaging/allow-edl-access.sh");

fn node_path(bus: u8, address: u8) -> PathBuf {
    Path::new(cfg::USB_NODES).join(format!("{bus:03}/{address:03}"))
}

/// The rule works through an ACL, which `access` follows and `faccessat` with AT_EACCESS may not.
fn is_refused(node: &Path) -> bool {
    let Ok(path) = CString::new(node.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: the path ends with a zero and outlives the call.
    if unsafe { libc::access(path.as_ptr(), libc::R_OK | libc::W_OK) } == 0 {
        return false;
    }
    matches!(
        io::Error::last_os_error().raw_os_error(),
        Some(libc::EACCES | libc::EPERM)
    )
}

fn wait_until(limit: Duration, check: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if check() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(cfg::POLL_MS));
    }
}

/// False only when installing the rule can still help: none is there, or an older one of ours.
fn is_rule_settled(own: &Path, packaged: &[&Path]) -> bool {
    if own.symlink_metadata().is_err() {
        return packaged.iter().any(|path| path.exists());
    }
    let is_file = own.symlink_metadata().is_ok_and(|meta| meta.is_file());
    let text = std::fs::read_to_string(own).unwrap_or_default();
    !(is_file && text.starts_with(cfg::RULE_MARKER) && text != RULE)
}

/// A board just plugged in has its node before its permission, so a refusal counts only when it lasts.
pub(super) fn obstacle(bus: u8, address: u8) -> Option<EdlObstacle> {
    let node = node_path(bus, address);
    let is_open = wait_until(Duration::from_millis(cfg::SETTLE_MS), || !is_refused(&node));
    if is_open {
        return None;
    }
    let packaged = cfg::PACKAGED_RULES.map(Path::new);
    Some(if is_rule_settled(Path::new(cfg::OWN_RULE), &packaged) {
        EdlObstacle::PermissionStuck
    } else {
        EdlObstacle::Permission
    })
}

/// systemd replaces `$name` in the arguments of a command, and `$$` is its way to write one `$`.
fn for_systemd(text: &str) -> String {
    text.replace('$', "$$")
}

fn not_allowed(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::QdlPermissionDenied, why)
}

/// True when the script did its work, false when the person said no or could not prove who they are.
fn read_outcome(code: Option<i32>, stderr: &str) -> Result<bool, AppError> {
    let reason = match code {
        Some(0) => return Ok(true),
        Some(cfg::NOT_AUTHORIZED | cfg::DISMISSED) => return Ok(false),
        Some(cfg::SCRIPT_FOREIGN_FILE) => format!("{} belongs to somebody else", cfg::OWN_RULE),
        Some(cfg::SCRIPT_NOT_WRITTEN) => format!("{} could not be written", cfg::OWN_RULE),
        Some(cfg::SCRIPT_NOT_LOADED) => "udev did not load the rule".to_string(),
        other => format!("the request ended with {other:?}"),
    };
    Err(not_allowed(format!("{reason}: {stderr}")))
}

pub fn allow(nodes: impl Fn() -> Result<Vec<(u8, u8)>, AppError>) -> Result<bool, AppError> {
    let is_open = || {
        nodes().is_ok_and(|all| {
            all.iter()
                .all(|(bus, address)| !is_refused(&node_path(*bus, *address)))
        })
    };
    if is_open() {
        return Ok(true);
    }
    let output = Command::new("/bin/sh")
        .args(["-c", ASK, "sh", &for_systemd(SCRIPT), &for_systemd(RULE)])
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .map_err(|e| not_allowed(e).context("the request did not start"))?;
    if !read_outcome(
        output.status.code(),
        &String::from_utf8_lossy(&output.stderr),
    )? {
        log_info!("qdl::access", "USB permission not given");
        return Ok(false);
    }
    if !wait_until(Duration::from_secs(cfg::GRANT_WAIT_SECS), is_open) {
        return Err(not_allowed(
            "the rule is installed and the board is still refused",
        ));
    }
    log_info!("qdl::access", "USB permission set up");
    Ok(true)
}

#[cfg(test)]
#[path = "../../../tests/backend/qdl/access.rs"]
mod tests;
