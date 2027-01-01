// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Looks up the public SSH keys a profile's key source serves, and fetches them at flash time to write into the image.

use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::config::ssh_keys as cfg;
use crate::errors::{AppError, ErrorCode};
use crate::{log_info, log_warn};

const MODULE: &str = "ssh_keys";

/// Only the code: a detail ends in the logs, and the link, the account and the body are private.
fn refusal(code: ErrorCode) -> AppError {
    AppError::new(code, "")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SshKeySource {
    Github,
    Url,
}

impl SshKeySource {
    fn log_label(self) -> &'static str {
        match self {
            SshKeySource::Github => "github",
            SshKeySource::Url => "link",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyInfo {
    pub key_type: String,
    /// Short label as `ssh-keygen -l` prints it, e.g. `ED25519`
    pub label: String,
    pub comment: Option<String>,
    /// `SHA256:<base64 without padding>`, as `ssh-keygen -l` prints it
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshKeyLookup {
    /// Every valid key served; `keys` lists at most `MAX_KEYS` of them
    pub total: usize,
    pub keys: Vec<SshKeyInfo>,
}

/// GitHub logins: ASCII alphanumerics and single inner hyphens.
pub fn is_valid_github_username(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= cfg::GITHUB_USERNAME_MAX_CHARS
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// Accept only an absolute https URL with a host and no credentials; browsers and curl disagree on a backslash.
pub fn parse_key_url(value: &str) -> Option<Url> {
    if value.len() > cfg::URL_MAX_CHARS
        || value
            .chars()
            .any(|c| c == '\\' || c.is_whitespace() || c.is_control() || is_bidi_control(c))
    {
        return None;
    }
    // The URL parser would read "https:///x" or "https:host" as having a host; require one written out.
    let prefix = format!("{}://", cfg::REQUIRED_SCHEME);
    let authority = value
        .get(..prefix.len())
        .filter(|p| p.eq_ignore_ascii_case(&prefix))
        .map(|_| &value[prefix.len()..])?;
    let authority = authority.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let url = Url::parse(value).ok()?;
    is_credential_free_https(&url).then_some(url)
}

fn is_credential_free_https(url: &Url) -> bool {
    url.scheme() == cfg::REQUIRED_SCHEME
        && url.host_str().is_some_and(|h| !h.is_empty())
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn source_url(source: SshKeySource, value: &str) -> Option<Url> {
    let value = value.trim();
    match source {
        SshKeySource::Github => is_valid_github_username(value)
            .then(|| format!("{}{value}{}", cfg::GITHUB_KEYS_BASE, cfg::KEYS_SUFFIX)),
        SshKeySource::Url => return parse_key_url(value),
    }
    .and_then(|s| Url::parse(&s).ok())
}

/// SHA256 fingerprint of a key blob, formatted like `ssh-keygen -l`.
pub fn fingerprint(blob: &[u8]) -> String {
    let digest = Sha256::digest(blob);
    format!(
        "{}{}",
        cfg::FINGERPRINT_PREFIX,
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(digest)
    )
}

fn wire_string<'a>(remaining: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, payload) = remaining.split_at_checked(std::mem::size_of::<u32>())?;
    let length = u32::from_be_bytes(length.try_into().ok()?) as usize;
    let (value, rest) = payload.split_at_checked(length)?;
    *remaining = rest;
    Some(value)
}

fn positive_mpint(field: &[u8]) -> bool {
    match field {
        [0, second, ..] => *second >= 0x80,
        [first, ..] => (1..0x80).contains(first),
        [] => false,
    }
}

fn validate_key_blob(key_type: &str, mut fields: &[u8]) -> Option<()> {
    if wire_string(&mut fields)? != key_type.as_bytes() {
        return None;
    }
    let security_key = match key_type {
        "ssh-rsa" => {
            if !positive_mpint(wire_string(&mut fields)?)
                || !positive_mpint(wire_string(&mut fields)?)
            {
                return None;
            }
            false
        }
        "ssh-ed25519" | "sk-ssh-ed25519@openssh.com" => {
            if wire_string(&mut fields)?.len() != cfg::ED25519_PUBLIC_KEY_BYTES {
                return None;
            }
            key_type != "ssh-ed25519"
        }
        _ => {
            let (curve, length, security_key) = match key_type {
                "ecdsa-sha2-nistp256" => (b"nistp256", cfg::ECDSA_P256_POINT_BYTES, false),
                "ecdsa-sha2-nistp384" => (b"nistp384", cfg::ECDSA_P384_POINT_BYTES, false),
                "ecdsa-sha2-nistp521" => (b"nistp521", cfg::ECDSA_P521_POINT_BYTES, false),
                "sk-ecdsa-sha2-nistp256@openssh.com" => {
                    (b"nistp256", cfg::ECDSA_P256_POINT_BYTES, true)
                }
                _ => return None,
            };
            if wire_string(&mut fields)? != curve {
                return None;
            }
            let point = wire_string(&mut fields)?;
            if point.len() != length || point.first() != Some(&cfg::ECDSA_UNCOMPRESSED_POINT) {
                return None;
            }
            security_key
        }
    };
    if security_key {
        let application = wire_string(&mut fields)?;
        if application.is_empty() || application.contains(&0) {
            return None;
        }
    }
    fields.is_empty().then_some(())
}

fn sanitize_comment(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && !is_bidi_control(*c))
        .collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.chars().take(cfg::COMMENT_MAX_CHARS).collect())
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn next_token(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    Some(match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, ""),
    })
}

struct ParsedKey<'a> {
    key_type: &'a str,
    label: &'static str,
    blob: Vec<u8>,
    comment: Option<String>,
}

fn is_blank_or_comment(line: &str) -> bool {
    line.is_empty() || line.starts_with('#')
}

fn parse_key(line: &str) -> Option<ParsedKey<'_>> {
    let line = line.trim();
    if is_blank_or_comment(line) {
        return None;
    }
    let (key_type, rest) = next_token(line)?;
    let label = cfg::KEY_TYPES
        .iter()
        .find(|(t, _)| *t == key_type)
        .map(|(_, l)| *l)?;
    let (encoded, comment) = next_token(rest)?;
    let blob = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    validate_key_blob(key_type, &blob)?;
    Some(ParsedKey {
        key_type,
        label,
        blob,
        comment: sanitize_comment(comment),
    })
}

impl ParsedKey<'_> {
    fn into_info(self) -> SshKeyInfo {
        SshKeyInfo {
            key_type: self.key_type.to_string(),
            label: self.label.to_string(),
            comment: self.comment,
            fingerprint: fingerprint(&self.blob),
        }
    }
}

/// Parse one `type base64 [comment]` line; anything else (options, other types) yields None.
#[cfg(test)]
fn parse_key_line(line: &str) -> Option<SshKeyInfo> {
    parse_key(line).map(ParsedKey::into_info)
}

/// The one parser behind the editor check and the flash; lines that hold no key are skipped.
fn parse_body(body: &[u8]) -> Result<Vec<ParsedKey<'_>>, AppError> {
    let mut keys = Vec::new();
    let mut skipped = 0;
    for line in body.split(|b| *b == b'\n') {
        // Checked line by line, so one stray byte does not hide the keys around it.
        let line = std::str::from_utf8(line);
        if line.is_ok_and(|l| is_blank_or_comment(l.trim())) {
            continue;
        }
        match line.ok().and_then(parse_key) {
            Some(key) => keys.push(key),
            None => skipped += 1,
        }
    }
    if skipped > 0 {
        log_warn!(MODULE, "Skipped {skipped} lines that are not a public key");
    }
    match (keys.is_empty(), skipped) {
        (false, _) => Ok(keys),
        (true, 0) => Err(refusal(ErrorCode::SshKeysNone)),
        (true, _) => Err(refusal(ErrorCode::SshKeysInvalidKey)),
    }
}

/// An authorized_keys body rebuilt line by line from parsed keys, plus the key count; refusals as [`parse_body`].
pub fn authorized_keys(body: &[u8]) -> Result<(String, usize), AppError> {
    let keys = parse_body(body)?;
    let mut out = String::new();
    for key in &keys {
        out.push_str(key.key_type);
        out.push(' ');
        out.push_str(&base64::engine::general_purpose::STANDARD.encode(&key.blob));
        if let Some(comment) = &key.comment {
            out.push(' ');
            out.push_str(comment);
        }
        out.push('\n');
    }
    Ok((out, keys.len()))
}

/// Parse a keys body into the lookup result; refusals as [`parse_body`], so the editor never accepts what the flash refuses.
pub fn parse_keys(body: &[u8]) -> Result<SshKeyLookup, AppError> {
    let keys = parse_body(body)?;
    let total = keys.len();
    let keys = keys
        .into_iter()
        .take(cfg::MAX_KEYS)
        .map(ParsedKey::into_info)
        .collect();
    Ok(SshKeyLookup { total, keys })
}

pub fn append_capped(buf: &mut Vec<u8>, chunk: &[u8], cap: usize) -> Result<(), AppError> {
    if buf.len().saturating_add(chunk.len()) > cap {
        return Err(refusal(ErrorCode::SshKeysTooLarge));
    }
    buf.extend_from_slice(chunk);
    Ok(())
}

fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > cfg::MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if !is_credential_free_https(attempt.url()) {
            attempt.error("redirect to an invalid SSH keys URL")
        } else {
            attempt.follow()
        }
    })
}

async fn fetch_body(url: Url) -> Result<Vec<u8>, AppError> {
    let client = crate::utils::client_builder(Duration::from_secs(cfg::TIMEOUT_SECS))
        .redirect(redirect_policy())
        .build()
        .map_err(|_| refusal(ErrorCode::SshKeysNetwork))?;
    let mut response = client.get(url).send().await.map_err(|e| {
        log_warn!(
            MODULE,
            "Request failed: timeout={} redirect={}",
            e.is_timeout(),
            e.is_redirect()
        );
        refusal(ErrorCode::SshKeysNetwork)
    })?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(refusal(ErrorCode::SshKeysNotFound));
    }
    if !status.is_success() {
        log_warn!(MODULE, "Unexpected status {}", status.as_u16());
        return Err(refusal(ErrorCode::SshKeysNetwork));
    }
    if response
        .content_length()
        .is_some_and(|len| len > cfg::MAX_BODY_BYTES as u64)
    {
        return Err(refusal(ErrorCode::SshKeysTooLarge));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| refusal(ErrorCode::SshKeysNetwork))?
    {
        append_capped(&mut body, &chunk, cfg::MAX_BODY_BYTES)?;
    }
    Ok(body)
}

/// Log label of the forge or link a key URL points at; never the URL itself.
pub fn url_kind(url: &str) -> &'static str {
    let url = url.trim();
    let source = if url.starts_with(cfg::GITHUB_KEYS_BASE) {
        SshKeySource::Github
    } else {
        SshKeySource::Url
    };
    source.log_label()
}

/// Fetch a profile's key URL and rebuild it as an authorized_keys body with its key count; its errors are codes only.
pub async fn fetch_authorized_keys(url: &str) -> Result<(String, usize), AppError> {
    let url = parse_key_url(url.trim()).ok_or_else(|| refusal(ErrorCode::SshKeysInvalidInput))?;
    authorized_keys(&fetch_body(url).await?)
}

/// Its errors are codes only; logs carry the source kind and outcome, never the URL or the body.
pub async fn lookup(source: SshKeySource, value: &str) -> Result<SshKeyLookup, AppError> {
    let kind = source.log_label();
    let result = match source_url(source, value) {
        Some(url) => fetch_body(url).await.and_then(|body| parse_keys(&body)),
        None => Err(refusal(ErrorCode::SshKeysInvalidInput)),
    };
    match &result {
        Ok(found) => log_info!(
            MODULE,
            "SSH key lookup: source={kind}, {} keys",
            found.total
        ),
        Err(e) => log_warn!(MODULE, "SSH key lookup: source={kind}, {e}"),
    }
    result
}

#[cfg(test)]
#[path = "../../tests/backend/ssh_keys.rs"]
mod tests;
