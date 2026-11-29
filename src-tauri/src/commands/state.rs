// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Defines the shared application state used across commands.

use std::sync::Arc;
use tokio::sync::Mutex;

use crate::download::DownloadState;
use crate::flash::FlashSessions;
use crate::images::{ApiBoardSummary, ApiVendor};

/// Application state shared across all commands
pub struct AppState {
    /// Cached board list from the REST API
    pub boards: Mutex<Option<Vec<ApiBoardSummary>>>,
    /// Cached vendor list from the REST API
    pub vendors: Mutex<Option<Vec<ApiVendor>>>,
    pub download_state: Arc<DownloadState>,
    pub(crate) flash_sessions: Arc<FlashSessions>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            boards: Mutex::new(None),
            vendors: Mutex::new(None),
            download_state: Arc::new(DownloadState::new()),
            flash_sessions: Arc::new(FlashSessions::default()),
        }
    }
}
