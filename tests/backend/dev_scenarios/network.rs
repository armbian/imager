// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

fn net(api: ApiFault, download: DownloadFault) -> NetworkSim {
    NetworkSim {
        api,
        download,
        ..Default::default()
    }
}

#[test]
fn api_faults() {
    let n = |api| net(api, DownloadFault::Normal);
    assert_eq!(
        api_action(&n(ApiFault::Normal), "boards").unwrap(),
        ApiAction::Proceed { delay_ms: 0 }
    );
    assert_eq!(
        api_action(&n(ApiFault::Slow), "boards").unwrap(),
        ApiAction::Proceed {
            delay_ms: NetworkSim::default().api_delay_ms
        }
    );
    assert_eq!(
        api_action(&n(ApiFault::Empty), "boards").unwrap(),
        ApiAction::Empty
    );
    let offline = api_action(&n(ApiFault::Offline), "boards").unwrap_err();
    assert_eq!(offline.code(), ErrorCode::CatalogUnavailable);
    let server = api_action(&n(ApiFault::ServerError), "boards").unwrap_err();
    assert_eq!(server.code(), ErrorCode::CatalogServerError);
    assert!(server.to_string().contains("500"));
}

#[test]
fn offline_covers_connectivity_and_downloads() {
    let offline = net(ApiFault::Offline, DownloadFault::Normal);
    assert_eq!(connectivity(&offline), Some(false));
    assert!(download_offline(&offline));
    assert!(download_offline(&net(
        ApiFault::Normal,
        DownloadFault::Offline
    )));
    assert_eq!(
        connectivity(&net(ApiFault::ServerError, DownloadFault::Normal)),
        None
    );
    assert!(!download_offline(&NetworkSim::default()));
}

#[test]
fn slow_download_rate() {
    assert_eq!(download_bytes_per_sec(&NetworkSim::default()), None);
    let slow = NetworkSim {
        download: DownloadFault::Slow,
        download_kb_per_sec: 2,
        ..Default::default()
    };
    assert_eq!(download_bytes_per_sec(&slow), Some(2048));
}

#[test]
fn sha_mismatch_only_replaces_a_pass() {
    let bad = net(ApiFault::Normal, DownloadFault::ShaMismatch);
    let mismatch = override_sha(&bad, Ok(())).unwrap_err();
    assert_eq!(mismatch.code(), ErrorCode::ShaMismatch);
    let unavailable = Err(AppError::new(ErrorCode::ShaUnavailable, "x"));
    assert_eq!(override_sha(&bad, unavailable.clone()), unavailable);
    assert!(override_sha(&NetworkSim::default(), Ok(())).is_ok());
}
