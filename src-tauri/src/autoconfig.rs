// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Armbian first-boot autoconfig: render a preset (mirrors client-side AutoconfigConfig) and inject it.
//! First login reads it once, see https://docs.armbian.com/User-Guide_Autoconfig/.

use std::collections::HashSet;
use std::future::Future;
use std::io::ErrorKind;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use armbian_write_conf::{
    bare_ext4_has_regular_file, boot_partition_has_file, read_bare_ext4_file_capped,
    read_rootfs_file_capped, rootfs_has_regular_file, verify_boot_partition_layout,
    verify_image_ext4_layout, write_entries_into_bare_ext4_image, write_entries_into_image,
    write_file_into_boot_partition, Entry, WriteConfError, WriteEntriesReport,
};
use serde::Deserialize;

use crate::config;
use crate::config::autoconfig as cfg;
use crate::flash::FlashState;
use crate::utils::{leftover_is_stale, sweep_dir, tagged, unique_suffix};
use crate::{log_error, log_info, log_warn};

/// A profile was requested for a custom image without Armbian's first-login script (twin in errorUtils.ts).
pub const TAG_NOT_ARMBIAN: &str = "[AUTOCONFIG_NOT_ARMBIAN]";
/// The profile could not be prepared for a reason no other tag names (twin in errorUtils.ts).
pub const TAG_FAILED: &str = "[AUTOCONFIG_FAILED]";
/// The profile's user name breaks the rule of `preset_user_name` (twin in errorUtils.ts).
pub const TAG_USER_NAME_INVALID: &str = "[AUTOCONFIG_USER_NAME_INVALID]";
/// The profile's user name already exists as a user or group in the image (twin in errorUtils.ts).
pub const TAG_USER_NAME_TAKEN: &str = "[AUTOCONFIG_USER_NAME_TAKEN]";
/// The image's /etc/passwd or /etc/group is missing, unreadable or malformed.
pub const TAG_USERS_UNREADABLE: &str = "[AUTOCONFIG_USERS_UNREADABLE]";
pub const TAG_EXISTING_USER: &str = "[AUTOCONFIG_EXISTING_USER]";
pub const TAG_WIFI_KEY_INVALID: &str = "[AUTOCONFIG_WIFI_KEY_INVALID]";
/// The image's own first-login script is older and refuses this name or key (twins in errorUtils.ts).
pub const TAG_USER_NAME_OLD_IMAGE: &str = "[AUTOCONFIG_USER_NAME_OLD_IMAGE]";
pub const TAG_WIFI_KEY_OLD_IMAGE: &str = "[AUTOCONFIG_WIFI_KEY_OLD_IMAGE]";
/// This computer's disk filled up during the preparation (twin in errorUtils.ts).
pub const TAG_NO_SPACE: &str = "[AUTOCONFIG_NO_SPACE]";
pub const TAG_WIFI_SSID_INVALID: &str = "[AUTOCONFIG_WIFI_SSID_INVALID]";
pub const TAG_LOCALE_INVALID: &str = "[AUTOCONFIG_LOCALE_INVALID]";
/// A path the profile writes is a link or has the wrong type in the image (twin in errorUtils.ts).
pub const TAG_UNSAFE_TARGET: &str = "[AUTOCONFIG_UNSAFE_TARGET]";

const MODULE: &str = "autoconfig";

/// Login shell choices offered for the first user.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserShell {
    Bash,
    Zsh,
}

impl UserShell {
    /// Value written to PRESET_USER_SHELL.
    fn as_str(&self) -> &'static str {
        match self {
            UserShell::Bash => "bash",
            UserShell::Zsh => "zsh",
        }
    }
}

/// First-boot autoconfig model. All fields optional; only set/non-empty fields
/// are emitted into the preset. Mirrors the TS `AutoconfigConfig` type.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoconfigConfig {
    pub apply_network: Option<bool>,
    pub ethernet_enabled: Option<bool>,
    pub wifi_enabled: Option<bool>,
    pub wifi_ssid: Option<String>,
    pub wifi_key: Option<String>,
    pub wifi_country_code: Option<String>,
    pub use_static_ip: Option<bool>,
    pub static_ip: Option<String>,
    pub static_mask: Option<String>,
    pub static_gateway: Option<String>,
    pub static_dns: Option<String>,

    pub locale: Option<String>,
    pub timezone: Option<String>,
    pub lang_based_on_location: Option<bool>,

    pub root_password: Option<String>,
    pub root_key_url: Option<String>,

    pub user_name: Option<String>,
    pub user_password: Option<String>,
    pub user_key_url: Option<String>,
    pub user_shell: Option<UserShell>,
    pub user_real_name: Option<String>,

    pub remote_config_url: Option<String>,

    /// Offer the first-boot installer: copy the system to an internal drive (INSTALL_CLONE_SUPPORTED).
    pub install_clone: Option<bool>,
}

fn is_set(value: &Option<String>) -> bool {
    value.as_deref().is_some_and(|v| !v.is_empty())
}

// Passwords, the Wi-Fi key and key/config URLs must never reach a log: only show which fields are set.
impl std::fmt::Debug for AutoconfigConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutoconfigConfig")
            .field("wifi_key_set", &is_set(&self.wifi_key))
            .field("root_password_set", &is_set(&self.root_password))
            .field("user_password_set", &is_set(&self.user_password))
            .field("root_key_url_set", &is_set(&self.root_key_url))
            .field("user_key_url_set", &is_set(&self.user_key_url))
            .field("remote_config_url_set", &is_set(&self.remote_config_url))
            .finish_non_exhaustive()
    }
}

/// Region of the flashing computer: a locale glibc has, and the IANA time zone when it can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRegion {
    pub locale: String,
    pub timezone: Option<String>,
}

impl HostRegion {
    pub fn detect() -> Self {
        Self::from_raw(
            sys_locale::get_locale().as_deref(),
            iana_time_zone::get_timezone().ok().as_deref(),
        )
    }

    fn from_raw(locale: Option<&str>, timezone: Option<&str>) -> Self {
        HostRegion {
            locale: locale
                .and_then(host_locale)
                .unwrap_or(cfg::DEFAULT_LOCALE)
                .to_string(),
            timezone: timezone
                .map(str::trim)
                .filter(|zone| is_valid_timezone(zone))
                .map(str::to_string),
        }
    }
}

fn is_ascii_letters(s: &str, len: std::ops::RangeInclusive<usize>) -> bool {
    len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Twin of LOCALE_PATTERN in src/config/autoconfig.ts; `@euro` locales are not UTF-8.
fn is_valid_locale(locale: &str) -> bool {
    let lang_region = |name: &str| {
        name.split_once('_').is_some_and(|(lang, region)| {
            is_ascii_letters(lang, 2..=3) && is_ascii_letters(region, 2..=2)
        })
    };
    if let Some((name, variant)) = locale.split_once('@') {
        return lang_region(without_charset(name))
            && !variant.is_empty()
            && variant.bytes().all(|b| b.is_ascii_lowercase())
            && variant != cfg::LOCALE_EURO_VARIANT;
    }
    locale
        .strip_suffix(cfg::LOCALE_SUFFIX)
        .is_some_and(|name| name == "C" || is_ascii_letters(name, 2..=3) || lang_region(name))
}

/// `^[A-Za-z0-9_+\-]+(/[A-Za-z0-9_+\-]+)*$`
fn is_valid_timezone(timezone: &str) -> bool {
    timezone.split('/').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
    })
}

fn glibc_locales() -> impl Iterator<Item = &'static str> {
    cfg::GLIBC_UTF8_LOCALES.split_whitespace()
}

fn without_charset(locale: &str) -> &str {
    locale.strip_suffix(cfg::LOCALE_SUFFIX).unwrap_or(locale)
}

/// The glibc locale of a host value such as `it-IT` or `zh-Hans-CN`, else the main one of its language.
fn host_locale(raw: &str) -> Option<&'static str> {
    let mut parts = raw.trim().split(['.', '@']).next()?.split(['-', '_']);
    let lang = parts.next()?.to_ascii_lowercase();
    let region = parts
        .find(|p| is_ascii_letters(p, 2..=2))
        .unwrap_or_default()
        .to_ascii_uppercase();
    let wanted = format!("{lang}_{region}");
    glibc_locales()
        .find(|name| without_charset(name) == wanted)
        .or_else(|| glibc_locales().find(|name| name.split(['_', '.', '@']).next() == Some(&lang)))
}

/// glibc lists `hi_IN` and `sr_RS@latin` without a charset; first login does not generate `hi_IN.UTF-8`.
fn glibc_name(locale: &str) -> &str {
    let bare = locale.replacen(cfg::LOCALE_SUFFIX, "", 1);
    glibc_locales().find(|name| *name == bare).unwrap_or(locale)
}

/// Quote a value for a bash-sourced file: wrap in double quotes and escape the
/// chars that are special inside double quotes (backslash, quote, dollar, backtick).
fn shell_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' | '"' | '$' | '`' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn push_value(out: &mut String, key: &str, value: Option<&str>) {
    if let Some(v) = value.filter(|v| !v.is_empty()) {
        out.push_str(key);
        out.push('=');
        out.push_str(&shell_quote(v));
        out.push('\n');
    }
}

fn verbatim(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

// Older profiles can carry stray spaces ("192.168.1.50 "), which netplan and the first-boot fetches reject.
fn trimmed(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

// Verbatim: spaces can be meaningful in passwords, the Wi-Fi key and the SSID.
fn push_str(out: &mut String, key: &str, value: &Option<String>) {
    push_value(out, key, verbatim(value));
}

fn push_trimmed(out: &mut String, key: &str, value: &Option<String>) {
    push_value(out, key, trimmed(value));
}

/// Push `KEY="1"`/`KEY="0"` if the boolean is set.
fn push_bool(out: &mut String, key: &str, value: Option<bool>) {
    if let Some(v) = value {
        out.push_str(key);
        out.push_str(if v { "=\"1\"\n" } else { "=\"0\"\n" });
    }
}

/// Twin of presetIsEmpty in src/config/autoconfig.ts: a field counted here must count there.
fn has_content(c: &AutoconfigConfig) -> bool {
    c.apply_network == Some(true)
        || trimmed(&c.locale).is_some()
        || trimmed(&c.timezone).is_some()
        || c.lang_based_on_location.is_some()
        || verbatim(&c.root_password).is_some()
        || trimmed(&c.root_key_url).is_some()
        || trimmed(&c.user_name).is_some()
        || verbatim(&c.user_password).is_some()
        || trimmed(&c.user_key_url).is_some()
        || c.user_shell.is_some()
        || trimmed(&c.user_real_name).is_some()
        || trimmed(&c.remote_config_url).is_some()
        || c.install_clone.is_some()
}

/// Only addresses, comma separated: 26.8.x turns "8.8.8.8, 1.1.1.1" into an empty netplan entry and stops.
fn normalize_dns(raw: &str) -> Option<String> {
    let list: Vec<&str> = raw
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|token| token.parse::<IpAddr>().is_ok())
        .collect();
    (!list.is_empty()).then(|| list.join(","))
}

/// The preset user name, trimmed and lowercased; refused unless it is a letter then letters, digits, `_` or `-`.
pub fn preset_user_name(config: &AutoconfigConfig) -> Result<Option<String>, String> {
    let Some(raw) = trimmed(&config.user_name) else {
        return Ok(None);
    };
    let name = raw.to_ascii_lowercase();
    let valid = name.len() <= cfg::USER_NAME_MAX_CHARS
        && name.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    if !valid {
        return Err(format!(
            "{TAG_USER_NAME_INVALID} The user name must start with a letter, use only letters, digits, _ and -, and be at most {} characters",
            cfg::USER_NAME_MAX_CHARS
        ));
    }
    Ok(Some(name))
}

fn sets_local_user(config: &AutoconfigConfig) -> bool {
    trimmed(&config.user_name).is_some()
        || verbatim(&config.user_password).is_some()
        || trimmed(&config.user_key_url).is_some()
        || config.user_shell.is_some()
        || trimmed(&config.user_real_name).is_some()
}

fn sets_wifi(config: &AutoconfigConfig) -> bool {
    config.apply_network == Some(true) && config.wifi_enabled == Some(true)
}

fn valid_wifi_key(key: &str) -> bool {
    if key.contains('\\') || key.starts_with(char::is_whitespace) {
        return false;
    }
    key.is_empty()
        || (cfg::WIFI_KEY_MIN..=cfg::WIFI_KEY_MAX).contains(&key.len())
        || key.len() == cfg::WIFI_PSK_HEX_LENGTH && key.bytes().all(|b| b.is_ascii_hexdigit())
}

fn validate_profile(config: &AutoconfigConfig) -> Result<Option<String>, String> {
    let user_name = preset_user_name(config)?;
    if sets_wifi(config) {
        let ssid = config.wifi_ssid.as_deref().unwrap_or_default();
        if ssid.contains(['"', '\\']) || ssid.len() > cfg::WIFI_NAME_MAX {
            return Err(tagged(
                TAG_WIFI_SSID_INVALID,
                "The Wi-Fi name is too long or holds a double quote or a backslash",
            ));
        }
        if !valid_wifi_key(config.wifi_key.as_deref().unwrap_or_default()) {
            return Err(tagged(
                TAG_WIFI_KEY_INVALID,
                "The Wi-Fi password has an invalid length, a backslash or a leading space",
            ));
        }
    }
    if trimmed(&config.locale).is_some_and(|locale| !is_valid_locale(locale)) {
        return Err(format!("{TAG_LOCALE_INVALID} Invalid UTF-8 locale syntax"));
    }
    for url in [&config.root_key_url, &config.user_key_url] {
        if trimmed(url).is_some_and(|url| crate::ssh_keys::parse_key_url(url).is_none()) {
            return Err(format!(
                "{} SSH key links must be HTTPS URLs without credentials",
                crate::ssh_keys::TAG_INVALID_INPUT
            ));
        }
    }
    Ok(user_name)
}

/// The typed real name without ':' and control characters, else the user name with its first letter uppercased.
fn real_name(typed: &Option<String>, user_name: &str) -> String {
    let cleaned: String = typed
        .as_deref()
        .unwrap_or_default()
        .chars()
        .filter(|c| *c != ':' && !c.is_control())
        .collect();
    let cleaned = cleaned.trim();
    if !cleaned.is_empty() {
        return cleaned.to_string();
    }
    let mut chars = user_name.chars();
    chars
        .next()
        .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// The preset as bash lines, empty when the profile sets nothing; `user_key_file`: the image holds the user's keys.
pub fn render_preset(
    config: &AutoconfigConfig,
    user_key_file: bool,
    host: &HostRegion,
) -> Result<String, String> {
    let user_name = validate_profile(config)?;
    let mut out = String::new();
    if !has_content(config) {
        return Ok(out);
    }

    if config.apply_network == Some(true) {
        push_bool(&mut out, "PRESET_NET_CHANGE_DEFAULTS", config.apply_network);
        push_bool(
            &mut out,
            "PRESET_NET_ETHERNET_ENABLED",
            config.ethernet_enabled,
        );
        push_bool(&mut out, "PRESET_NET_WIFI_ENABLED", config.wifi_enabled);
        // Gated so disabling Wi-Fi leaves no stale SSID/key/country behind.
        if config.wifi_enabled == Some(true) {
            push_str(&mut out, "PRESET_NET_WIFI_SSID", &config.wifi_ssid);
            push_str(&mut out, "PRESET_NET_WIFI_KEY", &config.wifi_key);
            push_trimmed(
                &mut out,
                "PRESET_NET_WIFI_COUNTRYCODE",
                &config.wifi_country_code,
            );
        }
        push_bool(&mut out, "PRESET_NET_USE_STATIC", config.use_static_ip);
        // Gated so disabling static IP leaves no stale address behind.
        if config.use_static_ip == Some(true) {
            push_trimmed(&mut out, "PRESET_NET_STATIC_IP", &config.static_ip);
            push_trimmed(&mut out, "PRESET_NET_STATIC_MASK", &config.static_mask);
            push_trimmed(
                &mut out,
                "PRESET_NET_STATIC_GATEWAY",
                &config.static_gateway,
            );
            let dns = config.static_dns.as_deref().and_then(normalize_dns);
            push_value(&mut out, "PRESET_NET_STATIC_DNS", dns.as_deref());
        }
    }

    let from_host = config.lang_based_on_location == Some(true);
    let locale = trimmed(&config.locale).unwrap_or(if from_host {
        &host.locale
    } else {
        cfg::DEFAULT_LOCALE
    });
    push_value(&mut out, "PRESET_LOCALE", Some(glibc_name(locale)));
    let timezone = trimmed(&config.timezone).or(host.timezone.as_deref().filter(|_| from_host));
    push_value(&mut out, "PRESET_TIMEZONE", timezone);
    // With no zone, "y" lets the board detect its own; with PRESET_LOCALE set it takes nothing else from its location.
    let detect_zone = if timezone.is_some() { "n" } else { "y" };
    push_value(&mut out, "SET_LANG_BASED_ON_LOCATION", Some(detect_zone));

    // With no root password, root gets the user's, as the Armbian first-run wizard does.
    let root_password = verbatim(&config.root_password).or_else(|| {
        user_name
            .as_ref()
            .and_then(|_| verbatim(&config.user_password))
    });
    push_value(&mut out, "PRESET_ROOT_PASSWORD", root_password);

    push_value(&mut out, "PRESET_USER_NAME", user_name.as_deref());
    push_str(&mut out, "PRESET_USER_PASSWORD", &config.user_password);
    // First login installs this file for the account it creates, even one typed at the console.
    if user_key_file {
        let url = format!("{}{}", cfg::USER_KEYS_URL_SCHEME, cfg::USER_KEYS_FILE);
        push_value(&mut out, "PRESET_USER_KEY", Some(&url));
    }
    let shell = config.user_shell.as_ref().unwrap_or(&UserShell::Bash);
    push_value(&mut out, "PRESET_USER_SHELL", Some(shell.as_str()));
    if let Some(name) = &user_name {
        let real = real_name(&config.user_real_name, name);
        push_value(&mut out, "PRESET_DEFAULT_REALNAME", Some(&real));
    }

    push_trimmed(&mut out, "PRESET_CONFIGURATION", &config.remote_config_url);

    // Overrides the image's default from /etc/armbian-release.
    if let Some(v) = config.install_clone {
        let value = if v { "yes" } else { "no" };
        push_value(&mut out, "INSTALL_CLONE_SUPPORTED", Some(value));
    }

    // Decline "Connect via wireless? [Y/n]": unattended first login would hang on it offline (#193).
    out.push_str("PRESET_CONNECT_WIRELESS=\"n\"\n");

    Ok(out)
}

/// One line, because the first-run wizard reads the preset line by line.
fn key_file_command(keys: &str, path: &str) -> String {
    let keys: Vec<String> = keys
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(shell_quote)
        .collect();
    format!("(umask 077; printf '%s\\n' {} > {path})\n", keys.join(" "))
}

/// A profile with its SSH keys fetched and the host region read, ready to render and inject without network access.
pub struct ResolvedProfile {
    config: AutoconfigConfig,
    user_name: Option<String>,
    root_keys: Option<String>,
    user_keys: Option<String>,
    host: HostRegion,
}

impl std::fmt::Debug for ResolvedProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedProfile")
            .field("config", &self.config)
            .field("user_name_set", &self.user_name.is_some())
            .field("root_keys_set", &self.root_keys.is_some())
            .field("user_keys_set", &self.user_keys.is_some())
            .finish_non_exhaustive()
    }
}

impl ResolvedProfile {
    #[cfg(test)]
    pub(crate) fn new(
        config: AutoconfigConfig,
        root_keys: Option<String>,
        user_keys: Option<String>,
        host: HostRegion,
    ) -> Result<Self, String> {
        let user_name = preset_user_name(&config)?;
        Ok(ResolvedProfile {
            config,
            user_name,
            root_keys,
            user_keys,
            host,
        })
    }

    pub fn user_name(&self) -> Option<&str> {
        self.user_name.as_deref()
    }

    fn render(&self) -> Result<String, String> {
        render_preset(&self.config, self.user_keys.is_some(), &self.host)
    }

    /// The preset for the boot partition: first login sources it as root, so it writes the key files itself.
    fn render_for_boot_partition(&self) -> Result<String, String> {
        let mut out = self.render()?;
        if let Some(keys) = &self.root_keys {
            out.push_str(&format!(
                "mkdir -p -m 700 {}\n{}",
                cfg::ROOT_SSH_DIR,
                key_file_command(keys, cfg::ROOT_AUTHORIZED_KEYS)
            ));
        }
        if let Some(keys) = &self.user_keys {
            out.push_str(&key_file_command(keys, cfg::USER_KEYS_FILE));
        }
        Ok(out)
    }
}

/// Clears the published prep stage when the step it covers ends, errors and panics included.
pub(crate) struct PrepStageGuard<'a>(&'a FlashState);

impl<'a> PrepStageGuard<'a> {
    pub(crate) fn start(state: &'a FlashState, stage: &'static str) -> Self {
        state.set_prep_stage(Some(stage));
        Self(state)
    }
}

impl Drop for PrepStageGuard<'_> {
    fn drop(&mut self) {
        self.0.set_prep_stage(None);
    }
}

async fn cancelled(state: &FlashState) {
    while state.ensure_not_cancelled().is_ok() {
        tokio::time::sleep(Duration::from_millis(config::flash::CANCEL_POLL_MS)).await;
    }
}

async fn fetch_keys(account: &str, url: &str, state: &FlashState) -> Result<String, PrepError> {
    let kind = crate::ssh_keys::url_kind(url);
    let result = tokio::select! {
        result = crate::ssh_keys::fetch_authorized_keys(url) => result,
        () = cancelled(state) => return Err(PrepError::Cancelled),
    };
    match result {
        Ok((keys, count)) => {
            log_info!(
                MODULE,
                "SSH keys for {account}: source={kind}, {count} keys"
            );
            Ok(keys)
        }
        Err(code) => {
            log_warn!(MODULE, "SSH keys for {account}: source={kind}, {code}");
            Err(PrepError::Failed(tagged(
                &code,
                format!("Could not get the SSH keys for the {account} account"),
            )))
        }
    }
}

/// Check the user name and fetch the profile's SSH keys, publishing the fetch stage and stopping at a cancel.
pub async fn resolve_profile(
    config: AutoconfigConfig,
    state: Arc<FlashState>,
) -> Result<ResolvedProfile, PrepError> {
    cancel_check(&state)?;
    let user_name = validate_profile(&config).map_err(PrepError::Failed)?;
    let root_url = trimmed(&config.root_key_url);
    let user_url = trimmed(&config.user_key_url);

    let _stage = PrepStageGuard(&state);
    if root_url.is_some() || user_url.is_some() {
        state.set_prep_stage(Some(config::flash::PREP_STAGE_FETCHING_KEYS));
    }
    let root_keys = match root_url {
        Some(url) => Some(fetch_keys(cfg::KEYS_ACCOUNT_ROOT, url, &state).await?),
        None => None,
    };
    let user_keys = match user_url {
        Some(url) => Some(fetch_keys(cfg::KEYS_ACCOUNT_USER, url, &state).await?),
        None => None,
    };
    log_info!(
        MODULE,
        "Profile resolved: user set {}, root keys {}, user keys {}",
        user_name.is_some(),
        root_keys.is_some(),
        user_keys.is_some()
    );
    Ok(ResolvedProfile {
        config,
        user_name,
        root_keys,
        user_keys,
        host: HostRegion::detect(),
    })
}

fn account_id(field: &str) -> Option<u32> {
    if field.is_empty() || !field.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    field.parse().ok().filter(|id| *id != u32::MAX)
}

fn valid_account_name(name: &str) -> bool {
    let name = name.strip_suffix('$').unwrap_or(name);
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && name != "."
        && name != ".."
}

fn account_records<const N: usize>(
    content: &[u8],
    mut record: impl FnMut([&str; N]) -> Option<()>,
) -> Option<()> {
    let text = std::str::from_utf8(content).ok()?;
    let mut names = HashSet::new();
    for line in text.split('\n').filter(|line| !line.is_empty()) {
        if line.chars().any(char::is_control) {
            return None;
        }
        let mut fields = line.split(':');
        let mut row = [""; N];
        for field in &mut row {
            *field = fields.next()?;
        }
        if fields.next().is_some() || !valid_account_name(row[0]) || !names.insert(row[0]) {
            return None;
        }
        record(row)?;
    }
    (!names.is_empty()).then_some(())
}

/// What the image's own first-login script would do with the profile; an unreadable script counts as an old one.
fn check_image(
    config: &AutoconfigConfig,
    user_name: Option<&str>,
    read: impl Fn(&str) -> Result<Vec<u8>, WriteConfError>,
) -> Result<(), String> {
    let script = read(cfg::FIRSTLOGIN_MARKER).unwrap_or_else(|e| {
        log_warn!(MODULE, "Could not read the first-login script: {}", e);
        Vec::new()
    });
    let script = String::from_utf8_lossy(&script);
    if user_name.is_some_and(|name| name.contains(['_', '-']))
        && !script.contains(cfg::FIRSTLOGIN_NAME_RULE)
    {
        return Err(tagged(
            TAG_USER_NAME_OLD_IMAGE,
            "This older image accepts only letters and digits in the user name",
        ));
    }
    if sets_wifi(config)
        && config
            .wifi_key
            .as_deref()
            .is_some_and(|key| key.contains('"'))
        && !script.contains(cfg::FIRSTLOGIN_KEY_BLOCK)
    {
        return Err(tagged(
            TAG_WIFI_KEY_OLD_IMAGE,
            "This older image cannot use a Wi-Fi password with a double quote",
        ));
    }
    if sets_local_user(config) {
        check_accounts(user_name, script.contains(cfg::FIRSTLOGIN_UID_CAP), read)?;
    }
    Ok(())
}

fn check_accounts(
    user_name: Option<&str>,
    uid_capped: bool,
    read: impl Fn(&str) -> Result<Vec<u8>, WriteConfError>,
) -> Result<(), String> {
    let unreadable = |path: &str| {
        format!("{TAG_USERS_UNREADABLE} Could not verify the account database {path} in this image")
    };
    let read_db = |path: &str| {
        read(path).map_err(|e| {
            log_warn!(MODULE, "Could not read {} from the image: {}", path, e);
            unreadable(path)
        })
    };
    let mut has_root = false;
    let mut reuses_account = false;
    let mut name_taken = false;
    account_records(
        &read_db(cfg::PASSWD_PATH)?,
        |[name, _, uid, gid, _, _, _]| {
            let uid = account_id(uid)?;
            account_id(gid)?;
            if name == cfg::KEYS_ACCOUNT_ROOT {
                has_root = uid == 0;
            }
            // armbian-firstlogin selects an existing account by UID before consulting PRESET_USER_NAME.
            reuses_account |= uid >= cfg::FIRSTLOGIN_UID_MIN
                && if uid_capped {
                    uid <= cfg::FIRSTLOGIN_UID_MAX
                } else {
                    name != cfg::FIRSTLOGIN_IGNORED_USER
                };
            name_taken |= Some(name) == user_name;
            Some(())
        },
    )
    .filter(|_| has_root)
    .ok_or_else(|| unreadable(cfg::PASSWD_PATH))?;
    account_records(&read_db(cfg::GROUP_PATH)?, |[name, _, gid, members]| {
        account_id(gid)?;
        if !members.is_empty() && !members.split(',').all(valid_account_name) {
            return None;
        }
        name_taken |= Some(name) == user_name;
        Some(())
    })
    .ok_or_else(|| unreadable(cfg::GROUP_PATH))?;
    if name_taken {
        return Err(format!(
            "{TAG_USER_NAME_TAKEN} The user name already exists in this image"
        ));
    }
    if reuses_account {
        return Err(format!(
            "{TAG_EXISTING_USER} Armbian would reuse an existing account in this image"
        ));
    }
    Ok(())
}

pub fn preflight_bare_profile(image_path: &Path, config: &AutoconfigConfig) -> Result<(), String> {
    let user_name = validate_profile(config)?;
    check_bare_target(image_path, config, user_name.as_deref())
}

fn check_bare_target(
    image_path: &Path,
    config: &AutoconfigConfig,
    user_name: Option<&str>,
) -> Result<(), String> {
    marker_verdict(bare_ext4_has_regular_file(
        image_path,
        cfg::FIRSTLOGIN_MARKER,
    ))?;
    check_image(config, user_name, |path| {
        read_bare_ext4_file_capped(image_path, path, cfg::IMAGE_FILE_MAX_BYTES)
    })
}

/// The SSH directory and key files (when fetched) followed by the preset, all root-owned and root-only.
fn image_entries<'a>(profile: &'a ResolvedProfile, preset: &'a str) -> Vec<Entry<'a>> {
    let root = cfg::IMAGE_ROOT_ID;
    let mut entries = Vec::new();
    if let Some(keys) = &profile.root_keys {
        entries.push(Entry::dir(
            cfg::ROOT_SSH_DIR,
            cfg::IMAGE_DIR_MODE,
            root,
            root,
        ));
        entries.push(Entry::file(
            cfg::ROOT_AUTHORIZED_KEYS,
            keys.as_bytes(),
            cfg::IMAGE_FILE_MODE,
            root,
            root,
        ));
    }
    if let Some(keys) = &profile.user_keys {
        entries.push(Entry::file(
            cfg::USER_KEYS_FILE,
            keys.as_bytes(),
            cfg::IMAGE_FILE_MODE,
            root,
            root,
        ));
    }
    entries.push(Entry::file(
        cfg::PRESET_PATH,
        preset.as_bytes(),
        cfg::IMAGE_FILE_MODE,
        root,
        root,
    ));
    entries
}

fn failed(what: &str, e: impl std::fmt::Display) -> String {
    tagged(TAG_FAILED, format!("{what}: {e}"))
}

fn io_failed(what: &str, e: std::io::Error) -> String {
    let tag = match e.kind() {
        ErrorKind::StorageFull => TAG_NO_SPACE,
        _ => TAG_FAILED,
    };
    tagged(tag, format!("{what}: {e}"))
}

fn no_ext4_rootfs(e: &WriteConfError) -> String {
    failed(
        "This image does not have a writable ext4 root filesystem, so the selected autoconfig profile cannot be applied",
        e,
    )
}

fn injection_error(e: WriteConfError) -> String {
    match e {
        WriteConfError::UnsupportedImage(_)
        | WriteConfError::NoExt4Rootfs(_)
        | WriteConfError::NoBootPartition(_) => no_ext4_rootfs(&e),
        WriteConfError::UnsafeTarget(_) => format!(
            "{TAG_UNSAFE_TARGET} The image has a link or an unexpected file where the profile writes: {e}"
        ),
        WriteConfError::Io(e) => io_failed("Failed to apply autoconfig profile", e),
        other => failed("Failed to apply autoconfig profile", other),
    }
}

fn inject_with(
    image_path: &Path,
    profile: &ResolvedProfile,
    write: impl FnOnce(&Path, &[Entry]) -> Result<WriteEntriesReport, WriteConfError>,
) -> Result<(), String> {
    let preset = profile.render()?;
    let entries = image_entries(profile, &preset);
    log_info!(
        MODULE,
        "Injecting first-boot preset ({} bytes), root keys {}, user keys {} into {}",
        preset.len(),
        profile.root_keys.is_some(),
        profile.user_keys.is_some(),
        image_path.display()
    );
    match write(image_path, &entries) {
        Ok(report) => {
            if report
                .replaced
                .iter()
                .any(|p| p == cfg::ROOT_AUTHORIZED_KEYS)
            {
                log_info!(MODULE, "Replaced the image's existing root authorized_keys");
            }
            log_info!(
                MODULE,
                "Preset written ({} scheme, {} entries, validated: {})",
                report.scheme,
                report.entries,
                report.validated
            );
            Ok(())
        }
        Err(e) => {
            log_error!(MODULE, "Failed to inject preset: {}", e);
            Err(injection_error(e))
        }
    }
}

/// `image_path` must be a raw, decompressed copy: it is changed in place.
fn inject_into_image(
    image_path: &Path,
    profile: &ResolvedProfile,
    destination: Destination,
) -> Result<(), String> {
    match destination {
        Destination::Rootfs => {
            check_raw_target(image_path, &profile.config, profile.user_name())?;
            inject_with(image_path, profile, write_entries_into_image)
        }
        Destination::BootPartition => inject_into_boot_partition(image_path, profile),
    }
}

fn inject_into_boot_partition(image_path: &Path, profile: &ResolvedProfile) -> Result<(), String> {
    let preset = profile.render_for_boot_partition()?;
    log_info!(
        MODULE,
        "Writing first-boot preset ({} bytes) to the boot partition of {}",
        preset.len(),
        image_path.display()
    );
    let report = write_file_into_boot_partition(
        image_path,
        cfg::BOOT_PRESET_NAME,
        preset.as_bytes(),
        cfg::IMAGE_FILE_MODE,
    )
    .map_err(|e| {
        log_error!(MODULE, "Failed to write the preset: {}", e);
        injection_error(e)
    })?;
    log_info!(
        MODULE,
        "Preset written ({} scheme, partition at {}, validated: {})",
        report.scheme,
        report.partition_offset,
        report.validated
    );
    Ok(())
}

/// [`inject_into_image`] for a BARE ext4 image (no partition table; e.g. Armbian QDL `disk-sdcard.img.root`).
pub fn inject_into_bare_ext4_image(
    image_path: &Path,
    profile: &ResolvedProfile,
) -> Result<(), String> {
    check_bare_target(image_path, &profile.config, profile.user_name())?;
    restrict_to_owner(image_path, config::autoconfig::FILE_MODE)
        .map_err(|e| io_failed("Failed to protect the rootfs image", e))?;
    inject_with(image_path, profile, write_entries_into_bare_ext4_image)
}

#[cfg(unix)]
fn restrict_to_owner(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

// Elsewhere the per-user cache directory's ACL applies.
#[cfg(not(unix))]
fn restrict_to_owner(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Ok(())
}

/// A per-flash copy of an image with the preset injected; the file is removed on drop.
pub struct WorkingCopy {
    path: PathBuf,
}

impl WorkingCopy {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for WorkingCopy {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            log_warn!(
                MODULE,
                "Failed to remove autoconfig working copy {}: {}",
                self.path.display(),
                e
            );
        }
    }
}

/// Where a profile goes: the ext4 rootfs, or the boot partition of an image whose rootfs is btrfs, LUKS or an ISO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Rootfs,
    BootPartition,
}

/// Whether the image's rootfs carries Armbian's first-login script. Opens `image_path` read-only.
pub fn has_firstlogin_marker(image_path: &Path) -> Result<bool, WriteConfError> {
    let meta = std::fs::metadata(image_path)?;
    if !meta.is_file() {
        return Err(WriteConfError::UnsupportedImage(
            "not a regular file".to_string(),
        ));
    }
    rootfs_has_regular_file(image_path, config::autoconfig::FIRSTLOGIN_MARKER)
}

fn marker_verdict(probe: Result<bool, WriteConfError>) -> Result<(), String> {
    match probe {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!(
            "{TAG_NOT_ARMBIAN} This image has no Armbian first-login setup, so the selected autoconfig profile cannot be applied"
        )),
        Err(e @ (WriteConfError::UnsupportedImage(_) | WriteConfError::NoExt4Rootfs(_))) => {
            Err(no_ext4_rootfs(&e))
        }
        Err(e) => Err(failed("Failed to read the image for autoconfig", e)),
    }
}

/// Images built before armbian/build#11678 ignore a preset on the boot partition, so they are refused.
fn boot_marker_verdict(probe: Result<bool, WriteConfError>) -> Result<(), String> {
    match probe {
        Ok(true) => Ok(()),
        Ok(false) => Err(tagged(
            TAG_FAILED,
            "This image does not read a first-boot preset from its boot partition, so the selected autoconfig profile cannot be applied",
        )),
        Err(
            e @ (WriteConfError::UnsupportedImage(_)
            | WriteConfError::NoExt4Rootfs(_)
            | WriteConfError::NoBootPartition(_)),
        ) => Err(no_ext4_rootfs(&e)),
        Err(e) => Err(failed("Failed to read the image for autoconfig", e)),
    }
}

/// Refuses an image that would ignore the profile: no first-login script, or no marker on the boot partition.
pub fn find_destination(image_path: &Path) -> Result<Destination, String> {
    let probe = has_firstlogin_marker(image_path);
    if let Err(e @ (WriteConfError::UnsupportedImage(_) | WriteConfError::NoExt4Rootfs(_))) = &probe
    {
        let boot = boot_partition_has_file(image_path, cfg::BOOT_PRESET_SUPPORTED);
        log_info!(
            MODULE,
            "No readable ext4 rootfs in {} ({}), boot preset marker: {:?}",
            image_path.display(),
            e,
            boot
        );
        return boot_marker_verdict(boot).map(|()| Destination::BootPartition);
    }
    match &probe {
        Ok(found) => log_info!(
            MODULE,
            "First-login marker in {}: {}",
            image_path.display(),
            found
        ),
        Err(e) => log_warn!(
            MODULE,
            "First-login marker check failed for {}: {}",
            image_path.display(),
            e
        ),
    }
    marker_verdict(probe).map(|()| Destination::Rootfs)
}

fn create_private_copy(source: &Path, temp_dir: &Path) -> Result<WorkingCopy, String> {
    // set_permissions follows links, so a linked dir would hand the chmod to its target.
    if std::fs::symlink_metadata(temp_dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(tagged(
            TAG_FAILED,
            "The autoconfig temp directory is a link; refusing to use it",
        ));
    }
    std::fs::create_dir_all(temp_dir)
        .map_err(|e| io_failed("Failed to create autoconfig temp directory", e))?;
    restrict_to_owner(temp_dir, config::autoconfig::DIR_MODE)
        .map_err(|e| io_failed("Failed to protect autoconfig temp directory", e))?;

    let stem = source.file_name().map_or_else(
        || config::autoconfig::COPY_FALLBACK_NAME.into(),
        |n| n.to_string_lossy(),
    );
    let copy = WorkingCopy {
        path: temp_dir.join(format!("{}.{}", unique_suffix(), stem)),
    };

    log_info!(
        MODULE,
        "Copying image for autoconfig injection: {} -> {}",
        source.display(),
        copy.path.display()
    );
    // fs::copy carries the source's permission bits over.
    std::fs::copy(source, &copy.path)
        .map_err(|e| io_failed("Failed to copy image for autoconfig", e))?;
    restrict_to_owner(&copy.path, config::autoconfig::FILE_MODE)
        .map_err(|e| io_failed("Failed to protect the autoconfig working copy", e))?;
    Ok(copy)
}

/// Why a flash-time preparation produced no copy.
#[derive(Debug, PartialEq, Eq)]
pub enum PrepError {
    Cancelled,
    Failed(String),
}

impl PrepError {
    /// The error a block-device flash returns for this outcome.
    pub fn into_flash_error(self) -> String {
        match self {
            PrepError::Cancelled => crate::flash::cancelled_err(),
            PrepError::Failed(message) => message,
        }
    }
}

fn cancel_check(state: &FlashState) -> Result<(), PrepError> {
    state
        .ensure_not_cancelled()
        .map_err(|_| PrepError::Cancelled)
}

fn check_raw_target(
    image_path: &Path,
    config: &AutoconfigConfig,
    user_name: Option<&str>,
) -> Result<(), String> {
    check_image(config, user_name, |path| {
        read_rootfs_file_capped(image_path, path, cfg::IMAGE_FILE_MAX_BYTES)
    })
}

fn destination_of(image_path: &Path, require_marker: bool) -> Result<Destination, PrepError> {
    if !require_marker {
        return Ok(Destination::Rootfs);
    }
    find_destination(image_path).map_err(PrepError::Failed)
}

fn check_source(
    source: &Path,
    require_marker: bool,
    config: &AutoconfigConfig,
    state: &FlashState,
) -> Result<(), PrepError> {
    cancel_check(state)?;
    let destination = destination_of(source, require_marker)?;
    cancel_check(state)?;
    let user_name = validate_profile(config).map_err(PrepError::Failed)?;
    let layout_failed = |e| PrepError::Failed(injection_error(e));
    match destination {
        Destination::Rootfs => {
            verify_image_ext4_layout(source).map_err(layout_failed)?;
            check_raw_target(source, config, user_name.as_deref()).map_err(PrepError::Failed)?;
        }
        // The accounts of such a rootfs cannot be read: first login reuses an existing one, whatever its name.
        Destination::BootPartition => {
            verify_boot_partition_layout(source).map_err(layout_failed)?
        }
    }
    cancel_check(state)
}

fn copy_and_inject(
    source: &Path,
    temp_dir: &Path,
    profile: &ResolvedProfile,
    require_marker: bool,
    state: &FlashState,
) -> Result<WorkingCopy, PrepError> {
    cancel_check(state)?;
    let stage = PrepStageGuard::start(state, config::flash::PREP_STAGE_COPYING);
    let copy = create_private_copy(source, temp_dir).map_err(PrepError::Failed)?;
    drop(stage);
    cancel_check(state)?;
    let _stage = PrepStageGuard::start(state, config::flash::PREP_STAGE_APPLYING_PROFILE);
    let destination = destination_of(copy.path(), require_marker)?;
    cancel_check(state)?;
    inject_into_image(copy.path(), profile, destination).map_err(PrepError::Failed)?;
    cancel_check(state)?;
    Ok(copy)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PrepError> + Send + 'static,
) -> Result<T, PrepError> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| {
        let why = if e.is_panic() {
            "panicked"
        } else {
            "was aborted"
        };
        Err(PrepError::Failed(tagged(
            TAG_FAILED,
            format!("Autoconfig preparation {why}"),
        )))
    })
}

async fn prepare_steps<F: Future<Output = Result<ResolvedProfile, PrepError>>>(
    source: PathBuf,
    temp_dir: PathBuf,
    config: AutoconfigConfig,
    require_marker: bool,
    state: Arc<FlashState>,
    resolve: impl FnOnce(AutoconfigConfig, Arc<FlashState>) -> F,
) -> Result<WorkingCopy, PrepError> {
    let (checked, check_state) = (source.clone(), state.clone());
    let config = blocking(move || {
        check_source(&checked, require_marker, &config, &check_state)?;
        Ok(config)
    })
    .await?;
    cancel_check(&state)?;
    let profile = resolve(config, state.clone()).await?;
    blocking(move || copy_and_inject(&source, &temp_dir, &profile, require_marker, &state)).await
}

/// Everything the source alone can refuse comes before the key download and the copy.
pub async fn prepare_flash_copy(
    source: PathBuf,
    temp_dir: PathBuf,
    config: AutoconfigConfig,
    require_marker: bool,
    state: Arc<FlashState>,
) -> Result<WorkingCopy, PrepError> {
    log_info!(MODULE, "Preparing autoconfig copy of {}", source.display());
    let started = Instant::now();
    let result = prepare_steps(
        source,
        temp_dir,
        config,
        require_marker,
        state,
        resolve_profile,
    )
    .await;
    let secs = started.elapsed().as_secs_f64();
    match &result {
        Ok(_) => log_info!(MODULE, "Autoconfig prep done in {:.1} s", secs),
        Err(PrepError::Cancelled) => {
            log_info!(MODULE, "Flash cancelled during autoconfig prep")
        }
        Err(PrepError::Failed(e)) => {
            log_error!(MODULE, "Autoconfig prep failed after {:.1} s: {}", secs, e)
        }
    }
    result
}

/// Remove the working copies a crashed or killed session left in `temp_dir`; subdirectories are kept.
pub fn sweep_stale_working_copies(temp_dir: &Path) -> usize {
    sweep_dir(MODULE, temp_dir, |name, meta| {
        !meta.is_dir() && leftover_is_stale(name, meta.modified().ok())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::utils::test_scratch_dir;

    /// The two blocking steps of a prep with the keys already in hand.
    fn prepare_tracked(
        source: &Path,
        temp_dir: &Path,
        profile: &ResolvedProfile,
        require_marker: bool,
        state: &FlashState,
    ) -> Result<WorkingCopy, PrepError> {
        check_source(source, require_marker, &profile.config, state)?;
        copy_and_inject(source, temp_dir, profile, require_marker, state)
    }

    fn empty() -> AutoconfigConfig {
        AutoconfigConfig {
            apply_network: None,
            ethernet_enabled: None,
            wifi_enabled: None,
            wifi_ssid: None,
            wifi_key: None,
            wifi_country_code: None,
            use_static_ip: None,
            static_ip: None,
            static_mask: None,
            static_gateway: None,
            static_dns: None,
            locale: None,
            timezone: None,
            lang_based_on_location: None,
            root_password: None,
            root_key_url: None,
            user_name: None,
            user_password: None,
            user_key_url: None,
            user_shell: None,
            user_real_name: None,
            remote_config_url: None,
            install_clone: None,
        }
    }

    fn host() -> HostRegion {
        HostRegion {
            locale: "it_IT.UTF-8".to_string(),
            timezone: s("Europe/Rome"),
        }
    }

    fn render(c: &AutoconfigConfig) -> String {
        render_preset(c, false, &host()).unwrap()
    }

    fn s(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    /// Everything a non-empty preset carries after the profile's own keys, with no user and no region set.
    const DEFAULTS_TAIL: &str = "PRESET_USER_SHELL=\"bash\"\nPRESET_CONNECT_WIRELESS=\"n\"\n";
    const DEFAULT_REGION: &str =
        "PRESET_LOCALE=\"en_US.UTF-8\"\nSET_LANG_BASED_ON_LOCATION=\"y\"\n";

    #[test]
    fn empty_config_renders_nothing() {
        assert_eq!(render(&empty()), "");
        let mut blank = empty();
        blank.locale = Some(String::new());
        blank.root_key_url = s("  ");
        blank.user_name = s(" ");
        blank.apply_network = Some(false);
        assert_eq!(
            render(&blank),
            "",
            "presetIsEmpty twin: blanks count as unset"
        );
    }

    #[test]
    fn every_field_presetisempty_counts_makes_the_preset_non_empty() {
        type Set = fn(&mut AutoconfigConfig);
        let setters: [(&str, Set); 13] = [
            ("applyNetwork", |c| c.apply_network = Some(true)),
            ("locale", |c| c.locale = s("de_DE.UTF-8")),
            ("timezone", |c| c.timezone = s("Europe/Berlin")),
            ("langBasedOnLocation", |c| {
                c.lang_based_on_location = Some(false)
            }),
            ("rootPassword", |c| c.root_password = s(" ")),
            ("rootKeyUrl", |c| {
                c.root_key_url = s("https://github.com/a.keys")
            }),
            ("userName", |c| c.user_name = s("pi")),
            ("userPassword", |c| c.user_password = s("pw")),
            ("userKeyUrl", |c| {
                c.user_key_url = s("https://github.com/a.keys")
            }),
            ("userShell", |c| c.user_shell = Some(UserShell::Zsh)),
            ("userRealName", |c| c.user_real_name = s("Pi")),
            ("remoteConfigUrl", |c| {
                c.remote_config_url = s("https://e.com/c")
            }),
            ("installClone", |c| c.install_clone = Some(true)),
        ];
        for (field, set) in setters {
            let mut c = empty();
            set(&mut c);
            let out = render(&c);
            assert!(
                out.ends_with("PRESET_CONNECT_WIRELESS=\"n\"\n"),
                "{field}: {out}"
            );
        }
    }

    #[test]
    fn a_network_only_preset_gets_shell_and_region_defaults() {
        let mut c = empty();
        c.apply_network = Some(true);
        c.ethernet_enabled = Some(true);
        assert_eq!(
            render(&c),
            format!(
                "PRESET_NET_CHANGE_DEFAULTS=\"1\"\nPRESET_NET_ETHERNET_ENABLED=\"1\"\n{DEFAULT_REGION}{DEFAULTS_TAIL}"
            )
        );
    }

    #[test]
    fn network_keys_gated_on_apply_network() {
        let mut c = empty();
        c.wifi_ssid = s("home");
        assert!(!render(&c).contains("PRESET_NET_WIFI_SSID"));

        c.apply_network = Some(true);
        c.wifi_enabled = Some(true);
        let out = render(&c);
        assert!(out.contains("PRESET_NET_CHANGE_DEFAULTS=\"1\"\n"));
        assert!(out.contains("PRESET_NET_WIFI_SSID=\"home\"\n"));
    }

    #[test]
    fn dns_becomes_a_plain_address_list() {
        for (typed, written) in [
            ("8.8.8.8, 1.1.1.1", Some("8.8.8.8,1.1.1.1")),
            ("8.8.8.8,1.1.1.1", Some("8.8.8.8,1.1.1.1")),
            (" 8.8.8.8  1.1.1.1 ", Some("8.8.8.8,1.1.1.1")),
            ("8.8.8.8,,;1.1.1.1", Some("8.8.8.8")),
            (
                "2001:4860:4860::8888, 9.9.9.9",
                Some("2001:4860:4860::8888,9.9.9.9"),
            ),
            ("dns.google, 1.1.1.1, 300.1.1.1", Some("1.1.1.1")),
            ("junk, more junk", None),
            ("", None),
        ] {
            assert_eq!(normalize_dns(typed).as_deref(), written, "{typed:?}");
        }
        let mut c = empty();
        c.apply_network = Some(true);
        c.use_static_ip = Some(true);
        c.static_dns = s("nope");
        assert!(!render(&c).contains("PRESET_NET_STATIC_DNS"));
        c.static_dns = s("8.8.8.8, 1.1.1.1");
        assert!(render(&c).contains("PRESET_NET_STATIC_DNS=\"8.8.8.8,1.1.1.1\"\n"));
    }

    #[test]
    fn user_names_are_lowercased_or_refused() {
        let named = |n: &str| {
            let mut c = empty();
            c.user_name = s(n);
            preset_user_name(&c)
        };
        assert_eq!(named(" John ").unwrap().as_deref(), Some("john"));
        for (typed, written) in [
            ("pi4", "pi4"),
            ("Jean-Luc", "jean-luc"),
            ("john_doe", "john_doe"),
            ("a-_", "a-_"),
        ] {
            assert_eq!(named(typed).unwrap().as_deref(), Some(written));
        }
        assert_eq!(named(&"a".repeat(32)).unwrap().map(|n| n.len()), Some(32));
        assert_eq!(named("   ").unwrap(), None);
        for bad in [
            "john.doe",
            "John Smith",
            "4you",
            "_john",
            "-john",
            "jöhn",
            &"a".repeat(33),
        ] {
            let err = named(bad).unwrap_err();
            assert!(err.starts_with(TAG_USER_NAME_INVALID), "{bad}: {err}");
            assert!(!err.contains(bad), "the error never echoes the name");
        }
        let mut c = empty();
        c.user_name = s("John Smith");
        assert!(render_preset(&c, false, &host()).is_err());
    }

    #[test]
    fn a_user_gets_a_default_real_name_and_root_gets_the_user_password() {
        let mut c = empty();
        c.user_name = s("JOHN");
        c.user_password = s(" user pw ");
        let out = render(&c);
        assert!(out.contains("PRESET_USER_NAME=\"john\"\n"), "{out}");
        assert!(out.contains("PRESET_DEFAULT_REALNAME=\"John\"\n"), "{out}");
        assert!(
            out.contains("PRESET_ROOT_PASSWORD=\" user pw \"\n"),
            "{out}"
        );
        assert!(out.contains("PRESET_USER_SHELL=\"bash\"\n"), "{out}");

        c.root_password = s("root pw");
        c.user_real_name = s(" Jo:hn\u{7} Smith ");
        let out = render(&c);
        assert!(out.contains("PRESET_ROOT_PASSWORD=\"root pw\"\n"), "{out}");
        assert!(
            out.contains("PRESET_DEFAULT_REALNAME=\"John Smith\"\n"),
            "{out}"
        );

        c.user_real_name = s(" : ");
        assert!(render(&c).contains("PRESET_DEFAULT_REALNAME=\"John\"\n"));

        c.user_name = s("jean-luc");
        assert!(render(&c).contains("PRESET_DEFAULT_REALNAME=\"Jean-luc\"\n"));
    }

    #[test]
    fn no_user_means_no_real_name_and_no_borrowed_root_password() {
        let mut c = empty();
        c.user_password = s("pw");
        c.user_real_name = s("Someone");
        let out = render(&c);
        assert!(!out.contains("PRESET_ROOT_PASSWORD"), "{out}");
        assert!(!out.contains("PRESET_DEFAULT_REALNAME"), "{out}");
    }

    #[test]
    fn fetched_keys_are_files_in_the_image_and_never_links() {
        let mut c = with_keys("pi");
        c.root_password = s("pw");
        for user in [s("pi"), None] {
            c.user_name = user;
            let keys = || Some(KEY_LINE.to_string());
            let profile = ResolvedProfile::new(c.clone(), keys(), keys(), host()).unwrap();
            let out = profile.render().unwrap();
            assert!(!out.contains("PRESET_ROOT_KEY"), "{out}");
            assert!(!out.contains("https:"), "{out}");
            assert!(
                out.contains("PRESET_USER_KEY=\"file:///root/.imager-user-authorized-keys\"\n"),
                "{out}"
            );
            let written: Vec<_> = image_entries(&profile, &out)
                .iter()
                .map(|e| e.path)
                .map(str::to_string)
                .collect();
            assert_eq!(
                written,
                [
                    "/root/.ssh",
                    "/root/.ssh/authorized_keys",
                    "/root/.imager-user-authorized-keys",
                    "/root/.not_logged_in_yet"
                ]
            );
        }
        assert!(!render(&c).contains("_KEY="));
    }

    #[test]
    fn region_comes_from_the_host_only_when_asked() {
        let mut c = empty();
        c.lang_based_on_location = Some(true);
        assert!(render(&c).starts_with(
            "PRESET_LOCALE=\"it_IT.UTF-8\"\nPRESET_TIMEZONE=\"Europe/Rome\"\nSET_LANG_BASED_ON_LOCATION=\"n\"\n"
        ));
        c.lang_based_on_location = Some(false);
        assert!(render(&c).starts_with(DEFAULT_REGION));
        c.lang_based_on_location = None;
        c.root_password = s("pw");
        assert!(render(&c).starts_with(DEFAULT_REGION));

        let mut typed = empty();
        typed.lang_based_on_location = Some(true);
        typed.locale = s(" de_DE.UTF-8 ");
        let out = render(&typed);
        assert!(out.starts_with(
            "PRESET_LOCALE=\"de_DE.UTF-8\"\nPRESET_TIMEZONE=\"Europe/Rome\"\nSET_LANG_BASED_ON_LOCATION=\"n\"\n"
        ), "{out}");
    }

    #[test]
    fn only_a_locale_or_only_a_time_zone_is_a_whole_profile() {
        let mut locale = empty();
        locale.locale = s("de_DE.UTF-8");
        assert_eq!(
            render(&locale),
            format!(
                "PRESET_LOCALE=\"de_DE.UTF-8\"\nSET_LANG_BASED_ON_LOCATION=\"y\"\n{DEFAULTS_TAIL}"
            )
        );
        let mut zone = empty();
        zone.timezone = s("Asia/Tokyo");
        assert_eq!(
            render(&zone),
            format!("PRESET_LOCALE=\"en_US.UTF-8\"\nPRESET_TIMEZONE=\"Asia/Tokyo\"\nSET_LANG_BASED_ON_LOCATION=\"n\"\n{DEFAULTS_TAIL}")
        );
    }

    #[test]
    fn an_unreadable_host_zone_is_left_to_the_board() {
        let mut c = empty();
        c.lang_based_on_location = Some(true);
        let host = HostRegion::from_raw(Some("it-IT"), None);
        let out = render_preset(&c, false, &host).unwrap();
        assert!(
            out.starts_with("PRESET_LOCALE=\"it_IT.UTF-8\"\nSET_LANG_BASED_ON_LOCATION=\"y\"\n"),
            "{out}"
        );
        assert!(!out.contains("PRESET_TIMEZONE"), "{out}");
    }

    #[test]
    fn host_values_are_validated_or_defaulted() {
        for (raw, locale) in [
            ("it-IT", "it_IT.UTF-8"),
            ("en_US.UTF-8", "en_US.UTF-8"),
            ("de_DE.UTF-8@euro", "de_DE.UTF-8"),
            ("zh-Hans-CN", "zh_CN.UTF-8"),
            ("fil-PH", "fil_PH"),
            ("hi-IN", "hi_IN"),
            ("en-IT", "en_US.UTF-8"),
            ("de-US", "de_DE.UTF-8"),
            ("pt-AO", "pt_PT.UTF-8"),
            ("sv-US", "sv_SE.UTF-8"),
            ("es-419", "es_ES.UTF-8"),
            ("fr", "fr_FR.UTF-8"),
            ("tlh-US", "en_US.UTF-8"),
            ("C", "en_US.UTF-8"),
            ("", "en_US.UTF-8"),
            ("x\"$(reboot)-IT", "en_US.UTF-8"),
        ] {
            assert_eq!(
                HostRegion::from_raw(Some(raw), None).locale,
                locale,
                "{raw}"
            );
        }
        for (raw, zone) in [
            ("Europe/Rome", Some("Europe/Rome")),
            (
                "America/Argentina/Buenos_Aires",
                Some("America/Argentina/Buenos_Aires"),
            ),
            ("Etc/GMT+5", Some("Etc/GMT+5")),
            ("W. Europe Standard Time", None),
            ("../etc/passwd", None),
            ("Europe//Rome", None),
            ("", None),
        ] {
            assert_eq!(
                HostRegion::from_raw(None, Some(raw)).timezone.as_deref(),
                zone,
                "{raw}"
            );
        }
        let here = HostRegion::detect();
        assert!(glibc_locales().any(|name| name == here.locale));
        assert!(here.timezone.is_none_or(|zone| is_valid_timezone(&zone)));
    }

    #[test]
    fn chosen_locales_are_written_as_locale_gen_lists_them() {
        let mut c = empty();
        for (typed, written) in [
            ("de_DE.UTF-8", "de_DE.UTF-8"),
            ("hi_IN.UTF-8", "hi_IN"),
            ("sr_RS@latin", "sr_RS@latin"),
            ("sr_RS.UTF-8@latin", "sr_RS@latin"),
            ("ca_ES@valencia", "ca_ES@valencia"),
            ("C.UTF-8", "C.UTF-8"),
            ("zz_ZZ.UTF-8", "zz_ZZ.UTF-8"),
        ] {
            c.locale = s(typed);
            assert!(
                render(&c).starts_with(&format!("PRESET_LOCALE=\"{written}\"\n")),
                "{typed}"
            );
        }
    }

    #[test]
    fn shell_special_chars_escaped() {
        let mut c = empty();
        c.user_password = s("a\"b$c`d\\e");
        assert!(render(&c).contains("PRESET_USER_PASSWORD=\"a\\\"b\\$c\\`d\\\\e\"\n"));
    }

    #[test]
    fn install_clone_is_written_only_when_set() {
        let mut c = empty();
        c.user_name = s("pi");
        assert!(!render(&c).contains("INSTALL_CLONE_SUPPORTED"));
        for (set, written) in [(true, "yes"), (false, "no")] {
            c.install_clone = Some(set);
            assert!(render(&c).contains(&format!("INSTALL_CLONE_SUPPORTED=\"{written}\"\n")));
        }
    }

    #[test]
    fn a_chosen_shell_wins_over_the_default() {
        let mut c = empty();
        c.user_shell = Some(UserShell::Zsh);
        assert!(render(&c).contains("PRESET_USER_SHELL=\"zsh\"\n"));
    }

    fn padded() -> AutoconfigConfig {
        let mut c = empty();
        c.apply_network = Some(true);
        c.wifi_enabled = Some(true);
        c.wifi_ssid = s(" My Net ");
        c.wifi_key = s("k e \"y\" ! ");
        c.wifi_country_code = s(" IT ");
        c.use_static_ip = Some(true);
        c.static_ip = s("192.168.1.50 ");
        c.static_mask = s(" 255.255.255.0");
        c.static_gateway = s(" 192.168.1.1 ");
        c.static_dns = s(" 8.8.8.8, 1.1.1.1 ");
        c.locale = s(" en_US.UTF-8 ");
        c.timezone = s("Europe/Rome ");
        c.root_password = s(" root pw ");
        c.root_key_url = s(" https://github.com/r.keys ");
        c.user_name = s(" armbian ");
        c.user_password = s(" user pw ");
        c.user_key_url = s("https://github.com/u.keys ");
        c.user_shell = Some(UserShell::Bash);
        c.user_real_name = s(" Armbian User ");
        c
    }

    const PADDED_PRESET: &str = "PRESET_NET_CHANGE_DEFAULTS=\"1\"\n\
        PRESET_NET_WIFI_ENABLED=\"1\"\n\
        PRESET_NET_WIFI_SSID=\" My Net \"\n\
        PRESET_NET_WIFI_KEY=\"k e \\\"y\\\" ! \"\n\
        PRESET_NET_WIFI_COUNTRYCODE=\"IT\"\n\
        PRESET_NET_USE_STATIC=\"1\"\n\
        PRESET_NET_STATIC_IP=\"192.168.1.50\"\n\
        PRESET_NET_STATIC_MASK=\"255.255.255.0\"\n\
        PRESET_NET_STATIC_GATEWAY=\"192.168.1.1\"\n\
        PRESET_NET_STATIC_DNS=\"8.8.8.8,1.1.1.1\"\n\
        PRESET_LOCALE=\"en_US.UTF-8\"\n\
        PRESET_TIMEZONE=\"Europe/Rome\"\n\
        SET_LANG_BASED_ON_LOCATION=\"n\"\n\
        PRESET_ROOT_PASSWORD=\" root pw \"\n\
        PRESET_USER_NAME=\"armbian\"\n\
        PRESET_USER_PASSWORD=\" user pw \"\n\
        PRESET_USER_KEY=\"file:///root/.imager-user-authorized-keys\"\n\
        PRESET_USER_SHELL=\"bash\"\n\
        PRESET_DEFAULT_REALNAME=\"Armbian User\"\n\
        PRESET_CONNECT_WIRELESS=\"n\"\n";

    #[test]
    fn structural_values_are_trimmed_and_secrets_kept_verbatim() {
        assert_eq!(
            render_preset(&padded(), true, &host()).unwrap(),
            PADDED_PRESET
        );
    }

    #[test]
    fn a_blank_structural_value_is_skipped_or_defaulted() {
        let mut c = padded();
        c.static_ip = s("   ");
        c.timezone = s(" ");
        let out = render(&c);
        assert!(!out.contains("PRESET_NET_STATIC_IP="), "{out}");
        assert!(!out.contains("PRESET_TIMEZONE"), "{out}");
        assert!(out.ends_with("PRESET_CONNECT_WIRELESS=\"n\"\n"), "{out}");
    }

    #[test]
    fn user_names_already_in_the_image_are_refused() {
        let files = |path: &str| -> Result<Vec<u8>, WriteConfError> {
            Ok(match path {
                cfg::PASSWD_PATH => b"root:x:0:0:root:/root:/bin/bash\nsshd:x:100:65534::/run/sshd:/usr/sbin/nologin\n".to_vec(),
                _ => b"root:x:0:\nnetdev:x:106:\n".to_vec(),
            })
        };
        assert!(check_accounts(Some("john"), true, files).is_ok());
        for taken in ["root", "sshd", "netdev"] {
            let err = check_accounts(Some(taken), true, files).unwrap_err();
            assert!(err.starts_with(TAG_USER_NAME_TAKEN), "{taken}: {err}");
        }
        let unreadable = |_: &str| -> Result<Vec<u8>, WriteConfError> {
            Err(WriteConfError::Ext4("missing".into()))
        };
        let err = check_accounts(Some("john"), true, unreadable).unwrap_err();
        assert!(err.starts_with(TAG_USERS_UNREADABLE), "{err}");
    }

    #[test]
    fn account_databases_must_be_well_formed_before_firstlogin_reuse_can_be_excluded() {
        let check = |passwd: &str, group: &str| {
            check_accounts(Some("newuser"), true, |path| {
                Ok(if path == cfg::PASSWD_PATH {
                    passwd
                } else {
                    group
                }
                .as_bytes()
                .to_vec())
            })
        };
        for row in [
            "daemon:x:999:999::/var/lib/daemon:/usr/sbin/nologin\n",
            NOBODY_PASSWD,
            "_apt:x:100:65534::/nonexistent:/usr/sbin/nologin\n",
            "nixbld:x:60001:60001::/var/empty:/usr/sbin/nologin\n",
            "User:x:65534:65534::/nonexistent:/usr/sbin/nologin\n",
        ] {
            assert!(check(&format!("{ROOT_PASSWD}{row}"), ROOT_GROUP).is_ok());
        }
        for row in [
            "other:x:1000:1000::/home/other:/bin/bash\n",
            "last:x:60000:60000::/home/last:/bin/bash\n",
            "nobody:x:1000:1000::/nonexistent:/usr/sbin/nologin\n",
        ] {
            let err = check(&format!("{ROOT_PASSWD}{row}"), ROOT_GROUP).unwrap_err();
            assert!(err.starts_with(TAG_EXISTING_USER), "{err}");
        }
        for row in [
            "broken",
            "broken:x:abc:1000::/tmp:/bin/sh",
            "broken:x:+1000:1000::/tmp:/bin/sh",
            "broken:x:4294967296:1000::/tmp:/bin/sh",
            "broken:x:0:bad::/tmp:/bin/sh",
            "broken:x:0:0::/tmp",
            "bad name:x:0:0::/tmp:/bin/sh",
            "root:x:0:0::/tmp:/bin/sh",
        ] {
            let err = check(&format!("{ROOT_PASSWD}{row}"), ROOT_GROUP).unwrap_err();
            assert!(err.starts_with(TAG_USERS_UNREADABLE), "{row}: {err}");
        }
        for group in [
            "",
            "root:x:bad:\n",
            "root:x:0:bad member\n",
            "root:x:0:a,,b\n",
        ] {
            assert!(check(ROOT_PASSWD, group)
                .unwrap_err()
                .starts_with(TAG_USERS_UNREADABLE));
        }
    }

    #[test]
    fn wifi_key_lengths_are_utf8_bytes_and_only_active_wifi_is_validated() {
        let mut profile = empty();
        profile.apply_network = Some(true);
        profile.wifi_enabled = Some(true);
        for valid in [
            "",
            "éééé",
            "😀😀",
            "12345678",
            "1234\"5678",
            "12345678 ",
            &"x".repeat(63),
            &"aF".repeat(32),
        ] {
            profile.wifi_key = s(valid);
            assert!(validate_profile(&profile).is_ok(), "{} bytes", valid.len());
        }
        for invalid in [
            "ééé",
            "1234567",
            "1234\\5678",
            " 12345678",
            "\t12345678",
            &"é".repeat(32),
            &"g".repeat(64),
            &"a".repeat(65),
        ] {
            profile.wifi_key = s(invalid);
            assert!(validate_profile(&profile)
                .unwrap_err()
                .starts_with(TAG_WIFI_KEY_INVALID));
        }
        profile.wifi_key = None;
        for (ssid, ok) in [
            (" My Net's ", true),
            ("My \"Net\"", false),
            ("My\\Net", false),
            ("0123456789abcdef0123456789abcdef", true),
            ("0123456789abcdef0123456789abcdefg", false),
            ("éééééééééééééééé", true),
            ("ééééééééééééééééé", false),
        ] {
            profile.wifi_ssid = s(ssid);
            match render_preset(&profile, false, &host()) {
                Ok(_) => assert!(ok, "{ssid}"),
                Err(e) => assert!(
                    !ok && e.starts_with("[AUTOCONFIG_WIFI_SSID_INVALID] "),
                    "{e}"
                ),
            }
        }
        profile.wifi_enabled = Some(false);
        assert!(validate_profile(&profile).is_ok());
        profile.wifi_enabled = Some(true);
        profile.apply_network = None;
        assert!(validate_profile(&profile).is_ok());
    }

    #[test]
    fn locale_syntax_is_not_an_availability_check() {
        let mut profile = empty();
        for locale in [
            "C.UTF-8",
            " zz_ZZ.UTF-8 ",
            "fil_PH.UTF-8",
            "de.UTF-8",
            "sr_RS@latin",
            "uz_UZ.UTF-8@cyrillic",
        ] {
            profile.locale = s(locale);
            assert!(render_preset(&profile, false, &host()).is_ok(), "{locale}");
        }
        for locale in [
            "C",
            "EN_us.UTF8",
            "de_DE@euro",
            "de_DE.UTF-8@euro",
            "sr_RS@",
            "sr_RS@Latin",
            "sr@latin",
            "sr_RS@latin.UTF-8",
            "en-US.UTF-8",
            "éé_US.UTF-8",
            "a_ZZ.UTF-8",
        ] {
            profile.locale = s(locale);
            assert!(validate_profile(&profile)
                .unwrap_err()
                .starts_with(TAG_LOCALE_INVALID));
        }
    }

    #[test]
    fn a_remote_configuration_may_come_with_local_accounts() {
        let mut c = with_keys("imager");
        c.user_password = s("pw");
        c.remote_config_url = s(" http://example.test/setup ");
        let out = render(&c);
        assert!(out.contains("PRESET_USER_NAME=\"imager\"\n"), "{out}");
        assert!(out.contains("PRESET_ROOT_PASSWORD=\"pw\"\n"), "{out}");
        assert!(
            out.contains("PRESET_CONFIGURATION=\"http://example.test/setup\"\n"),
            "{out}"
        );
    }

    #[test]
    fn the_resolved_profile_debug_hides_keys_and_secrets() {
        let mut c = empty();
        c.user_name = s("pi");
        c.root_password = s("SECRET-ROOT");
        let profile = ResolvedProfile::new(
            c,
            Some("ssh-ed25519 SECRETKEY".into()),
            Some("ssh-ed25519 SECRETUSER".into()),
            host(),
        )
        .unwrap();
        let shown = format!("{profile:?}");
        assert!(!shown.contains("SECRET"), "{shown}");
        assert!(shown.contains("root_keys_set: true"), "{shown}");
    }

    #[tokio::test]
    async fn a_key_download_that_fails_refuses_the_flash() {
        // Nothing listens there once the listener is gone.
        let gone = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let url = Some(format!("https://{gone}/keys"));
        let mut root = empty();
        root.root_password = s("pw");
        root.root_key_url = url.clone();
        let mut user = empty();
        user.user_name = s("pi");
        user.user_password = s("pw");
        user.user_key_url = url;
        let mut typed_user = user.clone();
        typed_user.user_name = None;
        for config in [root, user, typed_user] {
            match resolve_profile(config, Arc::new(FlashState::new())).await {
                Err(PrepError::Failed(e)) => {
                    assert!(e.starts_with("[SSH_KEYS_NETWORK] "), "{e}")
                }
                other => panic!("expected a refusal, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn a_cancel_stops_a_key_download_that_hangs() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut c = empty();
        c.root_password = s("pw");
        c.root_key_url = Some(format!("https://{}/keys", listener.local_addr().unwrap()));
        let state = Arc::new(FlashState::new());
        let running = tokio::spawn(resolve_profile(c, state.clone()));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(state.prep_stage(), Some("fetching_keys"));

        let started = Instant::now();
        state.cancel();
        assert_eq!(running.await.unwrap().err(), Some(PrepError::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(state.prep_stage(), None);
    }

    // Lines copied from armbian-firstlogin of 26.11 and of 26.08.
    pub(crate) const NEW_FIRSTLOGIN: &str = r#"#!/bin/bash
			YAML+="          password: |-\n"
	uid_max=$(awk '$1 == "UID_MAX" {print $2}' /etc/login.defs 2> /dev/null)
		if ! grep '^[a-zA-Z][a-zA-Z0-9_-]*$' <<< "$username" > /dev/null; then
"#;
    const OLD_FIRSTLOGIN: &str = r#"#!/bin/bash
		if [[ -n "${PRESET_NET_WIFI_KEY}" ]]; then         YAML+="          password: \"$PRESET_NET_WIFI_KEY\"\n" ; fi
	existing_user=$(awk -F: '$3 >= 1000 && $1 != "nobody" {print $1; exit}' /etc/passwd)
		if ! grep '^[a-zA-Z][a-zA-Z0-9]*$' <<< "$username" > /dev/null; then
"#;

    #[tokio::test]
    async fn an_older_script_in_the_image_gets_its_own_rules() {
        let dir = tempfile::tempdir().unwrap();
        let named = |name: &str| {
            let mut c = empty();
            c.user_name = s(name);
            c
        };
        let mut quoted = empty();
        quoted.apply_network = Some(true);
        quoted.wifi_enabled = Some(true);
        quoted.wifi_key = s("1234\"5678");
        let mut wifi_off = quoted.clone();
        wifi_off.wifi_enabled = Some(false);
        let nix = format!("{ROOT_PASSWD}{NOBODY_PASSWD}nix:x:60001:60001::/x:/bin/sh\n");
        let clean = format!("{ROOT_PASSWD}{NOBODY_PASSWD}");

        for (config, passwd, on_old) in [
            (
                named("jean-luc"),
                &clean,
                "[AUTOCONFIG_USER_NAME_OLD_IMAGE] ",
            ),
            (
                named("john_doe"),
                &clean,
                "[AUTOCONFIG_USER_NAME_OLD_IMAGE] ",
            ),
            (quoted, &clean, "[AUTOCONFIG_WIFI_KEY_OLD_IMAGE] "),
            (named("john"), &nix, "[AUTOCONFIG_EXISTING_USER] "),
            (named("john"), &clean, FAKE_RESOLVER_CALLED),
            (wifi_off, &clean, FAKE_RESOLVER_CALLED),
        ] {
            for (script, expected) in [
                (NEW_FIRSTLOGIN, FAKE_RESOLVER_CALLED),
                (OLD_FIRSTLOGIN, on_old),
            ] {
                let Some(rootfs) = fixture_rootfs(dir.path(), passwd, ROOT_GROUP, Some(script))
                else {
                    return;
                };
                let (disk, _) = disk_around(dir.path(), &rootfs, "disk.img");
                let raw = prep_error(&disk, &dir.path().join("work"), config.clone()).await;
                assert!(raw.starts_with(expected), "{raw}");
                match preflight_bare_profile(&rootfs, &config) {
                    Ok(()) => assert_eq!(expected, FAKE_RESOLVER_CALLED),
                    Err(e) => assert!(e.starts_with(expected), "{e}"),
                }
            }
        }
    }

    #[test]
    fn an_unreadable_script_gets_the_older_rules() {
        let mut c = empty();
        c.user_name = s("jean-luc");
        let missing = |_: &str| Err(WriteConfError::Ext4("missing".into()));
        let err = check_image(&c, Some("jean-luc"), missing).unwrap_err();
        assert!(err.starts_with(TAG_USER_NAME_OLD_IMAGE), "{err}");
    }

    #[test]
    fn a_full_disk_has_its_own_tag() {
        let full = || std::io::Error::from(ErrorKind::StorageFull);
        for failure in [
            io_failed("copy", full()),
            injection_error(WriteConfError::Io(full())),
        ] {
            assert!(failure.starts_with("[AUTOCONFIG_NO_SPACE] "), "{failure}");
        }
    }

    const KEY_LINE: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIDgv2rp6WIB7aAlusRYNNcc8UkSS4fZFJbEjajT7nI/n t\n";

    fn e2fs_tool(name: &str) -> Option<PathBuf> {
        [
            "/opt/homebrew/opt/e2fsprogs/sbin/",
            "/usr/local/opt/e2fsprogs/sbin/",
            "/sbin/",
            "/usr/sbin/",
        ]
        .iter()
        .map(|dir| PathBuf::from(format!("{dir}{name}")))
        .find(|p| p.exists())
    }

    /// A bare mkfs.ext4 rootfs with /root, the first-login marker and an /etc/passwd holding `taken`; None without e2fsprogs.
    const ROOT_PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\n";
    const ROOT_GROUP: &str = "root:x:0:\n";
    const NOBODY_PASSWD: &str = "nobody:x:65534:65534::/nonexistent:/usr/sbin/nologin\n";
    const KEYS_URL: &str = "https://example.test/keys";

    fn armbian_like_rootfs(dir: &Path, taken: &str) -> Option<PathBuf> {
        let passwd = format!("{ROOT_PASSWD}{taken}:x:1000:1000::/home/{taken}:/bin/bash\n");
        fixture_rootfs(dir, &passwd, ROOT_GROUP, Some(NEW_FIRSTLOGIN))
    }

    pub(crate) fn fixture_rootfs(
        dir: &Path,
        passwd: &str,
        group: &str,
        firstlogin: Option<&str>,
    ) -> Option<PathBuf> {
        let (mkfs, debugfs) = (e2fs_tool("mkfs.ext4")?, e2fs_tool("debugfs")?);
        let image = dir.join("rootfs.img");
        std::fs::File::create(&image)
            .unwrap()
            .set_len(64 << 20)
            .unwrap();
        assert!(std::process::Command::new(mkfs)
            .args(["-q", "-F", "-b", "4096"])
            .arg(&image)
            .status()
            .unwrap()
            .success());
        let passwd_file = dir.join("passwd");
        let group_file = dir.join("group");
        std::fs::write(&passwd_file, passwd).unwrap();
        std::fs::write(&group_file, group).unwrap();
        let marker = dir.join("marker");
        std::fs::write(&marker, firstlogin.unwrap_or_default()).unwrap();
        let script = dir.join("setup.debugfs");
        std::fs::write(
            &script,
            format!(
                "mkdir root\nsif root mode 040700\nmkdir etc\nwrite {p} etc/passwd\nwrite {g} etc/group\n\
                 mkdir usr\nmkdir usr/lib\nmkdir usr/lib/armbian\n{m}",
                p = passwd_file.display(),
                g = group_file.display(),
                m = if firstlogin.is_some() {
                    format!("write {} usr/lib/armbian/armbian-firstlogin\n", marker.display())
                } else {
                    String::new()
                }
            ),
        )
        .unwrap();
        assert!(std::process::Command::new(debugfs)
            .arg("-w")
            .arg("-f")
            .arg(&script)
            .arg(&image)
            .output()
            .unwrap()
            .status
            .success());
        Some(image)
    }

    fn debugfs_stat(image: &Path, path: &str) -> String {
        let out = std::process::Command::new(e2fs_tool("debugfs").unwrap())
            .arg("-R")
            .arg(format!("stat {path}"))
            .arg(image)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn keys_and_preset_land_root_only_in_a_bare_rootfs() {
        let dir = tempfile::tempdir().unwrap();
        let passwd = format!("{ROOT_PASSWD}{NOBODY_PASSWD}");
        let Some(image) = fixture_rootfs(dir.path(), &passwd, ROOT_GROUP, Some(NEW_FIRSTLOGIN))
        else {
            return;
        };
        let mut c = empty();
        c.user_name = s("pi");
        c.user_password = s("pw");
        c.root_key_url = s("https://github.com/r.keys");
        c.user_key_url = s("https://github.com/u.keys");
        let profile =
            ResolvedProfile::new(c, Some(KEY_LINE.into()), Some(KEY_LINE.into()), host()).unwrap();

        preflight_bare_profile(&image, &profile.config).unwrap();
        inject_into_bare_ext4_image(&image, &profile).unwrap();

        for (path, mode) in [
            (cfg::ROOT_SSH_DIR, "0700"),
            (cfg::ROOT_AUTHORIZED_KEYS, "0600"),
            (cfg::USER_KEYS_FILE, "0600"),
            (cfg::PRESET_PATH, "0600"),
        ] {
            let stat = debugfs_stat(&image, path);
            assert!(stat.contains(&format!("Mode:  {mode}")), "{path}: {stat}");
            assert!(
                stat.contains("User:     0   Group:     0"),
                "{path}: {stat}"
            );
        }
        let fsck = std::process::Command::new(e2fs_tool("e2fsck").unwrap())
            .arg("-fn")
            .arg(&image)
            .output()
            .unwrap();
        assert!(
            fsck.status.success(),
            "{}",
            String::from_utf8_lossy(&fsck.stdout)
        );
    }

    /// An MBR disk around `rootfs`, as a cached image looks, written to `name` in `dir`.
    fn disk_around(dir: &Path, rootfs: &Path, name: &str) -> (PathBuf, Vec<u8>) {
        let mut disk = vec![0u8; 1 << 20];
        disk[0x1be + 4] = 0x83;
        disk[0x1be + 8..0x1be + 12].copy_from_slice(&2048u32.to_le_bytes());
        disk[0x1be + 12..0x1be + 16].copy_from_slice(&((64u32 << 20) / 512).to_le_bytes());
        disk[510] = 0x55;
        disk[511] = 0xaa;
        disk.extend_from_slice(&std::fs::read(rootfs).unwrap());
        let path = dir.join(name);
        std::fs::write(&path, &disk).unwrap();
        (path, disk)
    }

    fn with_keys(user: &str) -> AutoconfigConfig {
        let mut config = empty();
        config.user_name = s(user);
        config.root_key_url = s(KEYS_URL);
        config.user_key_url = s(KEYS_URL);
        config
    }

    const FAKE_RESOLVER_CALLED: &str = "fake resolver called";

    async fn prep_error(source: &Path, temp_dir: &Path, config: AutoconfigConfig) -> String {
        let state = Arc::new(FlashState::new());
        let result = prepare_steps(
            source.into(),
            temp_dir.into(),
            config,
            true,
            state.clone(),
            |_, _| async { Err(PrepError::Failed(FAKE_RESOLVER_CALLED.into())) },
        )
        .await;
        assert_eq!(state.prep_stage(), None);
        match result {
            Err(PrepError::Failed(e)) => e,
            other => panic!("expected a refusal, got {:?}", other.map(|_| ())),
        }
    }

    #[tokio::test]
    async fn block_and_ufs_source_refusals_come_before_any_key_request() {
        let dir = tempfile::tempdir().unwrap();
        let Some(rootfs) = armbian_like_rootfs(dir.path(), "pi") else {
            return;
        };
        let (source, disk) = disk_around(dir.path(), &rootfs, "disk.img");
        let temp_dir = dir.path().join("work");

        let taken = prep_error(&source, &temp_dir, with_keys("PI")).await;
        assert!(taken.starts_with(TAG_USER_NAME_TAKEN), "{taken}");
        let existing = prep_error(&source, &temp_dir, with_keys("john")).await;
        assert!(existing.starts_with(TAG_EXISTING_USER), "{existing}");

        for (passwd, group, marker, expected) in [
            (ROOT_PASSWD, ROOT_GROUP, None, TAG_NOT_ARMBIAN),
            (
                ROOT_PASSWD,
                "broken group row",
                Some(NEW_FIRSTLOGIN),
                TAG_USERS_UNREADABLE,
            ),
            (
                ROOT_PASSWD,
                ROOT_GROUP,
                Some(NEW_FIRSTLOGIN),
                FAKE_RESOLVER_CALLED,
            ),
        ] {
            let rootfs = fixture_rootfs(dir.path(), passwd, group, marker).unwrap();
            let (path, _) = disk_around(dir.path(), &rootfs, "other.img");
            let error = prep_error(&path, &temp_dir, with_keys("john")).await;
            assert!(error.starts_with(expected), "{error}");
        }
        assert!(!temp_dir.exists(), "no working copy at any step");
        assert!(std::fs::read(&source).unwrap() == disk, "source untouched");
    }

    #[tokio::test]
    async fn account_preflight_is_repeated_on_the_private_copy() {
        let dir = tempfile::tempdir().unwrap();
        let Some(rootfs) =
            fixture_rootfs(dir.path(), ROOT_PASSWD, ROOT_GROUP, Some(NEW_FIRSTLOGIN))
        else {
            return;
        };
        let (source, _) = disk_around(dir.path(), &rootfs, "source.img");
        let occupied = armbian_like_rootfs(dir.path(), "pi").unwrap();
        let (replacement, _) = disk_around(dir.path(), &occupied, "replacement.img");
        let work = dir.path().join("work");
        let result = prepare_steps(
            source.clone(),
            work.clone(),
            with_keys("john"),
            true,
            Arc::new(FlashState::new()),
            |config, _| async {
                std::fs::copy(&replacement, &source).unwrap();
                ResolvedProfile::new(config, Some(KEY_LINE.into()), Some(KEY_LINE.into()), host())
                    .map_err(PrepError::Failed)
            },
        )
        .await;
        assert!(
            matches!(result, Err(PrepError::Failed(ref e)) if e.starts_with(TAG_EXISTING_USER))
        );
        assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
        assert!(std::fs::read(&source).unwrap() == std::fs::read(&replacement).unwrap());
    }

    #[tokio::test]
    #[ignore = "requires ARMBIAN_TEST_IMAGE and a new ARMBIAN_TEST_OUTPUT path for an offline QEMU run"]
    async fn prepare_opt_in_qemu_fixture() {
        let source =
            PathBuf::from(std::env::var_os("ARMBIAN_TEST_IMAGE").expect("set ARMBIAN_TEST_IMAGE"));
        let output = PathBuf::from(
            std::env::var_os("ARMBIAN_TEST_OUTPUT").expect("set ARMBIAN_TEST_OUTPUT"),
        );
        assert!(
            source
                .symlink_metadata()
                .expect("input must exist")
                .is_file(),
            "input must be a plain regular file"
        );
        let temp = tempfile::tempdir().unwrap();
        let mut config = empty();
        config.user_name = s("imagerproof");
        config.user_password = s("imager-fixture-only");
        config.root_password = config.user_password.clone();
        config.locale = s("C.UTF-8");
        config.timezone = s("Etc/UTC");
        let copy = prepare_flash_copy(
            source,
            temp.path().join("prep"),
            config,
            true,
            Arc::new(FlashState::new()),
        )
        .await
        .expect("production profile preparation failed");
        let preset = read_rootfs_file_capped(copy.path(), cfg::PRESET_PATH, 4096).unwrap();
        let preset = std::str::from_utf8(&preset).unwrap();
        assert!(preset.contains("PRESET_USER_NAME=\"imagerproof\"\n"));
        assert!(preset.contains("PRESET_LOCALE=\"C.UTF-8\"\n"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(cfg::FILE_MODE);
        }
        let mut output = options
            .open(output)
            .expect("output must be a new regular file");
        let mut input = std::fs::File::open(copy.path()).unwrap();
        std::io::copy(&mut input, &mut output).expect("write QEMU fixture");
        output.sync_all().expect("flush QEMU fixture");
    }

    #[test]
    fn working_copy_never_touches_the_source() {
        let dir = test_scratch_dir("wc-test");
        let temp_dir = dir.join("work");
        let source = dir.join("source.img");
        let original = vec![0x5au8; 64 * 1024];
        std::fs::write(&source, &original).unwrap();

        let result = prepare_tracked(&source, &temp_dir, &resolved(), false, &FlashState::new());

        match result {
            Err(PrepError::Failed(e)) => assert!(e.starts_with("[AUTOCONFIG_FAILED] "), "{e}"),
            _ => panic!("a non-ext4 image must be refused"),
        }
        assert_eq!(std::fs::read(&source).unwrap(), original);
        assert!(!temp_dir.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn resolved() -> ResolvedProfile {
        ResolvedProfile::new(profile(), None, None, host()).unwrap()
    }

    fn profile() -> AutoconfigConfig {
        let mut config = empty();
        config.locale = Some("en_US.UTF-8".to_string());
        config
    }

    #[test]
    fn a_cancel_before_prep_makes_no_copy() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.img");
        std::fs::write(&source, b"image").unwrap();
        let temp_dir = dir.path().join("work");
        let state = FlashState::new();
        state
            .is_cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);

        let result = prepare_tracked(&source, &temp_dir, &resolved(), false, &state);

        assert_eq!(result.err(), Some(PrepError::Cancelled));
        assert!(!temp_dir.exists());
        assert_eq!(state.prep_stage(), None);
    }

    #[tokio::test]
    async fn a_rejected_raw_layout_never_resolves_keys_or_opens_a_working_copy() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.img");
        std::fs::write(&source, vec![0x5au8; 64 * 1024]).unwrap();
        let temp_dir = dir.path().join("work");
        let state = Arc::new(FlashState::new());

        let result = prepare_steps(
            source,
            temp_dir.clone(),
            with_keys("pi"),
            false,
            state.clone(),
            |_, _| async { panic!("invalid raw layout must not resolve keys") },
        )
        .await;

        assert!(matches!(result, Err(PrepError::Failed(_))));
        assert_eq!(state.prep_stage(), None);
        assert!(!temp_dir.exists());
    }

    #[cfg(unix)]
    #[test]
    fn working_copy_is_owner_only_before_the_preset_lands() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.img");
        std::fs::write(&source, b"image").unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o644)).unwrap();
        let temp_dir = dir.path().join("work");

        let copy = create_private_copy(&source, &temp_dir).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(copy.path()), config::autoconfig::FILE_MODE);
        assert_eq!(mode(&temp_dir), config::autoconfig::DIR_MODE);
        assert_eq!(mode(&source), 0o644, "the source keeps its own mode");
        drop(copy);
        assert_eq!(std::fs::read_dir(&temp_dir).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_temp_dir_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.img");
        std::fs::write(&source, b"image").unwrap();
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let link = dir.path().join("work");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        let linked = create_private_copy(&source, &link).err().unwrap();
        assert!(linked.starts_with("[AUTOCONFIG_FAILED] "), "{linked}");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    #[test]
    fn the_startup_sweep_removes_only_stale_copies_in_its_dir() {
        let dir = tempfile::tempdir().unwrap();
        let temp_dir = dir.path().join("work");
        std::fs::create_dir_all(temp_dir.join("nested")).unwrap();
        let ours = temp_dir.join(format!("{}.1.img", std::process::id()));
        let junk = temp_dir.join("leftover.img");
        let fresh = temp_dir.join("fresh.img");
        let nested = temp_dir.join("nested").join("1.1.img");
        let outside = dir.path().join("1.1.img");
        for path in [&ours, &junk, &fresh, &nested, &outside] {
            std::fs::write(path, b"PRESET_USER_PASSWORD=x").unwrap();
        }
        filetime::set_file_mtime(&junk, filetime::FileTime::zero()).unwrap();
        #[cfg(unix)]
        let dead = {
            let dead = temp_dir.join(format!("{}.1.img", i32::MAX));
            std::fs::write(&dead, b"x").unwrap();
            dead
        };

        let removed = sweep_stale_working_copies(&temp_dir);
        assert!(ours.exists(), "a copy of this process is in use");
        assert!(!junk.exists());
        assert!(fresh.exists(), "no owner pid and still recent");
        assert!(
            nested.exists() && outside.exists(),
            "nothing outside the dir itself"
        );
        #[cfg(unix)]
        {
            assert!(!dead.exists(), "the process that made it is gone");
            assert_eq!(removed, 2);
        }
        #[cfg(not(unix))]
        assert_eq!(removed, 1);
    }

    #[test]
    fn a_custom_image_is_checked_before_any_copy() {
        let dir = test_scratch_dir("wc-marker");
        let temp_dir = dir.join("work");
        let source = dir.join("custom.img");
        let original = vec![0x5au8; 64 * 1024];
        std::fs::write(&source, &original).unwrap();
        let mut config = empty();
        config.root_password = Some("secret".to_string());
        let profile = ResolvedProfile::new(config, None, None, host()).unwrap();

        let err = match prepare_tracked(&source, &temp_dir, &profile, true, &FlashState::new()) {
            Err(PrepError::Failed(e)) => e,
            other => panic!("expected a refusal, got {:?}", other.map(|_| ())),
        };

        assert!(err.contains("ext4"), "{err}");
        assert!(!temp_dir.exists(), "the refusal comes before the copy");
        assert_eq!(std::fs::read(&source).unwrap(), original);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An MBR disk with an ext4 boot partition and a larger LUKS rootfs; None without e2fsprogs.
    fn luks_disk(dir: &Path) -> Option<PathBuf> {
        const BOOT_BYTES: u64 = 64 << 20;
        const ROOT_BYTES: u64 = 65 << 20;
        let mkfs = e2fs_tool("mkfs.ext4")?;
        let boot = dir.join("boot.img");
        std::fs::File::create(&boot)
            .unwrap()
            .set_len(BOOT_BYTES)
            .unwrap();
        assert!(std::process::Command::new(mkfs)
            .args(["-q", "-F", "-b", "4096"])
            .arg(&boot)
            .status()
            .unwrap()
            .success());
        let (path, mut disk) = disk_around(dir, &boot, "luks.img");
        let root_sector = (disk.len() / 512) as u32;
        disk[0x1ce + 4] = 0x83;
        disk[0x1ce + 8..0x1ce + 12].copy_from_slice(&root_sector.to_le_bytes());
        disk[0x1ce + 12..0x1ce + 16].copy_from_slice(&((ROOT_BYTES / 512) as u32).to_le_bytes());
        disk.extend_from_slice(b"LUKS\xba\xbe");
        disk.resize((u64::from(root_sector) * 512 + ROOT_BYTES) as usize, 0);
        std::fs::write(&path, disk).unwrap();
        Some(path)
    }

    #[test]
    fn an_image_that_ignores_a_boot_preset_is_refused_before_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        let Some(source) = luks_disk(dir.path()) else {
            return;
        };
        let temp_dir = dir.path().join("work");
        let profile = ResolvedProfile::new(with_keys("pi"), None, None, host()).unwrap();
        let result = prepare_tracked(&source, &temp_dir, &profile, true, &FlashState::new());
        let Err(PrepError::Failed(refused)) = result else {
            panic!("expected a refusal");
        };
        assert!(refused.starts_with("[AUTOCONFIG_FAILED] "), "{refused}");
        assert!(!temp_dir.exists());
    }

    #[test]
    fn a_luks_image_gets_the_preset_and_the_keys_on_its_boot_partition() {
        let dir = tempfile::tempdir().unwrap();
        let Some(source) = luks_disk(dir.path()) else {
            return;
        };
        write_file_into_boot_partition(&source, cfg::BOOT_PRESET_SUPPORTED, b"1\n", 0o644).unwrap();
        let before = std::fs::read(&source).unwrap();
        let keys = || Some(KEY_LINE.to_string());
        let profile = ResolvedProfile::new(with_keys("pi"), keys(), keys(), host()).unwrap();

        let copy = prepare_tracked(
            &source,
            &dir.path().join("work"),
            &profile,
            true,
            &FlashState::new(),
        )
        .unwrap();

        let boot = dir.path().join("written.img");
        std::fs::write(
            &boot,
            &std::fs::read(copy.path()).unwrap()[1 << 20..65 << 20],
        )
        .unwrap();
        let preset = read_bare_ext4_file_capped(&boot, "/armbian-preset.conf", 4096).unwrap();
        let preset = String::from_utf8(preset).unwrap();
        assert!(preset.contains("PRESET_USER_NAME=\"pi\"\n"), "{preset}");
        assert!(!preset.contains(KEYS_URL), "{preset}");
        assert!(preset.contains(cfg::ROOT_AUTHORIZED_KEYS), "{preset}");
        assert!(
            std::fs::read(&source).unwrap() == before,
            "source untouched"
        );
    }

    #[test]
    #[cfg(unix)]
    fn sourcing_the_boot_preset_writes_the_exact_keys_root_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let keys = "ssh-ed25519 AAAA== it's \"me\" $HOME `id` \\ !x %s\nssh-rsa BBBB= two\n";
        let some = || Some(keys.to_string());
        let profile = ResolvedProfile::new(with_keys("pi"), some(), some(), host()).unwrap();
        let preset = profile.render_for_boot_partition().unwrap();
        assert!(preset.contains("PRESET_USER_KEY=\"file:///root/.imager-user-authorized-keys\"\n"));
        let script = dir.path().join("preset");
        let here = format!(" {}/", dir.path().display());
        std::fs::write(&script, preset.replace(" /root/", &here)).unwrap();
        for _ in 0..2 {
            let run = std::process::Command::new("bash")
                .args(["-c", ". \"$1\"", "_"])
                .arg(&script)
                .output()
                .unwrap();
            assert!(run.status.success() && run.stderr.is_empty(), "{run:?}");
        }
        for file in [".ssh/authorized_keys", ".imager-user-authorized-keys"] {
            let path = dir.path().join(file);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), keys);
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let ssh = dir.path().join(".ssh").metadata().unwrap();
        assert_eq!(ssh.permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn boot_marker_verdicts_refuse_old_images_and_read_errors() {
        assert!(boot_marker_verdict(Ok(true)).is_ok());
        for probe in [
            Ok(false),
            Err(WriteConfError::NoBootPartition("x".into())),
            Err(WriteConfError::Io(std::io::Error::other("boom"))),
        ] {
            let refused = boot_marker_verdict(probe).unwrap_err();
            assert!(refused.starts_with("[AUTOCONFIG_FAILED] "), "{refused}");
        }
    }

    #[test]
    fn a_directory_is_never_probed_as_an_image() {
        let dir = test_scratch_dir("wc-marker-dir");
        assert!(matches!(
            has_firstlogin_marker(&dir),
            Err(WriteConfError::UnsupportedImage(_))
        ));
        assert!(find_destination(&dir.join("missing.img")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn marker_verdicts_keep_missing_apart_from_read_errors() {
        assert!(marker_verdict(Ok(true)).is_ok());
        let missing = marker_verdict(Ok(false)).unwrap_err();
        assert!(missing.starts_with(TAG_NOT_ARMBIAN), "{missing}");
        let no_ext4 = marker_verdict(Err(WriteConfError::NoExt4Rootfs("x".into()))).unwrap_err();
        assert!(no_ext4.starts_with("[AUTOCONFIG_FAILED] "), "{no_ext4}");
        let io =
            marker_verdict(Err(WriteConfError::Io(std::io::Error::other("boom")))).unwrap_err();
        assert!(io.starts_with("[AUTOCONFIG_FAILED] "), "{io}");
        assert!(io.contains("Failed to read"), "{io}");
    }

    #[tokio::test]
    async fn every_other_preparation_failure_carries_the_general_tag() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        let missing = dir.path().join("missing.img");
        let work = dir.path().join("work");
        for failure in [
            create_private_copy(&missing, &work).err().unwrap(),
            create_private_copy(&file, &file.join("work"))
                .err()
                .unwrap(),
            injection_error(WriteConfError::Ext4("boom".into())),
            injection_error(WriteConfError::ValidationFailed("boom".into())),
            blocking::<()>(|| panic!("boom"))
                .await
                .unwrap_err()
                .into_flash_error(),
            prep_error(&missing, &work, empty()).await,
        ] {
            assert!(failure.starts_with("[AUTOCONFIG_FAILED] "), "{failure}");
        }
    }

    #[test]
    fn debug_output_never_shows_secrets() {
        let mut config = empty();
        config.wifi_key = Some("SECRET-WIFI".to_string());
        config.root_password = Some("SECRET-ROOT".to_string());
        config.user_password = Some("SECRET-USER".to_string());
        config.root_key_url = Some("https://SECRET/keys".to_string());
        config.remote_config_url = Some("https://SECRET/conf".to_string());
        config.user_name = Some("SECRET-NAME".to_string());
        let shown = format!("{config:?}");
        assert!(!shown.contains("SECRET"), "{shown}");
        assert!(shown.contains("wifi_key_set: true"));
    }
}
