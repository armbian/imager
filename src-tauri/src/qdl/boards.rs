// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Bundled fallback registry of per-board QDL/EDL facts, used when the Armbian API
//! carries no `qdl` block for a board (offline, older API). The API is the primary source.

use std::path::Path;

use super::UFS_MARKERS;
use crate::config::images::RAW_IMAGE_EXTENSION;
use crate::qdl::QdlStorage;
use crate::utils::{
    normalize_slug, parse_armbian_filename, strip_compression_ext, ArmbianFilenameInfo,
};

pub struct QdlBoard {
    /// Matched case-insensitively as a substring of the board slug.
    pub slug_token: &'static str,
    /// Resolves the loader family via the SoC→family map.
    pub soc: &'static str,
    pub storage: QdlStorage,
    pub provision_rel: Option<&'static str>,
}

pub const QDL_BOARDS: &[QdlBoard] = &[
    QdlBoard {
        slug_token: "dragon-q6a",
        soc: "QCS6490",
        storage: QdlStorage::Ufs,
        provision_rel: Some("radxa-dragon-q6a/provision_ufs31_lun0_only.xml"),
    },
    QdlBoard {
        slug_token: "dragon-q8b",
        soc: "SC8280XP",
        storage: QdlStorage::Ufs,
        provision_rel: Some("radxa-dragon-q8b/provision_ufs31_lun0_only.xml"),
    },
    QdlBoard {
        slug_token: "arduino-uno-q",
        soc: "QRB2210",
        storage: QdlStorage::Emmc,
        provision_rel: None,
    },
];

pub fn find(board_slug: &str) -> Option<&'static QdlBoard> {
    let slug = board_slug.to_lowercase();
    QDL_BOARDS.iter().find(|b| slug.contains(b.slug_token))
}

fn parse_basename(filename: &str) -> Option<(&str, ArmbianFilenameInfo)> {
    let basename = Path::new(filename)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(filename);
    parse_armbian_filename(basename).map(|parsed| (basename, parsed))
}

fn has_ufs_marker(field: &str) -> bool {
    let field = field.to_lowercase();
    UFS_MARKERS.iter().any(|m| field.contains(m))
}

/// True for an Armbian UFS build of any board, with the marker in the kernel or the variant field.
pub fn is_ufs_build_filename(filename: &str) -> bool {
    let Some((basename, parsed)) = parse_basename(filename) else {
        return false;
    };
    match (parsed.kernel.as_deref(), parsed.desktop.as_deref()) {
        (None, None) => has_ufs_marker(basename),
        (kernel, desktop) => {
            kernel.is_some_and(has_ufs_marker) || desktop.is_some_and(has_ufs_marker)
        }
    }
}

/// Normalized board slug of a raw UFS image. Whether that board takes UFS over QDL is up to the registry.
pub fn ufs_build_slug(filename: &str) -> Option<String> {
    // An archive written raw would replace the module's content with the archive itself.
    if !strip_compression_ext(&filename.to_lowercase()).ends_with(RAW_IMAGE_EXTENSION) {
        return None;
    }
    let (_, parsed) = parse_basename(filename).filter(|_| is_ufs_build_filename(filename))?;
    Some(normalize_slug(&parsed.board_slug))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_board_by_slug_substring() {
        let b = find("radxa-dragon-q6a").expect("dragon-q6a is registered");
        assert_eq!(b.soc, "QCS6490");
        assert!(b.provision_rel.is_some());
        assert!(find("orangepi-5").is_none());
        assert!(find("arduino-uno-q")
            .expect("registered")
            .provision_rel
            .is_none());
    }

    #[test]
    fn published_ufs_names_give_their_board() {
        for (name, slug) in [
            (
                "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.img.xz",
                "radxa-dragon-q6a",
            ),
            (
                "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11_gnome-ufs_desktop.img",
                "radxa-dragon-q6a",
            ),
            (
                "Armbian_26.11.3_Radxa-dragon-q8b_resolute_vendor_7.0.11-ufs_minimal.img",
                "radxa-dragon-q8b",
            ),
        ] {
            assert_eq!(ufs_build_slug(name).as_deref(), Some(slug), "{name}");
        }
    }

    #[test]
    fn sd_builds_and_other_names_give_no_ufs_board() {
        for name in [
            "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11_gnome_desktop.img",
            "ubuntu-24.04-ufs.img",
            "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.qdl.tar.xz",
            "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.tar.xz",
            "Armbian_26.11.3_Radxa-dragon-q6a_resolute_vendor_7.0.11-ufs_minimal.tar",
        ] {
            assert!(ufs_build_slug(name).is_none(), "{name}");
        }
    }

    #[test]
    fn ufs_marker_in_kernel_or_variant_is_a_ufs_build() {
        for name in [
            "Armbian_26.8.1_Radxa-dragon-q6a_resolute_current_6.18.2-ufs_minimal.img",
            "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2-ufs_minimal.img",
            "Armbian_26.8.1_Radxa-dragon-q6a_resolute_current_6.18.2_gnome-ufs_desktop.img",
            "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2_cinnamon-ufs_desktop.img",
            "Armbian_26.02.0_Arduino-uno-q_trixie_edge_6.19.4_minimal-ufs.img",
        ] {
            assert!(is_ufs_build_filename(name), "{name}");
        }
    }

    #[test]
    fn non_ufs_builds_are_not_ufs_builds() {
        for name in [
            "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2-kali.img",
            "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2-omv_minimal.img",
            "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2_gnome_desktop.img",
            "Armbian_26.8.1_Radxa-dragon-q6a_trixie_current_6.18.2_minimal.img",
            "ubuntu-24.04-ufs.img",
        ] {
            assert!(!is_ufs_build_filename(name), "{name}");
        }
    }
}
