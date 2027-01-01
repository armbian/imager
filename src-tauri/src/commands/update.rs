// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::command;

use crate::config::{http, releases};
use crate::errors::{AppError, ErrorCode};
use crate::picture_cache::png_data_uri;
use crate::utils::{build_client, fetch_capped};

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
}

#[derive(Debug, Deserialize)]
struct ReleaseReply {
    tag_name: String,
    name: String,
    body: Option<String>,
    html_url: String,
    published_at: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Serialize)]
pub struct GitHubRelease {
    pub tag_name: String,
    pub name: String,
    pub body: Option<String>,
    pub html_url: String,
    pub published_at: String,
    /// `get_release_cover` has a picture for it
    pub has_cover: bool,
}

impl From<ReleaseReply> for GitHubRelease {
    fn from(reply: ReleaseReply) -> Self {
        Self {
            has_cover: reply.assets.iter().any(|a| a.name == releases::COVER_FILE),
            tag_name: reply.tag_name,
            name: reply.name,
            body: reply.body,
            html_url: reply.html_url,
            published_at: reply.published_at,
        }
    }
}

fn notes_unavailable(why: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::ReleaseNotesUnavailable, why)
}

/// The tag of a version, which GitHub writes with a `v` (v1.1.9). It becomes part of an address, so nothing else passes.
fn release_tag(version: &str) -> Result<String, AppError> {
    let number = version.trim().trim_start_matches('v');
    let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+');
    if number.is_empty() || !number.chars().all(is_plain) {
        return Err(notes_unavailable("Not a version"));
    }
    Ok(format!("v{number}"))
}

/// Fetch GitHub release metadata for a version tag (with or without a 'v' prefix)
#[command]
pub async fn get_github_release(version: String) -> Result<GitHubRelease, AppError> {
    let url = format!("{}{}", releases::API_BASE, release_tag(&version)?);
    let client =
        build_client(Duration::from_secs(http::REQUEST_TIMEOUT_SECS)).map_err(notes_unavailable)?;

    let response = client
        .get(&url)
        .header("Accept", "application/vnd.github.v3+json")
        .send()
        .await
        .map_err(|e| notes_unavailable(e).context("Failed to fetch release"))?;

    if !response.status().is_success() {
        return Err(notes_unavailable(response.status()).context("GitHub API returned error"));
    }

    let release: ReleaseReply = response
        .json()
        .await
        .map_err(|e| notes_unavailable(e).context("Failed to parse response"))?;

    Ok(release.into())
}

/// The page cannot load it: GitHub sends release files from a host the content policy refuses.
#[command]
pub async fn get_release_cover(version: String) -> Result<String, AppError> {
    let url = format!(
        "{}{}/{}",
        releases::DOWNLOAD_BASE,
        release_tag(&version)?,
        releases::COVER_FILE
    );
    let client =
        build_client(Duration::from_secs(http::REQUEST_TIMEOUT_SECS)).map_err(notes_unavailable)?;
    cover_at(&client, &url).await
}

async fn cover_at(client: &reqwest::Client, url: &str) -> Result<String, AppError> {
    let picture = fetch_capped(client, url, releases::COVER_MAX_BYTES)
        .await
        .map_err(notes_unavailable)?;
    if !picture.starts_with(PNG_SIGNATURE) {
        return Err(notes_unavailable("The cover is not a PNG picture"));
    }
    Ok(png_data_uri(&picture))
}

/// Whether the app runs from /Applications (always true off macOS). macOS
/// auto-updates fail outside /Applications; the frontend uses this to warn.
#[command]
pub async fn is_app_in_applications() -> Result<bool, AppError> {
    #[cfg(target_os = "macos")]
    {
        let exe_path = std::env::current_exe().map_err(|e| {
            AppError::new(ErrorCode::Unknown, e).context("Failed to get executable path")
        })?;
        let canonical = std::fs::canonicalize(&exe_path).unwrap_or(exe_path);
        let path_str = canonical.to_str().unwrap_or("");
        Ok(path_str.starts_with("/Applications/"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(true)
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/commands/update.rs"]
mod tests;
