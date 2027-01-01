// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! System utilities: cache/data paths, and platform detection.

use std::path::PathBuf;

use crate::config;

/// Application cache directory. On Linux under pkexec/sudo, prefers the original user's cache.
pub fn get_cache_dir(app_name: &str) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        // When elevated, prefer the invoking user's ~/.cache over root's.
        let euid = unsafe { libc::geteuid() };
        if euid == 0 {
            if let Some(home) = get_original_user_home() {
                let cache_dir = PathBuf::from(home).join(".cache").join(app_name);
                let _ = std::fs::create_dir_all(&cache_dir);
                return cache_dir;
            }
        }
    }

    dirs::cache_dir()
        .or_else(dirs::data_local_dir)
        .or_else(|| std::env::temp_dir().parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
        .join(app_name)
}

/// Root application cache directory.
pub fn app_cache_dir() -> PathBuf {
    get_cache_dir(config::app::NAME)
}

/// Directory holding downloaded OS images.
pub fn images_dir() -> PathBuf {
    app_cache_dir().join("images")
}

/// Directory holding cached board and vendor assets.
pub fn assets_dir() -> PathBuf {
    app_cache_dir().join("assets")
}

/// Where releases up to 2.6.0 unpacked the images picked by hand. Only cleaned now.
pub fn custom_decompress_dir() -> PathBuf {
    app_cache_dir().join("custom-decompress")
}

/// Directory holding temporary files for QDL operations.
pub fn qdl_temp_dir() -> PathBuf {
    app_cache_dir().join("qdl-temp")
}

/// Directory holding the copies made for one write: unpacked, with a profile, or both.
pub fn working_copies_dir() -> PathBuf {
    app_cache_dir().join(config::autoconfig::TEMP_DIR)
}

/// Directory caching downloaded QDL firehose loaders, keyed by SoC family.
pub fn loaders_dir() -> PathBuf {
    app_cache_dir().join("loaders")
}

/// Directory holding session log files.
pub fn logs_dir() -> PathBuf {
    app_cache_dir().join("logs")
}

/// Get the original user's home directory when running as root via pkexec/sudo
#[cfg(target_os = "linux")]
fn get_original_user_home() -> Option<String> {
    use std::ffi::CStr;

    // PKEXEC_UID (set by pkexec) takes priority over SUDO_UID.
    let uid = std::env::var("PKEXEC_UID")
        .or_else(|_| std::env::var("SUDO_UID"))
        .ok()
        .and_then(|s| s.parse::<u32>().ok());

    if let Some(uid) = uid {
        unsafe {
            let pw = libc::getpwuid(uid);
            if !pw.is_null() {
                let home_ptr = (*pw).pw_dir;
                if !home_ptr.is_null() {
                    if let Ok(home) = CStr::from_ptr(home_ptr).to_str() {
                        return Some(home.to_string());
                    }
                }
            }
        }
    }

    // Fall back to resolving SUDO_USER by name.
    if let Ok(sudo_user) = std::env::var("SUDO_USER") {
        unsafe {
            let user_cstr = std::ffi::CString::new(sudo_user).ok()?;
            let pw = libc::getpwnam(user_cstr.as_ptr());
            if !pw.is_null() {
                let home_ptr = (*pw).pw_dir;
                if !home_ptr.is_null() {
                    if let Ok(home) = CStr::from_ptr(home_ptr).to_str() {
                        return Some(home.to_string());
                    }
                }
            }
        }
    }

    None
}

/// Whether the updater can replace this copy of the app; a Linux package belongs to the package manager.
pub fn updates_itself() -> bool {
    replaces_its_own_file(std::env::consts::OS, std::env::var_os("APPIMAGE").is_some())
}

fn replaces_its_own_file(os: &str, appimage: bool) -> bool {
    os != "linux" || appimage
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/system.rs"]
mod tests;
