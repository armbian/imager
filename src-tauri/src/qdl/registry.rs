// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Resolves a board's QDL facts from the Armbian API (the served `qdl` block),
//! falling back to the bundled default registry when the API has no metadata
//! (offline, older API). The API is authoritative; the bundle keeps known
//! boards flashable without a network round-trip.

use crate::images::{self, ApiQdl};
use crate::qdl::boards;
use crate::qdl::loader::family_for_soc;
use crate::qdl::QdlStorage;

/// A board's QDL facts, resolved from the API or the bundled fallback. Paths are
/// family-relative; digests are present only when the API supplied them.
pub struct ResolvedQdl {
    pub family: String,
    pub storage: QdlStorage,
    pub loader_rel: Option<String>,
    pub provision_rel: Option<String>,
    pub loader_sha256: Option<String>,
    pub provision_sha256: Option<String>,
}

fn from_api(q: ApiQdl) -> Option<ResolvedQdl> {
    Some(ResolvedQdl {
        storage: QdlStorage::from_storage_str(&q.storage)?,
        family: q.family,
        loader_rel: q.loader_rel,
        provision_rel: q.provision_rel,
        loader_sha256: q.loader_sha256,
        provision_sha256: q.provision_sha256,
    })
}

fn bundled(board_slug: &str) -> Option<ResolvedQdl> {
    let b = boards::find(board_slug)?;
    Some(ResolvedQdl {
        family: family_for_soc(b.soc)?.to_string(),
        storage: b.storage,
        loader_rel: None,
        provision_rel: b.provision_rel.map(str::to_string),
        loader_sha256: None,
        provision_sha256: None,
    })
}

/// Resolve a board's QDL facts: the API `qdl` block first, bundled default as fallback.
pub async fn resolve(board_slug: &str) -> Option<ResolvedQdl> {
    if let Some(resolved) = images::fetch_board_qdl(board_slug).await.and_then(from_api) {
        return Some(resolved);
    }
    bundled(board_slug)
}

pub async fn ufs_board_slug(filename: &str) -> Option<String> {
    let slug = boards::ufs_build_slug(filename)?;
    let resolved = resolve(&slug).await;
    takes_ufs(resolved.as_ref()).then_some(slug)
}

fn takes_ufs(board: Option<&ResolvedQdl>) -> bool {
    board.is_some_and(|b| b.storage == QdlStorage::Ufs)
}

/// Verify `bytes` against an expected hex SHA-256 when the API provided one; a
/// missing digest (bundled/offline path) is accepted.
pub fn verify_digest(bytes: &[u8], expected: Option<&str>) -> Result<(), String> {
    let Some(expected) = expected else {
        return Ok(());
    };
    use sha2::{Digest, Sha256};
    let got = hex::encode(Sha256::digest(bytes));
    if got.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!("SHA-256 mismatch (expected {expected}, got {got})"))
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/qdl/registry.rs"]
mod tests;
