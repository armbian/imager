// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Tauri command handlers organized by responsibility.

pub mod board_queries;
pub mod custom_image;
#[cfg(debug_assertions)]
pub mod dev_scenarios;
pub mod operations;
mod prepare;
pub mod progress;
pub mod qdl_operations;
pub mod scraping;
pub mod settings;
pub mod ssh_keys;
mod state;
pub mod system;
pub mod update;

// Re-export state for use in main.rs
pub use state::AppState;
