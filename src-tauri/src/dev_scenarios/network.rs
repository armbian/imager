// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Network and API faults, applied at the command layer so the on-disk API cache is never overwritten.

use std::time::Duration;

use super::model::{ApiFault, DownloadFault, NetworkSim};
use super::state;
use super::MODULE;
use crate::config::dev::SIM_EXPECTED_SHA;
use crate::download::{download_failed, sha_mismatch_err};
use crate::errors::{AppError, ErrorCode};
use crate::log_warn;
use crate::utils::KB;

#[derive(Debug, PartialEq, Eq)]
pub enum ApiAction {
    Proceed { delay_ms: u64 },
    Empty,
}

/// Err mimics the real fetch.
pub fn api_action(net: &NetworkSim, what: &str) -> Result<ApiAction, AppError> {
    match net.api {
        ApiFault::Normal => Ok(ApiAction::Proceed { delay_ms: 0 }),
        ApiFault::Slow => Ok(ApiAction::Proceed {
            delay_ms: net.api_delay_ms,
        }),
        ApiFault::Empty => Ok(ApiAction::Empty),
        ApiFault::Offline => Err(AppError::new(
            ErrorCode::CatalogUnavailable,
            format!("Failed to fetch {what}: error sending request (simulated offline)"),
        )),
        ApiFault::ServerError => Err(AppError::new(
            ErrorCode::CatalogServerError,
            format!("{what} API returned error: HTTP status server error (500 Internal Server Error) (simulated)"),
        )),
    }
}

pub fn connectivity(net: &NetworkSim) -> Option<bool> {
    (net.api == ApiFault::Offline).then_some(false)
}

fn download_offline(net: &NetworkSim) -> bool {
    net.api == ApiFault::Offline || net.download == DownloadFault::Offline
}

fn download_bytes_per_sec(net: &NetworkSim) -> Option<u64> {
    (net.download == DownloadFault::Slow).then(|| u64::from(net.download_kb_per_sec) * KB)
}

/// Cached images never get here.
pub fn check_download_start() -> Result<(), AppError> {
    if download_offline(&state::view().scenario.network) {
        log_warn!(MODULE, "Simulated offline download");
        return Err(download_failed(
            "Failed to start download: error sending request (simulated offline)",
        ));
    }
    Ok(())
}

pub struct Throttle(Option<u64>);

pub fn download_throttle() -> Throttle {
    Throttle(download_bytes_per_sec(&state::view().scenario.network))
}

impl Throttle {
    pub async fn pace(&self, bytes: usize) {
        if let Some(rate) = self.0 {
            tokio::time::sleep(Duration::from_secs_f64(bytes as f64 / rate as f64)).await;
        }
    }
}

/// The caller then deletes only its temp file.
pub fn override_sha(net: &NetworkSim, verified: Result<(), AppError>) -> Result<(), AppError> {
    match verified {
        Ok(()) if net.download == DownloadFault::ShaMismatch => Err(sha_mismatch_err(
            SIM_EXPECTED_SHA,
            "a different hash (simulated)",
        )),
        other => other,
    }
}

pub fn sha_result(verified: Result<(), AppError>) -> Result<(), AppError> {
    let net = state::view().scenario.network;
    let result = override_sha(&net, verified);
    if net.download == DownloadFault::ShaMismatch {
        log_warn!(MODULE, "Simulated SHA256 mismatch");
    }
    result
}

#[cfg(test)]
#[path = "../../../tests/backend/dev_scenarios/network.rs"]
mod tests;
