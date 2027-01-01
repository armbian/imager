// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Fetching board, image, and vendor data from the Armbian REST API, with
//! on-disk caching of responses for offline use.

mod filters;
mod models;

pub use filters::{map_board, map_images};
pub use models::{ApiBoardSummary, ApiImage, ApiQdl, ApiVendor, BoardInfo, ImageInfo};

use models::ApiResponse;

use crate::config;
use crate::errors::{AppError, ErrorCode};
use crate::utils::assets_dir;
use crate::{log_debug, log_warn};

use once_cell::sync::Lazy;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};

/// Shared HTTP client for JSON API endpoints (10s timeout, X-Armbian-Client header).
/// Large image downloads use a separate client with longer timeouts.
static API_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    let mut headers = HeaderMap::new();
    headers.insert(
        config::http::CLIENT_HEADER_NAME,
        HeaderValue::from_static(config::http::CLIENT_HEADER_VALUE),
    );

    reqwest::Client::builder()
        .default_headers(headers)
        .user_agent(config::app::USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(
            config::http::CONNECT_TIMEOUT_SECS,
        ))
        .timeout(std::time::Duration::from_secs(
            config::http::SHORT_TIMEOUT_SECS,
        ))
        .build()
        .expect("Failed to create API HTTP client")
});

/// Pagination cap guarding against runaway loops on inconsistent `meta.total`.
const MAX_PAGES: u32 = 50;

/// Get the path for a named cache file inside the assets directory
fn get_cache_path(name: &str) -> PathBuf {
    assets_dir().join(format!("{}.json", name))
}

/// Save data to a cache file atomically via a uniquely-named temp file + rename.
fn save_cache(name: &str, data: &str) {
    let path = get_cache_path(name);
    let data = data.to_string();
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        // pid+timestamp tmp name keeps concurrent writers from clobbering.
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_path = path.with_extension(format!("json.{}.{}.tmp", pid, nanos));
        if let Err(e) = std::fs::write(&tmp_path, &data) {
            log_warn!("images", "Failed to write cache temp file: {}", e);
            return;
        }
        if let Err(e) = std::fs::rename(&tmp_path, &path) {
            log_warn!("images", "Failed to rename cache file: {}", e);
            let _ = std::fs::remove_file(&tmp_path);
        } else {
            log_debug!("images", "Saved cache to {}", path.display());
        }
    });
}

/// The list an earlier fetch saved at `path`. Without one that can be read the fetch keeps its own error.
async fn saved_copy_or<T: DeserializeOwned>(
    path: &Path,
    fetch_error: AppError,
) -> Result<T, AppError> {
    if !path.exists() {
        return Err(fetch_error);
    }
    let saved = tokio::fs::read(path)
        .await
        .and_then(|data| Ok(serde_json::from_slice(&data)?));
    match saved {
        Ok(list) => {
            log_debug!("images", "Loaded saved copy {}", path.display());
            Ok(list)
        }
        Err(e) => {
            log_warn!("images", "Unusable saved copy {}: {}", path.display(), e);
            Err(fetch_error)
        }
    }
}

/// Saves what the API answered under `name`, or reads it back when the fetch failed.
async fn save_or_load<T: Serialize + DeserializeOwned>(
    name: &str,
    fetched: Result<T, AppError>,
) -> Result<T, AppError> {
    match fetched {
        Ok(list) => {
            if let Ok(json) = serde_json::to_string(&list) {
                save_cache(name, &json);
            }
            Ok(list)
        }
        Err(e) => {
            log_warn!("images", "Trying the saved copy of {}: {}", name, e);
            saved_copy_or(&get_cache_path(name), e).await
        }
    }
}

/// Only a whole answer that is no use is a fault of the server: a missing or cut one is about the connection.
async fn ask_api<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    what: &str,
) -> Result<ApiResponse<T>, AppError> {
    let no_answer = |e: &dyn std::fmt::Display| {
        AppError::new(ErrorCode::CatalogUnavailable, e).context(&format!("Failed to fetch {what}"))
    };
    let response = request
        .send()
        .await
        .map_err(|e| no_answer(&e))?
        .error_for_status()
        .map_err(|e| {
            AppError::new(ErrorCode::CatalogServerError, e)
                .context(&format!("API returned error for {what}"))
        })?;
    // The sign-in page of a public Wi-Fi answers in place of the server.
    let kind = response.headers().get(CONTENT_TYPE);
    if kind.is_some_and(|kind| kind.as_bytes().starts_with(b"text/html")) {
        return Err(no_answer(&"a web page came back"));
    }
    let answer = response.bytes().await.map_err(|e| no_answer(&e))?;
    serde_json::from_slice(&answer).map_err(|e| {
        AppError::new(ErrorCode::CatalogServerError, e)
            .context(&format!("Failed to parse {what} response"))
    })
}

/// Fetch a single board's QDL block from the API detail endpoint. Returns None
/// when the board has no QDL metadata or on any network/parse error, so the
/// caller falls back to the bundled registry.
pub async fn fetch_board_qdl(slug: &str) -> Option<ApiQdl> {
    let url = format!("{}/boards/{}", config::urls::api_base(), slug);
    let response = API_CLIENT
        .get(&url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let parsed: models::ApiResponse<ApiBoardSummary> = response.json().await.ok()?;
    parsed.data.qdl
}

/// Delete the pre-migration API cache file.
pub fn cleanup_legacy_cache() {
    let legacy_path = assets_dir().join("api-images.json");
    if legacy_path.exists() {
        match std::fs::remove_file(&legacy_path) {
            Ok(_) => log_debug!(
                "images",
                "Removed legacy api-images.json cache: {}",
                legacy_path.display()
            ),
            Err(e) => log_warn!("images", "Failed to remove legacy cache: {}", e),
        }
    }
}

/// Fetch all boards from the Armbian REST API (paginated), caching to disk
/// on success and falling back to that cache on failure.
pub async fn fetch_boards() -> Result<Vec<ApiBoardSummary>, AppError> {
    log_debug!(
        "images",
        "Fetching boards from {}/boards",
        config::urls::api_base()
    );

    save_or_load("api-boards", fetch_boards_from_api().await).await
}

/// Fetch boards from the remote API, paginating until an empty page or the
/// `MAX_PAGES` cap (both guard against a bad `meta.total` looping forever).
async fn fetch_boards_from_api() -> Result<Vec<ApiBoardSummary>, AppError> {
    let url_base = format!("{}/boards", config::urls::api_base());
    let mut all_boards = Vec::new();
    let mut page: u32 = 1;
    let limit: u32 = 500;

    while page <= MAX_PAGES {
        let request = API_CLIENT
            .get(&url_base)
            .query(&[("limit", limit.to_string()), ("page", page.to_string())]);
        let response: ApiResponse<Vec<ApiBoardSummary>> = ask_api(request, "boards").await?;

        // An empty page ends pagination regardless of meta.total.
        if response.data.is_empty() {
            break;
        }

        let total = response.meta.total.unwrap_or(0);
        all_boards.extend(response.data);

        // Stop once we've covered the advertised total.
        if (page * limit) >= total {
            break;
        }
        page += 1;
    }

    if page > MAX_PAGES {
        log_warn!(
            "images",
            "Boards pagination reached MAX_PAGES cap ({}); stopping early",
            MAX_PAGES
        );
    }

    // Tally support tiers for the diagnostic log line below.
    let mut platinum = 0u32;
    let mut standard = 0u32;
    let mut community = 0u32;
    let mut eos = 0u32;
    let mut other = 0u32;
    for b in &all_boards {
        match b.support_tier.as_str() {
            "platinum" => platinum += 1,
            "standard" => standard += 1,
            "community" => community += 1,
            "eos" => eos += 1,
            _ => other += 1,
        }
    }

    log_debug!(
        "images",
        "Successfully fetched {} boards from API (platinum: {}, standard: {}, community: {}, eos: {}, other: {})",
        all_boards.len(),
        platinum,
        standard,
        community,
        eos,
        other
    );
    Ok(all_boards)
}

/// Fetch a board's images from the Armbian REST API (optional query filters),
/// caching to disk on success and falling back to that cache on failure.
pub async fn fetch_images_for_board(
    slug: &str,
    variant: Option<&str>,
    distribution: Option<&str>,
    branch: Option<&str>,
    promoted: Option<bool>,
) -> Result<Vec<ApiImage>, AppError> {
    log_debug!("images", "Fetching images for board: {} from API", slug);

    let fetched = fetch_images_from_api(slug, variant, distribution, branch, promoted).await;
    save_or_load(&format!("api-images-{slug}"), fetched).await
}

/// Fetch images for a board directly from the remote API
async fn fetch_images_from_api(
    slug: &str,
    variant: Option<&str>,
    distribution: Option<&str>,
    branch: Option<&str>,
    promoted: Option<bool>,
) -> Result<Vec<ApiImage>, AppError> {
    let url = format!("{}/boards/{}/images", config::urls::api_base(), slug);

    let mut params: Vec<(&str, String)> = Vec::new();
    if let Some(v) = variant {
        params.push(("variant", v.to_string()));
    }
    if let Some(d) = distribution {
        params.push(("distribution", d.to_string()));
    }
    if let Some(b) = branch {
        params.push(("branch", b.to_string()));
    }
    if let Some(p) = promoted {
        params.push(("promoted", p.to_string()));
    }

    let request = API_CLIENT.get(&url).query(&params);
    let response: ApiResponse<Vec<ApiImage>> =
        ask_api(request, &format!("images of {slug}")).await?;

    log_debug!(
        "images",
        "Successfully fetched {} images for board {}",
        response.data.len(),
        slug
    );
    Ok(response.data)
}

/// Fetch all vendors from the Armbian REST API, caching to disk on success
/// and falling back to that cache on failure.
pub async fn fetch_vendors() -> Result<Vec<ApiVendor>, AppError> {
    log_debug!(
        "images",
        "Fetching vendors from {}/vendors",
        config::urls::api_base()
    );

    save_or_load("api-vendors", fetch_vendors_from_api().await).await
}

/// Fetch vendors directly from the remote API
async fn fetch_vendors_from_api() -> Result<Vec<ApiVendor>, AppError> {
    let url = format!("{}/vendors", config::urls::api_base());

    let response: ApiResponse<Vec<ApiVendor>> = ask_api(API_CLIENT.get(&url), "vendors").await?;

    log_debug!(
        "images",
        "Successfully fetched {} vendors from API",
        response.data.len()
    );
    Ok(response.data)
}

#[cfg(test)]
#[path = "../../../tests/backend/images/mod.rs"]
mod tests;
