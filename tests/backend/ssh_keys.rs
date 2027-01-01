// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;

// Throwaway keys made with ssh-keygen; fingerprints are its `-lf` output.
const ED25519: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIDgv2rp6WIB7aAlusRYNNcc8UkSS4fZFJbEjajT7nI/n test@ed25519";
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
fn source_urls_are_built_from_constants() {
    assert_eq!(
        source_url(SshKeySource::Github, " octocat ")
            .unwrap()
            .as_str(),
        "https://github.com/octocat.keys"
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
    assert_eq!(
        parse_keys(b"").unwrap_err(),
        refusal(ErrorCode::SshKeysNone)
    );
    assert_eq!(
        parse_keys(b"# nothing\n\n").unwrap_err(),
        refusal(ErrorCode::SshKeysNone)
    );
    assert_eq!(
        parse_keys(b"Not Found\n<html>").unwrap_err(),
        refusal(ErrorCode::SshKeysInvalidKey)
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
        refusal(ErrorCode::SshKeysTooLarge)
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
        refusal(ErrorCode::SshKeysTooLarge)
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
        authorized_keys(format!("ssh-ed25519\t{blob}   me\u{7}@\u{202E}host").as_bytes()).unwrap();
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
        assert_eq!(
            authorized_keys(junk).unwrap_err(),
            refusal(ErrorCode::SshKeysInvalidKey)
        );
    }
    for nothing in [&b""[..], b"# only a comment\r\n\n"] {
        assert_eq!(
            authorized_keys(nothing).unwrap_err(),
            refusal(ErrorCode::SshKeysNone)
        );
    }
}

#[test]
fn url_kinds_never_echo_the_url() {
    assert_eq!(url_kind("https://github.com/octocat.keys"), "github");
    assert_eq!(url_kind("https://example.com/keys"), "link");
}

#[tokio::test]
async fn a_non_https_key_url_is_refused_before_any_request() {
    assert_eq!(
        fetch_authorized_keys("http://example.com/keys")
            .await
            .unwrap_err(),
        refusal(ErrorCode::SshKeysInvalidInput)
    );
    assert_eq!(
        fetch_authorized_keys("  ").await.unwrap_err(),
        refusal(ErrorCode::SshKeysInvalidInput)
    );
}

#[tokio::test]
async fn a_failed_lookup_says_its_code_and_nothing_about_the_source() {
    // Nothing listens there once the listener is gone.
    let gone = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let link = format!("https://{gone}/my-account/keys");
    for (source, value, text) in [
        (SshKeySource::Url, link.as_str(), "[SSH_KEYS_NETWORK]"),
        (
            SshKeySource::Url,
            "http://my-account.test",
            "[SSH_KEYS_INVALID_INPUT]",
        ),
        (
            SshKeySource::Github,
            "my--account",
            "[SSH_KEYS_INVALID_INPUT]",
        ),
    ] {
        let error = lookup(source, value).await.unwrap_err();
        assert_eq!(error.to_string(), text);
    }
}

#[test]
fn source_deserializes_lowercase() {
    let s: SshKeySource = serde_json::from_str("\"github\"").unwrap();
    assert_eq!(s, SshKeySource::Github);
    assert!(serde_json::from_str::<SshKeySource>("\"GitHub\"").is_err());
}
