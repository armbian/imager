// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Containment checks for the emulator's own cache subdirectories.

use std::path::{Path, PathBuf};

use crate::utils::validate_path_in_cache;

/// Refused unless a real directory (not a link) directly in the cache.
pub fn owned_dir_in(cache: &Path, name: &str, create: bool) -> Result<PathBuf, String> {
    let dir = cache.join(name);
    if create {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
    }
    let meta = std::fs::symlink_metadata(&dir)
        .map_err(|e| format!("Failed to stat {}: {e}", dir.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!("{} is not a real directory", dir.display()));
    }
    let canonical_dir =
        validate_path_in_cache(&dir, cache).map_err(|e| format!("{}: {e}", dir.display()))?;
    let canonical_cache = cache
        .canonicalize()
        .map_err(|e| format!("Failed to resolve cache directory: {e}"))?;
    if canonical_dir != canonical_cache.join(name) {
        return Err(format!(
            "{} resolves outside the cache directory",
            dir.display()
        ));
    }
    Ok(canonical_dir)
}

#[cfg(test)]
#[path = "../../../tests/backend/dev_scenarios/fs.rs"]
mod tests;
