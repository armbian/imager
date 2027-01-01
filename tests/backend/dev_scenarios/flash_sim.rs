// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use std::sync::atomic::AtomicBool;

const FAST: u32 = dev::MAX_MB_PER_SEC;

fn sim(outcome: FlashOutcome) -> FlashSim {
    FlashSim {
        outcome,
        fail_at_percent: 50,
        write_mb_per_sec: FAST,
        verify_mb_per_sec: FAST,
        auth_delay_ms: 0,
    }
}

async fn run(outcome: FlashOutcome, verify: bool) -> (Result<(), AppError>, Arc<FlashState>, bool) {
    let state = Arc::new(FlashState::new());
    let mut unplugged = false;
    let result = simulate_block_flash(8 * MB, &sim(outcome), verify, state.clone(), || {
        unplugged = true
    })
    .await;
    (result, state, unplugged)
}

#[test]
fn fail_offset_is_sector_aligned() {
    assert_eq!(fail_offset(1000, 50), 0);
    assert_eq!(fail_offset(8 * MB, 50), 4 * MB);
    assert_eq!(fail_offset(1_000_003, 40) % dev::SIM_SECTOR_SIZE, 0);
    assert_eq!(fail_offset(u64::MAX, 99) % dev::SIM_SECTOR_SIZE, 0);
}

#[tokio::test]
async fn success_writes_and_verifies_everything() {
    let (result, state, unplugged) = run(FlashOutcome::Success, true).await;
    assert!(result.is_ok());
    assert!(!unplugged);
    assert_eq!(state.total_bytes.load(Ordering::SeqCst), 8 * MB);
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 8 * MB);
    assert_eq!(state.verified_bytes.load(Ordering::SeqCst), 8 * MB);
    assert!(state.is_verifying.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_write_error_says_the_byte_it_failed_at() {
    let (result, state, unplugged) = run(FlashOutcome::WriteError, true).await;
    assert!(result
        .unwrap_err()
        .to_string()
        .starts_with(&format!("[WRITE_FAILED:{}]", 4 * MB)));
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 4 * MB);
    assert!(!state.is_verifying.load(Ordering::SeqCst));
    assert!(!unplugged);
}

#[tokio::test]
async fn a_failure_at_the_start_is_the_one_of_a_first_write() {
    let mut cfg = sim(FlashOutcome::WriteError);
    cfg.fail_at_percent = 0;
    let state = Arc::new(FlashState::new());
    let error = simulate_block_flash(8 * MB, &cfg, true, state.clone(), || ())
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("[DEVICE_NOT_WRITABLE] "), "{error}");
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn unplug_fails_the_write_and_removes_the_device() {
    let (result, _, unplugged) = run(FlashOutcome::Unplug, false).await;
    assert!(result
        .unwrap_err()
        .to_string()
        .starts_with("[WRITE_FAILED:"));
    assert!(unplugged);
}

#[tokio::test]
async fn verify_mismatch_only_when_verifying() {
    let (result, state, _) = run(FlashOutcome::VerifyMismatch, true).await;
    assert_eq!(result.unwrap_err(), data_mismatch_err(4 * MB));
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 8 * MB);
    let (result, _, _) = run(FlashOutcome::VerifyMismatch, false).await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn cancel_stops_the_write() {
    let counter = AtomicU64::new(0);
    let cancelled = AtomicBool::new(true);
    let stop = run_progress(0, MB, 1, None, &counter, &cancelled).await;
    assert!(matches!(stop, Err(Stop::Cancelled)));
    assert_eq!(counter.load(Ordering::SeqCst), 0);
}

async fn run_qdl(
    kind: QdlKind,
    outcome: FlashOutcome,
) -> (Result<(), AppError>, Arc<FlashState>, bool) {
    let state = Arc::new(FlashState::new());
    let mut unplugged = false;
    let result = simulate_qdl_flash(kind, 9 * MB, &sim(outcome), state.clone(), || {
        unplugged = true
    })
    .await;
    (result, state, unplugged)
}

#[tokio::test]
async fn qdl_success_reports_every_partition() {
    let (result, state, _) = run_qdl(QdlKind::Tar, FlashOutcome::Success).await;
    assert!(result.is_ok());
    assert!(state.qdl.is_active.load(Ordering::SeqCst));
    assert_eq!(state.qdl.partitions_total.load(Ordering::SeqCst), 3);
    assert_eq!(state.qdl.partitions_written.load(Ordering::SeqCst), 3);
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 9 * MB);
    assert_eq!(*state.qdl.stage.lock().unwrap(), STAGE_COMPLETE);

    let (result, state, _) = run_qdl(QdlKind::Ufs, FlashOutcome::VerifyMismatch).await;
    assert!(result.is_ok());
    assert_eq!(state.qdl.partitions_total.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn each_qdl_failure_has_its_code() {
    let (result, state, unplugged) = run_qdl(QdlKind::Tar, FlashOutcome::Unplug).await;
    assert_eq!(result.unwrap_err().code(), ErrorCode::QdlDisconnected);
    assert!(unplugged);
    assert_eq!(state.qdl.partitions_written.load(Ordering::SeqCst), 1);

    let (result, state, unplugged) = run_qdl(QdlKind::Ufs, FlashOutcome::WriteError).await;
    assert_eq!(result.unwrap_err().code(), ErrorCode::QdlError);
    assert!(!unplugged);
    assert_eq!(
        state.written_bytes.load(Ordering::SeqCst),
        fail_offset(9 * MB, 50)
    );

    let (result, state, _) = run_qdl(QdlKind::Tar, FlashOutcome::LoaderRefused).await;
    assert_eq!(result.unwrap_err().code(), ErrorCode::QdlConnectionFailed);
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn auth_denied_is_a_refusal_not_an_error() {
    assert!(!simulate_authorization(&sim(FlashOutcome::AuthDenied)).await);
    assert!(simulate_authorization(&sim(FlashOutcome::WriteError)).await);
}
