// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn storage_parses_known_values() {
    assert_eq!(QdlStorage::from_storage_str("ufs"), Some(QdlStorage::Ufs));
    assert_eq!(QdlStorage::from_storage_str("emmc"), Some(QdlStorage::Emmc));
    assert_eq!(QdlStorage::from_storage_str("nvme"), None);
}

#[test]
fn known_boards_resolve_offline() {
    for (slug, family, storage) in [
        ("radxa-dragon-q6a", "Kodiak", QdlStorage::Ufs),
        ("radxa-dragon-q8b", "Makena", QdlStorage::Ufs),
        ("radxa-airbox-q900", "Lemans", QdlStorage::Ufs),
        ("arduino-uno-q", "Agatti", QdlStorage::Emmc),
    ] {
        let board = bundled(slug).expect(slug);
        assert_eq!((board.family.as_str(), board.storage), (family, storage));
    }
    assert!(bundled("nanopi-m5").is_none());
}

#[test]
fn only_ufs_boards_take_a_ufs_build() {
    assert!(takes_ufs(bundled("radxa-dragon-q6a").as_ref()));
    assert!(!takes_ufs(bundled("arduino-uno-q").as_ref()));
    assert!(!takes_ufs(None));
}

// Integration check against a local API: `ARMBIAN_API_BASE=http://localhost/api/v1
// cargo test resolves_and_fetches_from_local_api -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "requires a running API at ARMBIAN_API_BASE"]
async fn resolves_and_fetches_from_local_api() {
    let r = resolve("radxa-dragon-q6a").await.expect("q6a resolves");
    assert_eq!(r.family, "Kodiak");
    assert_eq!(r.storage, QdlStorage::Ufs);
    assert!(r.loader_sha256.is_some(), "API supplies a loader digest");

    let loader = crate::qdl::loader::ensure_loader(&r)
        .await
        .expect("loader downloads from the API blob proxy and its digest verifies");
    assert!(loader.exists());

    use crate::qdl::provision::ProvisionSource;
    match crate::qdl::provision::ensure_provision_xml(&r).await {
        ProvisionSource::Ready(p) => assert!(p.exists()),
        ProvisionSource::Absent => panic!("q6a should declare a provision descriptor"),
        ProvisionSource::Unavailable(e) => panic!("provision XML unavailable: {e}"),
    }
}

#[test]
fn digest_matches_case_insensitively_and_skips_when_absent() {
    // sha256("") = e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
    let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    assert!(verify_digest(b"", Some(empty)).is_ok());
    assert!(verify_digest(b"", Some(&empty.to_uppercase())).is_ok());
    assert!(verify_digest(b"x", Some(empty)).is_err());
    assert!(verify_digest(b"anything", None).is_ok());
}
