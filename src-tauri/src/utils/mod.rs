// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Shared helpers for formatting, system info, path management, and progress
//! tracking.

mod clock;
mod errors;
mod format;
mod http;
mod memory;
mod path;
mod progress;
mod system;
mod unpack;

pub use clock::*;
pub use errors::*;
pub use format::*;
pub use http::*;
pub use memory::available_memory;
pub use path::*;
pub use progress::*;
pub use system::*;
pub use unpack::{head_unpacker, says_damaged, unpacker, xz_unpacked_size};

#[cfg(test)]
#[path = "../../../tests/backend/support/archives.rs"]
pub mod test_archives;

#[cfg(test)]
#[path = "../../../tests/backend/support/files.rs"]
pub mod test_files;

#[cfg(test)]
#[path = "../../../tests/backend/support/server.rs"]
pub mod test_server;
