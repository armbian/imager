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
            match (verbatim(&config.wifi_ssid), verbatim(&config.wifi_key)) {
                (Some(ssid), None) => push_value(
                    &mut out,
                    "PRESET_NET_WIFI_SSID",
                    Some(&format!("{ssid}{}", cfg::OPEN_WIFI_SUFFIX)),
                ),
                (ssid, key) => {
                    push_value(&mut out, "PRESET_NET_WIFI_SSID", ssid);
                    push_value(&mut out, "PRESET_NET_WIFI_KEY", key);
                }
            }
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
#[path = "../../tests/backend/autoconfig/mod.rs"]
pub(crate) mod tests;
