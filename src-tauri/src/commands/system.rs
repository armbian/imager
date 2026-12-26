// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Platform-specific system utilities: opening URLs, locale and Armbian detection.

use crate::{log_debug, log_info, log_warn};
use serde::{Deserialize, Serialize};
use sys_locale::get_locale;

const MODULE: &str = "commands::system";

/// Shared HTTP client for connectivity checks (5s timeout)
static CONNECTIVITY_CLIENT: once_cell::sync::Lazy<reqwest::Client> =
    once_cell::sync::Lazy::new(|| {
        crate::utils::build_client(std::time::Duration::from_secs(5))
            .expect("Failed to build connectivity HTTP client")
    });

/// Log a message from the frontend (INFO level)
#[tauri::command]
pub fn log_from_frontend(module: String, message: String) {
    log_info!(&format!("frontend::{}", module), "{}", message);
}

/// Log a warning message from the frontend (WARN level)
#[tauri::command]
pub fn log_warn_from_frontend(module: String, message: String) {
    log_warn!(&format!("frontend::{}", module), "{}", message);
}

/// Log a debug message from the frontend (DEBUG level - only shown in developer mode)
#[tauri::command]
pub fn log_debug_from_frontend(module: String, message: String) {
    log_debug!(&format!("frontend::{}", module), "{}", message);
}

/// System locale (e.g. "en-US") used to initialize i18n.
#[tauri::command]
pub fn get_system_locale() -> String {
    let locale = get_locale().unwrap_or_else(|| "en-US".to_string());
    log_debug!(MODULE, "Detected system locale: {}", locale);
    locale
}

/// Some links come from the network: only web pages may leave the app, never a file or another program.
fn web_address(url: &str) -> Result<String, String> {
    match url::Url::parse(url) {
        Ok(parsed) if crate::config::urls::WEB_SCHEMES.contains(&parsed.scheme()) => {
            Ok(parsed.into())
        }
        _ => Err("Refused to open a link that is not a web page".to_string()),
    }
}

/// Open a web page in the default browser; on Linux running as root, opens as the original user.
#[tauri::command(async)]
pub fn open_url(url: String) -> Result<(), String> {
    let url = web_address(&url).inspect_err(|e| log_warn!(MODULE, "{}: {:?}", e, url))?;
    log_info!(MODULE, "Opening URL: {}", url);

    #[cfg(target_os = "linux")]
    {
        open_url_linux(&url)
    }

    #[cfg(target_os = "macos")]
    {
        open_url_macos(&url)
    }

    #[cfg(target_os = "windows")]
    {
        open_url_windows(&url)
    }
}

#[cfg(target_os = "linux")]
fn open_url_linux(url: &str) -> Result<(), String> {
    use std::process::Command;

    let euid = unsafe { libc::geteuid() };

    if euid == 0 {
        // root can't reach the user's session bus, so open xdg-open as the original user.
        log_info!(
            MODULE,
            "Running as root, attempting to open URL as original user"
        );

        let target_uid = std::env::var("PKEXEC_UID")
            .or_else(|_| std::env::var("SUDO_UID"))
            .ok()
            .and_then(|uid_str| uid_str.parse::<u32>().ok());

        if let Some(uid) = target_uid {
            let username = get_username_from_uid(uid);

            if let Some(username) = username {
                log_info!(MODULE, "Opening URL as user: {} (uid: {})", username, uid);

                // Forward the env vars xdg-open needs to reach the user's D-Bus and display.
                let mut env_args = vec!["env".to_string()];

                for var in &[
                    "DBUS_SESSION_BUS_ADDRESS",
                    "XDG_RUNTIME_DIR",
                    "DISPLAY",
                    "WAYLAND_DISPLAY",
                    "XAUTHORITY",
                ] {
                    if let Ok(value) = std::env::var(var) {
                        env_args.push(format!("{}={}", var, value));
                    }
                }

                env_args.push("xdg-open".to_string());
                env_args.push(url.to_string());

                // runuser preserves the environment better than pkexec, so try it first.
                let result = Command::new("runuser")
                    .args(["-u", &username, "--"])
                    .args(&env_args)
                    .spawn();

                match result {
                    Ok(_) => {
                        log_info!(MODULE, "Successfully launched runuser xdg-open");
                        return Ok(());
                    }
                    Err(e) => {
                        log_info!(MODULE, "runuser failed: {}, trying pkexec", e);

                        let result = Command::new("pkexec")
                            .args(["--user", &username, "xdg-open", url])
                            .spawn();

                        match result {
                            Ok(_) => {
                                log_info!(MODULE, "Successfully launched pkexec xdg-open");
                                return Ok(());
                            }
                            Err(e) => {
                                log_info!(MODULE, "pkexec also failed: {}", e);
                            }
                        }
                    }
                }
            }
        }

        log_info!(
            MODULE,
            "Could not determine original user, trying xdg-open directly"
        );
    }

    // Not root, or the as-user attempts above fell through.
    Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|e| format!("Failed to open URL: {}", e))?;

    Ok(())
}

#[cfg(target_os = "linux")]
fn get_username_from_uid(uid: u32) -> Option<String> {
    use std::ffi::CStr;

    unsafe {
        let pw = libc::getpwuid(uid);
        if pw.is_null() {
            return None;
        }

        let name_ptr = (*pw).pw_name;
        if name_ptr.is_null() {
            return None;
        }

        CStr::from_ptr(name_ptr)
            .to_str()
            .ok()
            .map(|s| s.to_string())
    }
}

#[cfg(target_os = "macos")]
fn open_url_macos(url: &str) -> Result<(), String> {
    use std::process::Command;

    Command::new("open")
        .arg(url)
        .spawn()
        .map_err(|e| format!("Failed to open URL: {}", e))?;

    Ok(())
}

// Never through cmd: it does not pass a link on as it is.
#[cfg(target_os = "windows")]
fn open_url_windows(url: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    const LAST_ERROR_CODE: isize = 32;

    let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // ShellExecuteW wants a single-threaded apartment, and a shared worker may already have another kind.
    let code = std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let code = ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as isize;
        if com >= 0 {
            CoUninitialize();
        }
        code
    })
    .join()
    .map_err(|_| "Failed to open URL".to_string())?;

    if code > LAST_ERROR_CODE {
        Ok(())
    } else {
        Err(format!("Failed to open URL: ShellExecuteW returned {code}"))
    }
}

/// Check reachability of the Armbian API health endpoint (5s timeout)
#[tauri::command]
pub async fn check_connectivity() -> bool {
    #[cfg(debug_assertions)]
    if let Some(online) = super::dev_scenarios::connectivity_override() {
        return online;
    }
    match CONNECTIVITY_CLIENT
        .get(crate::config::urls::health())
        .send()
        .await
    {
        Ok(response) => {
            let online = response.status().is_success() || response.status().is_redirection();
            log_debug!(
                MODULE,
                "Connectivity check: {} (status: {})",
                if online { "online" } else { "offline" },
                response.status()
            );
            online
        }
        Err(e) => {
            log_debug!(MODULE, "Connectivity check: offline ({})", e);
            false
        }
    }
}

// Armbian System Detection

/// Board identification read from /etc/armbian-release
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmbianReleaseInfo {
    pub board: String,
    pub board_name: String,
}

/// Parse /etc/armbian-release (Linux only); None when absent or unreadable
#[tauri::command]
pub fn get_armbian_release() -> Option<ArmbianReleaseInfo> {
    #[cfg(debug_assertions)]
    if let Some(info) = super::dev_scenarios::armbian_release_override() {
        return Some(info);
    }

    #[cfg(target_os = "linux")]
    {
        use std::fs;

        let path = "/etc/armbian-release";

        if !std::path::Path::new(path).exists() {
            log_debug!(MODULE, "{} not found - not running on Armbian", path);
            return None;
        }

        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                log_warn!(MODULE, "Failed to read {}: {}", path, e);
                return None;
            }
        };

        let mut board = String::new();
        let mut board_name = String::new();

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let value = value.trim().trim_matches('"').trim_matches('\'');

                match key {
                    "BOARD" => board = value.to_string(),
                    "BOARD_NAME" => board_name = value.to_string(),
                    _ => {}
                }
            }
        }

        if board.is_empty() {
            log_warn!(MODULE, "Invalid {}: missing BOARD field", path);
            return None;
        }

        log_info!(
            MODULE,
            "Detected Armbian system: {} ({})",
            board_name,
            board
        );

        Some(ArmbianReleaseInfo { board, board_name })
    }

    #[cfg(not(target_os = "linux"))]
    {
        log_info!(MODULE, "Armbian detection is Linux-only");
        None
    }
}

#[cfg(test)]
mod tests {
    use super::web_address;

    #[test]
    fn web_pages_are_opened() {
        for url in [
            "https://www.armbian.com/donate",
            "http://tomato.cat/",
            "HTTPS://docs.armbian.com/",
            "https://github.com/armbian/imager/releases?q=1&expanded=true",
        ] {
            assert!(web_address(url).is_ok(), "{url}");
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for url in [
            "",
            "about:blank",
            "superkali.me",
            "calc.exe",
            "C:\\Windows\\System32\\calc.exe",
            "\\\\server\\share\\setup.exe",
            "file:///Applications/Calculator.app",
            "ms-settings:",
            "javascript:alert(1)",
            "-a Calculator",
            "https://",
        ] {
            assert!(web_address(url).is_err(), "{url}");
        }
    }

    #[test]
    fn quotes_and_line_breaks_do_not_reach_the_system() {
        let opened = web_address("https://armbian.com/\"\n x").unwrap();
        assert_eq!(opened, "https://armbian.com/%22%20x");
    }
}
