// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Looks up the public SSH keys a profile's key source serves, and fetches them at flash time to write into the image.

use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::config::ssh_keys as cfg;
use crate::{log_info, log_warn};

const MODULE: &str = "ssh_keys";

pub const TAG_INVALID_INPUT: &str = "[SSH_KEYS_INVALID_INPUT]";
pub const TAG_NOT_FOUND: &str = "[SSH_KEYS_NOT_FOUND]";
pub const TAG_NONE: &str = "[SSH_KEYS_NONE]";
pub const TAG_TOO_LARGE: &str = "[SSH_KEYS_TOO_LARGE]";
pub const TAG_NETWORK: &str = "[SSH_KEYS_NETWORK]";
/// The key source served something, but no plain public key (twin in errorUtils.ts).
pub const TAG_INVALID_KEY: &str = "[SSH_KEYS_INVALID_KEY]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SshKeySource {
    Github,
    Gitlab,
    Url,
}

impl SshKeySource {
    fn log_label(self) -> &'static str {
        match self {
            SshKeySource::Github => "github",
            SshKeySource::Gitlab => "gitlab",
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

/// GitLab usernames: ASCII alphanumerics plus `.`, `_`, `-`, starting alphanumeric, not ending in `.`.
pub fn is_valid_gitlab_username(name: &str) -> bool {
    name.len() <= cfg::GITLAB_USERNAME_MAX_CHARS
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !name.ends_with('.')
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
        SshKeySource::Gitlab => is_valid_gitlab_username(value)
            .then(|| format!("{}{value}{}", cfg::GITLAB_KEYS_BASE, cfg::KEYS_SUFFIX)),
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
fn parse_body(body: &[u8]) -> Result<Vec<ParsedKey<'_>>, String> {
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
        (true, 0) => Err(TAG_NONE.to_string()),
        (true, _) => Err(TAG_INVALID_KEY.to_string()),
    }
}

/// An authorized_keys body rebuilt line by line from parsed keys, plus the key count; refusals as [`parse_body`].
pub fn authorized_keys(body: &[u8]) -> Result<(String, usize), String> {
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
pub fn parse_keys(body: &[u8]) -> Result<SshKeyLookup, String> {
    let keys = parse_body(body)?;
    let total = keys.len();
    let keys = keys
        .into_iter()
        .take(cfg::MAX_KEYS)
        .map(ParsedKey::into_info)
        .collect();
    Ok(SshKeyLookup { total, keys })
}

pub fn append_capped(buf: &mut Vec<u8>, chunk: &[u8], cap: usize) -> Result<(), String> {
    if buf.len().saturating_add(chunk.len()) > cap {
        return Err(TAG_TOO_LARGE.to_string());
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

async fn fetch_body(url: Url) -> Result<Vec<u8>, String> {
    let client = crate::utils::client_builder(Duration::from_secs(cfg::TIMEOUT_SECS))
        .redirect(redirect_policy())
        .build()
        .map_err(|_| TAG_NETWORK.to_string())?;
    let mut response = client.get(url).send().await.map_err(|e| {
        log_warn!(
            MODULE,
            "Request failed: timeout={} redirect={}",
            e.is_timeout(),
            e.is_redirect()
        );
        TAG_NETWORK.to_string()
    })?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(TAG_NOT_FOUND.to_string());
    }
    if !status.is_success() {
        log_warn!(MODULE, "Unexpected status {}", status.as_u16());
        return Err(TAG_NETWORK.to_string());
    }
    if response
        .content_length()
        .is_some_and(|len| len > cfg::MAX_BODY_BYTES as u64)
    {
        return Err(TAG_TOO_LARGE.to_string());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| TAG_NETWORK.to_string())?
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
    } else if url.starts_with(cfg::GITLAB_KEYS_BASE) {
        SshKeySource::Gitlab
    } else {
        SshKeySource::Url
    };
    source.log_label()
}

/// Fetch a profile's key URL and rebuild it as an authorized_keys body with its key count; errors are `TAG_*` codes.
pub async fn fetch_authorized_keys(url: &str) -> Result<(String, usize), String> {
    let url = parse_key_url(url.trim()).ok_or_else(|| TAG_INVALID_INPUT.to_string())?;
    authorized_keys(&fetch_body(url).await?)
}

/// Errors are the `TAG_*` codes only; logs carry the source kind and outcome, never the URL or the body.
pub async fn lookup(source: SshKeySource, value: &str) -> Result<SshKeyLookup, String> {
    let kind = source.log_label();
    let result = match source_url(source, value) {
        Some(url) => fetch_body(url).await.and_then(|body| parse_keys(&body)),
        None => Err(TAG_INVALID_INPUT.to_string()),
    };
    match &result {
        Ok(found) => log_info!(
            MODULE,
            "SSH key lookup: source={kind}, {} keys",
            found.total
        ),
        Err(code) => log_warn!(MODULE, "SSH key lookup: source={kind}, {code}"),
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // Throwaway keys made with ssh-keygen; fingerprints are its `-lf` output.
    const ED25519: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIDgv2rp6WIB7aAlusRYNNcc8UkSS4fZFJbEjajT7nI/n test@ed25519";
    const ED25519_FP: &str = "SHA256:0Ueb+rQgTcN0PKZiNVtI5OjAqGow2RBgmUoIF3bOZTo";
    const RSA: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAAgQDicsYwXdzcSMbvx3LHnkKbU/3QrUUrkbKymDOqdy4FJEYlqnKKciUhUozNJutCZmO0BlhbgDhXiZucyR8QU7epjiYNcISI+JD88YkiWpefVxCwlFKGaYyqX9Rq681uegAKLb2IlhpWlq+B1CtFhh3HPJMD7EkJDiDDsDBaLAcvmQ== rsa key";
    const RSA_FP: &str = "SHA256:lzPSX6CICuM+e5rnLCuAbffCIE3a/kPe4OZ99yHO5Wg";
    const P256: &str = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBDx8B00Or/gXBID3SN1xQB6Q+A9GMktYnpvtEbq8nJI6E9ssh7gYUDkvIXXtO/VA53e4tMy4JWrzEt1mLYczJnw= p256";
    const P256_FP: &str = "SHA256:DwIEu+IH+TB6cEElbWgdAkg0XydmADATgaMpctjZT8E";
    const P384: &str = "ecdsa-sha2-nistp384 AAAAE2VjZHNhLXNoYTItbmlzdHAzODQAAAAIbmlzdHAzODQAAABhBMMPMvSEDS+mY7wpOkgNSWOATHa+oEh6RE8l207+fTMyaSDZVsmyqmybRB0bZwoSWZz3ZZifCJrhaw6zkn+r94lqZtS2uzeQ85245y1/7PsiIF1xeAYfjzJX3DD64LpBuQ==";
    const P384_FP: &str = "SHA256:IP84ButayjXEDzqrpHl//7UDRcXq+EhqAdV1LHvSZ30";
    const P521: &str = "ecdsa-sha2-nistp521 AAAAE2VjZHNhLXNoYTItbmlzdHA1MjEAAAAIbmlzdHA1MjEAAACFBAE92Pc2goU5xCOWSrM0f11ahEjZX5JKdZ0YYJ1avzfTpB2YA0vFMh820hIlYegsUlWj5ka/V+O2sL7ySwtxQX/i3ADUOuQRuCANWsn230mrvEyObOZhowxlvXW4FFQ5E6LSZGyA2+duP1BnkloQDe6Vm4T2t7qJ2pxfM6dH209XEjmULQ== p521";
    const P521_FP: &str = "SHA256:7m8VPdf4x/UbP/KDYzf12fcc3pFfQp1Lz/XtvFK276s";
    const SK_ED25519: &str = "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4fAAAABHNzaDo= yubi";
    const SK_ED25519_FP: &str = "SHA256:/p0CbeE3dk2SyW1OXXsThGc12ezDVD8eGw2/vtztDfk";
    const SK_ECDSA: &str = "sk-ecdsa-sha2-nistp256@openssh.com AAAAInNrLWVjZHNhLXNoYTItbmlzdHAyNTZAb3BlbnNzaC5jb20AAAAIbmlzdHAyNTYAAABBBDx8B00Or/gXBID3SN1xQB6Q+A9GMktYnpvtEbq8nJI6E9ssh7gYUDkvIXXtO/VA53e4tMy4JWrzEt1mLYczJnwAAAAEc3NoOg== yubi-ec";
    const SK_ECDSA_FP: &str = "SHA256:eyojox/Nidcc9hB5ash6t/1SCago1/t+AF5M8nNKgDE";

    #[test]
    fn github_usernames() {
        for ok in ["octocat", "a", "Super-Kali", "a1-b2-c3", &"x".repeat(39)] {
            assert!(is_valid_github_username(ok), "{ok}");
        }
        for bad in [
            "",
            "-lead",
            "trail-",
            "dou--ble",
            "under_score",
            "dot.ted",
            "sp ace",
            "../etc",
            "a/b",
            "ünï",
            &"x".repeat(40),
        ] {
            assert!(!is_valid_github_username(bad), "{bad}");
        }
    }

    #[test]
    fn gitlab_usernames() {
        for ok in ["gitlab-user", "j.doe", "a_b-c.d", "x_", "9lives"] {
            assert!(is_valid_gitlab_username(ok), "{ok}");
        }
        for bad in [
            "",
            ".lead",
            "_lead",
            "end.",
            "a/b",
            "a b",
            "a?b",
            &"x".repeat(256),
        ] {
            assert!(!is_valid_gitlab_username(bad), "{bad}");
        }
    }

    #[test]
    fn source_urls_are_built_from_constants() {
        assert_eq!(
            source_url(SshKeySource::Github, " octocat ")
                .unwrap()
                .as_str(),
            "https://github.com/octocat.keys"
        );
        assert_eq!(
            source_url(SshKeySource::Gitlab, "j.doe").unwrap().as_str(),
            "https://gitlab.com/j.doe.keys"
        );
        assert!(source_url(SshKeySource::Github, "a/b").is_none());
    }

    #[test]
    fn key_urls() {
        assert!(parse_key_url("https://example.com/keys").is_some());
        assert!(parse_key_url("https://example.com:8443/k?t=1").is_some());
        assert!(parse_key_url("HTTPS://Example.com/keys").is_some());
        for bad in [
            "http://example.com/keys",
            "https://user:pw@example.com/keys",
            "https://user@example.com/keys",
            "https://@example.com/keys",
            "https:///keys",
            "https://",
            "file:///etc/passwd",
            "ftp://example.com/keys",
            "example.com/keys",
            "https://exa mple.com/keys",
            "https://example.com/\nkeys",
            "https:example.com/keys",
            "https:\\\\example.com/keys",
            "https://good.invalid\\@127.0.0.1/k",
            "https://example.com/a\\b",
            "https://example.com/\u{202E}syek",
            "",
        ] {
            assert!(parse_key_url(bad).is_none(), "{bad}");
        }
        assert!(parse_key_url(&format!("https://example.com/{}", "a".repeat(2048))).is_none());
    }

    #[test]
    fn every_type_parses_with_ssh_keygen_fingerprint() {
        for (line, fp, label, comment) in [
            (ED25519, ED25519_FP, "ED25519", Some("test@ed25519")),
            (RSA, RSA_FP, "RSA", Some("rsa key")),
            (P256, P256_FP, "ECDSA", Some("p256")),
            (P384, P384_FP, "ECDSA", None),
            (P521, P521_FP, "ECDSA", Some("p521")),
            (SK_ED25519, SK_ED25519_FP, "ED25519-SK", Some("yubi")),
            (SK_ECDSA, SK_ECDSA_FP, "ECDSA-SK", Some("yubi-ec")),
        ] {
            let key = parse_key_line(line).unwrap_or_else(|| panic!("{line}"));
            assert_eq!(key.fingerprint, fp);
            assert_eq!(key.label, label);
            assert_eq!(key.comment.as_deref(), comment);
            assert_eq!(key.key_type, line.split(' ').next().unwrap());
        }
    }

    #[test]
    fn mismatched_embedded_type_is_rejected() {
        let blob = ED25519.split(' ').nth(1).unwrap();
        assert!(parse_key_line(&format!("ssh-rsa {blob}")).is_none());
        assert!(parse_key_line(&format!("sk-ssh-ed25519@openssh.com {blob}")).is_none());
    }

    #[test]
    fn typed_blobs_require_complete_structural_fields_and_no_trailing_bytes() {
        let encode_line = |ty: &str, bytes: &[u8]| {
            format!(
                "{ty} {}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            )
        };
        for valid in [ED25519, RSA, P256, P384, P521, SK_ED25519, SK_ECDSA] {
            let mut tokens = valid.split_ascii_whitespace();
            let ty = tokens.next().unwrap();
            let mut bytes = base64::engine::general_purpose::STANDARD
                .decode(tokens.next().unwrap())
                .unwrap();
            for size in 0..bytes.len() {
                assert!(
                    parse_key_line(&encode_line(ty, &bytes[..size])).is_none(),
                    "{ty} at {size} bytes"
                );
            }
            bytes.push(0);
            assert!(
                parse_key_line(&encode_line(ty, &bytes)).is_none(),
                "{ty} with trailing bytes"
            );
        }
        let raw = |fields: &[&[u8]]| {
            let mut bytes = Vec::new();
            for field in fields {
                bytes.extend_from_slice(&(field.len() as u32).to_be_bytes());
                bytes.extend_from_slice(field);
            }
            bytes
        };
        for exponent in [b"".as_slice(), &[0], &[0, 1], &[0xff]] {
            let bytes = raw(&[b"ssh-rsa", exponent, &[0, 0x80]]);
            assert!(parse_key_line(&encode_line("ssh-rsa", &bytes)).is_none());
        }
        let mut point = [0; 65];
        point[0] = 4;
        let bytes = raw(&[b"ecdsa-sha2-nistp256", b"nistp521", &point]);
        assert!(parse_key_line(&encode_line("ecdsa-sha2-nistp256", &bytes)).is_none());
        let bytes = raw(&[b"sk-ssh-ed25519@openssh.com", &[0; 32], b"ssh:\0app"]);
        assert!(parse_key_line(&encode_line("sk-ssh-ed25519@openssh.com", &bytes)).is_none());
    }

    #[test]
    fn malformed_lines_are_skipped() {
        for bad in [
            "",
            "   ",
            "# ssh-ed25519 AAAA comment",
            "ssh-ed25519",
            "ssh-ed25519 !!!notbase64!!!",
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5",
            "ssh-dss AAAAB3NzaC1kc3M= old",
            "command=\"x\" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIDgv2rp6WIB7aAlusRYNNcc8UkSS4fZFJbEjajT7nI/n",
            "<html><body>Sign in</body></html>",
        ] {
            assert!(parse_key_line(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn comments_are_sanitized() {
        let blob = ED25519.split(' ').nth(1).unwrap();
        let key = parse_key_line(&format!("ssh-ed25519 {blob}   me\u{7}@\u{202E}host\t ")).unwrap();
        assert_eq!(key.comment.as_deref(), Some("me@host"));
        let long = parse_key_line(&format!("ssh-ed25519 {blob} {}", "c".repeat(500))).unwrap();
        assert_eq!(
            long.comment.unwrap().chars().count(),
            cfg::COMMENT_MAX_CHARS
        );
        let empty = parse_key_line(&format!("ssh-ed25519 {blob} \u{1b} ")).unwrap();
        assert_eq!(empty.comment, None);
    }

    #[test]
    fn body_with_crlf_and_comments() {
        let body = format!("# keys\r\n{ED25519}\r\n\r\n  # note\r\n{RSA}\r\n");
        let found = parse_keys(body.as_bytes()).unwrap();
        assert_eq!(found.total, 2);
        assert_eq!(found.keys[0].fingerprint, ED25519_FP);
        assert_eq!(found.keys[1].fingerprint, RSA_FP);
        assert_eq!(found.keys[1].comment.as_deref(), Some("rsa key"));
    }

    #[test]
    fn empty_body_is_none_and_junk_is_invalid() {
        assert_eq!(parse_keys(b"").unwrap_err(), TAG_NONE);
        assert_eq!(parse_keys(b"# nothing\n\n").unwrap_err(), TAG_NONE);
        assert_eq!(
            parse_keys(b"Not Found\n<html>").unwrap_err(),
            TAG_INVALID_KEY
        );
    }

    #[test]
    fn the_editor_check_and_the_flash_write_agree_on_every_body() {
        let blob = ED25519.split(' ').nth(1).unwrap();
        for body in [
            format!("{ED25519}\n{RSA}\n"),
            format!("# keys\r\n{ED25519}\r\n\r\njunk line\r\n{RSA}\r\n"),
            format!("{ED25519}\nssh-rsa AAAA\n"),
            format!("<html>\n{RSA}\n</html>"),
            format!("command=\"x\" ssh-ed25519 {blob}"),
            "<html><body>Sign in</body></html>".to_string(),
            String::new(),
            "# only comments\n".to_string(),
        ] {
            let lookup = parse_keys(body.as_bytes()).map(|found| found.total);
            let write = authorized_keys(body.as_bytes()).map(|(_, count)| count);
            assert_eq!(lookup, write, "{body:?}");
        }
        assert_eq!(
            parse_keys(b"\xff\xfe").unwrap_err(),
            authorized_keys(b"\xff\xfe").unwrap_err()
        );
    }

    #[test]
    fn key_list_is_capped_but_total_counts_all() {
        let body = format!("{ED25519}\n").repeat(cfg::MAX_KEYS + 7);
        let found = parse_keys(body.as_bytes()).unwrap();
        assert_eq!(found.total, cfg::MAX_KEYS + 7);
        assert_eq!(found.keys.len(), cfg::MAX_KEYS);
    }

    #[test]
    fn body_cap() {
        let mut buf = Vec::new();
        append_capped(&mut buf, &[0; 10], 16).unwrap();
        append_capped(&mut buf, &[0; 6], 16).unwrap();
        assert_eq!(buf.len(), 16);
        assert_eq!(
            append_capped(&mut buf, &[0; 1], 16).unwrap_err(),
            TAG_TOO_LARGE
        );
        assert_eq!(buf.len(), 16);
        let mut fresh = Vec::new();
        assert_eq!(
            append_capped(
                &mut fresh,
                &vec![0; cfg::MAX_BODY_BYTES + 1],
                cfg::MAX_BODY_BYTES
            )
            .unwrap_err(),
            TAG_TOO_LARGE
        );
    }

    #[test]
    fn authorized_keys_are_rebuilt_from_parsed_tokens() {
        let body = format!("# keys\r\n{ED25519}\r\n\r\n  {RSA}  \n{SK_ED25519}\n");
        let (out, count) = authorized_keys(body.as_bytes()).unwrap();
        assert_eq!(count, 3);
        assert_eq!(out, format!("{ED25519}\n{RSA}\n{SK_ED25519}\n"));
        let blob = ED25519.split(' ').nth(1).unwrap();
        let (out, _) =
            authorized_keys(format!("ssh-ed25519\t{blob}   me\u{7}@\u{202E}host").as_bytes())
                .unwrap();
        assert_eq!(out, format!("ssh-ed25519 {blob} me@host\n"));
        let (out, _) = authorized_keys(format!("ssh-ed25519 {blob}").as_bytes()).unwrap();
        assert_eq!(out, format!("ssh-ed25519 {blob}\n"));
    }

    #[test]
    fn lines_that_are_not_keys_are_skipped() {
        for body in [
            format!("{ED25519}\nNot Found"),
            format!("<html>\n{ED25519}\r\n</html>"),
            format!("command=\"x\" {RSA}\n{ED25519}"),
            format!("ssh-dss AAAAB3NzaC1kc3M= old\n{ED25519}"),
            format!("{ED25519}\nssh-ed25519 AAAAC3NzaC1lZDI1NTE5"),
        ] {
            let (out, count) = authorized_keys(body.as_bytes()).unwrap();
            assert_eq!((out, count), (format!("{ED25519}\n"), 1), "{body}");
        }
        let latin1 = [b"ssh-rsa \xe9\n", ED25519.as_bytes()].concat();
        assert_eq!(authorized_keys(&latin1).unwrap().1, 1);
    }

    #[test]
    fn a_body_without_any_key_says_whether_it_held_something_else() {
        for junk in [
            &b"Not Found\n<html>"[..],
            b"\xff\xfe",
            b"# note\nssh-dss AAAA",
        ] {
            assert_eq!(authorized_keys(junk).unwrap_err(), TAG_INVALID_KEY);
        }
        for nothing in [&b""[..], b"# only a comment\r\n\n"] {
            assert_eq!(authorized_keys(nothing).unwrap_err(), TAG_NONE);
        }
    }

    #[test]
    fn url_kinds_never_echo_the_url() {
        assert_eq!(url_kind("https://github.com/octocat.keys"), "github");
        assert_eq!(url_kind(" https://gitlab.com/j.doe.keys"), "gitlab");
        assert_eq!(url_kind("https://example.com/keys"), "link");
    }

    #[tokio::test]
    async fn a_non_https_key_url_is_refused_before_any_request() {
        assert_eq!(
            fetch_authorized_keys("http://example.com/keys")
                .await
                .unwrap_err(),
            TAG_INVALID_INPUT
        );
        assert_eq!(
            fetch_authorized_keys("  ").await.unwrap_err(),
            TAG_INVALID_INPUT
        );
    }

    #[test]
    fn source_deserializes_lowercase() {
        let s: SshKeySource = serde_json::from_str("\"gitlab\"").unwrap();
        assert_eq!(s, SshKeySource::Gitlab);
        assert!(serde_json::from_str::<SshKeySource>("\"GitHub\"").is_err());
    }
}
