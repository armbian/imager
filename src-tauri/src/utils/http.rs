// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Shared builder for reqwest clients with the standard user agent.

use std::path::Path;
use std::time::Duration;

use crate::config;

/// Build a reqwest client with the standard user agent and the given timeout.
/// For plain HTTP; the headered API client lives in images/mod.rs.
pub fn build_client(timeout: std::time::Duration) -> Result<reqwest::Client, String> {
    client_builder(timeout)
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {}", e))
}

/// The builder behind `build_client`, for callers that add settings such as a redirect policy.
pub fn client_builder(timeout: std::time::Duration) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(config::app::USER_AGENT)
        .timeout(timeout)
}

/// The body of `url`, refused as soon as it grows past `max_bytes`
pub async fn fetch_capped(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("Failed to fetch {url}: {e}"))?;
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed to read body from {url}: {e}"))?
    {
        if body.len() + chunk.len() > max_bytes {
            return Err(format!("{url} is larger than {max_bytes} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Fetch `url` and install the body at `dest` atomically (temp + rename), after `validate`
/// accepts the bytes. Creates parent dirs. Backs the QDL loader/provision caches.
pub async fn fetch_to_file(
    url: &str,
    dest: &Path,
    validate: impl Fn(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let client = build_client(Duration::from_secs(config::http::REQUEST_TIMEOUT_SECS))?;
    let bytes = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch {url}: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Download error for {url}: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("Failed to read body from {url}: {e}"))?;

    validate(&bytes)?;

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create cache dir: {e}"))?;
    }
    let tmp = dest.with_extension("part");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Failed to install {}: {e}", dest.display())
    })
}
