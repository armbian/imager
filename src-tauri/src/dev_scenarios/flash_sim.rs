// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Flash simulator: drives the shared FlashState like a real writer, without touching any device.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::config::dev;
use crate::errors::{AppError, ErrorCode};
use crate::flash::verify::{data_mismatch_err, verify_cancelled_err};
use crate::flash::{first_write_err, write_failed_err, FlashState};
use crate::qdl::flash::{check_cancelled, update_qdl_stage};
use crate::qdl::{
    self, STAGE_COMPLETE, STAGE_CONFIGURING, STAGE_CONNECTING, STAGE_FIREHOSE,
    STAGE_PARTITION_PREFIX, STAGE_RESETTING, STAGE_SAHARA, UFS_PARTITION_LABEL,
};
use crate::utils::MB;

use super::model::{FlashOutcome, FlashSim};

pub enum Stop {
    Cancelled,
    FailedAt(u64),
}

pub fn fail_offset(total: u64, percent: u8) -> u64 {
    let raw = u128::from(total) * u128::from(percent) / 100;
    let raw = u64::try_from(raw).unwrap_or(total);
    raw - raw % dev::SIM_SECTOR_SIZE
}

pub async fn run_progress(
    base: u64,
    total: u64,
    mb_per_sec: u32,
    fail_at: Option<u64>,
    counter: &AtomicU64,
    cancelled: &AtomicBool,
) -> Result<(), Stop> {
    let step = (u64::from(mb_per_sec) * MB * dev::SIM_TICK_MS / 1000).max(1);
    let mut done = 0u64;
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Err(Stop::Cancelled);
        }
        if let Some(at) = fail_at {
            if done >= at {
                return Err(Stop::FailedAt(base + at));
            }
        }
        if done >= total {
            return Ok(());
        }
        let mut next = done.saturating_add(step).min(total);
        if let Some(at) = fail_at {
            next = next.min(at);
        }
        done = next;
        counter.store(base + done, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(dev::SIM_TICK_MS)).await;
    }
}

pub async fn simulate_authorization(cfg: &FlashSim) -> bool {
    if cfg.auth_delay_ms > 0 {
        tokio::time::sleep(Duration::from_millis(cfg.auth_delay_ms)).await;
    }
    cfg.outcome != FlashOutcome::AuthDenied
}

fn write_error(at: u64, why: &str) -> AppError {
    match at {
        0 => first_write_err(0, &std::io::Error::other(why)),
        _ => write_failed_err(at, why),
    }
}

pub async fn simulate_block_flash(
    image_size: u64,
    cfg: &FlashSim,
    verify: bool,
    state: Arc<FlashState>,
    on_unplug: impl FnOnce(),
) -> Result<(), AppError> {
    state.reset_progress();
    state.total_bytes.store(image_size, Ordering::SeqCst);
    let fail_at = fail_offset(image_size, cfg.fail_at_percent);

    let write_fail =
        matches!(cfg.outcome, FlashOutcome::WriteError | FlashOutcome::Unplug).then_some(fail_at);
    match run_progress(
        0,
        image_size,
        cfg.write_mb_per_sec,
        write_fail,
        &state.written_bytes,
        &state.is_cancelled,
    )
    .await
    {
        Ok(()) => {}
        Err(Stop::Cancelled) => return Err(crate::flash::cancelled_err()),
        Err(Stop::FailedAt(at)) if cfg.outcome == FlashOutcome::Unplug => {
            on_unplug();
            return Err(write_error(
                at,
                "Device not configured (os error 6), simulated",
            ));
        }
        Err(Stop::FailedAt(at)) => {
            return Err(write_error(
                at,
                "Input/output error (os error 5), simulated",
            ));
        }
    }

    if !verify {
        return Ok(());
    }

    state.is_verifying.store(true, Ordering::SeqCst);
    state.verified_bytes.store(0, Ordering::SeqCst);
    let verify_fail = (cfg.outcome == FlashOutcome::VerifyMismatch).then_some(fail_at);
    match run_progress(
        0,
        image_size,
        cfg.verify_mb_per_sec,
        verify_fail,
        &state.verified_bytes,
        &state.is_cancelled,
    )
    .await
    {
        Ok(()) => Ok(()),
        Err(Stop::Cancelled) => Err(verify_cancelled_err()),
        Err(Stop::FailedAt(at)) => Err(data_mismatch_err(at)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QdlKind {
    Tar,
    Ufs,
}

pub async fn simulate_qdl_flash(
    kind: QdlKind,
    image_size: u64,
    cfg: &FlashSim,
    state: Arc<FlashState>,
    on_unplug: impl FnOnce(),
) -> Result<(), AppError> {
    state.reset_progress();
    state.qdl.is_active.store(true, Ordering::SeqCst);

    for stage in [STAGE_CONNECTING, STAGE_SAHARA, STAGE_CONFIGURING] {
        check_cancelled(&state)?;
        update_qdl_stage(&state, stage);
        tokio::time::sleep(Duration::from_millis(dev::QDL_STAGE_MS)).await;
        if stage == STAGE_SAHARA && cfg.outcome == FlashOutcome::LoaderRefused {
            return Err(AppError::new(ErrorCode::QdlConnectionFailed, "simulated"));
        }
    }
    update_qdl_stage(&state, STAGE_FIREHOSE);

    let partitions: &[&str] = match kind {
        QdlKind::Tar => &dev::QDL_SIM_PARTITIONS,
        QdlKind::Ufs => &[UFS_PARTITION_LABEL],
    };
    let count = partitions.len() as u64;
    state.qdl.partitions_total.store(count, Ordering::SeqCst);
    state.total_bytes.store(image_size, Ordering::SeqCst);

    let fail_at = matches!(cfg.outcome, FlashOutcome::WriteError | FlashOutcome::Unplug)
        .then(|| fail_offset(image_size, cfg.fail_at_percent));
    let mut base = 0u64;
    for (index, name) in partitions.iter().enumerate() {
        let index = index as u64;
        let part = if index + 1 == count {
            image_size - base
        } else {
            image_size / count
        };
        update_qdl_stage(&state, &format!("{STAGE_PARTITION_PREFIX}{name}"));
        let local_fail = fail_at
            .filter(|at| *at >= base && *at < base + part.max(1))
            .map(|at| at - base);
        match run_progress(
            base,
            part,
            cfg.write_mb_per_sec,
            local_fail,
            &state.written_bytes,
            &state.is_cancelled,
        )
        .await
        {
            Ok(()) => {}
            Err(Stop::Cancelled) => return Err(qdl::cancelled()),
            Err(Stop::FailedAt(_)) if cfg.outcome == FlashOutcome::Unplug => {
                on_unplug();
                return Err(AppError::new(ErrorCode::QdlDisconnected, "simulated"));
            }
            Err(Stop::FailedAt(at)) => {
                return Err(qdl::failed(format!(
                    "Firehose program NAKed at byte {at} (simulated)"
                )));
            }
        }
        base += part;
        state
            .qdl
            .partitions_written
            .store(index + 1, Ordering::SeqCst);
    }

    update_qdl_stage(&state, STAGE_RESETTING);
    tokio::time::sleep(Duration::from_millis(dev::QDL_STAGE_MS)).await;
    update_qdl_stage(&state, STAGE_COMPLETE);
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/backend/dev_scenarios/flash_sim.rs"]
mod tests;
