// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Shared verification logic for all platforms.

#![allow(dead_code)]

use crate::config;
use crate::errors::{AppError, ErrorCode};
use crate::utils::{bytes_to_gb, ProgressTracker};
use crate::{log_error, log_info};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::FlashState;

const MODULE: &str = "flash::verify";

pub(crate) const VERIFY_CANCELLED: &str = "Verification cancelled";

pub(crate) fn verify_cancelled_err() -> AppError {
    AppError::new(ErrorCode::Cancelled, VERIFY_CANCELLED)
}

pub(crate) fn data_mismatch_err(offset: u64) -> AppError {
    AppError::new(
        ErrorCode::VerifyMismatch,
        format!("Verification failed: data mismatch at byte {}", offset),
    )
}

/// Fewer bytes than asked, so nothing was compared. Linux reads none, without an error, from a disk that was pulled out
pub(crate) fn short_read_err(offset: u64, expected: usize, got: usize) -> AppError {
    let e = AppError::new(
        ErrorCode::VerifyReadFailed,
        format!(
            "Verification failed: size mismatch at byte {} (expected {}, got {})",
            offset, expected, got
        ),
    );
    log_error!(MODULE, "{}", e);
    e
}

/// Verification reader trait for platform-specific device reading
pub trait VerificationReader: Read + Send {}

impl<T: Read + Send> VerificationReader for T {}

/// Seek the image handle the writer used back to its start for the read-back.
pub(crate) fn rewind_image(image_file: &mut File) -> Result<(), AppError> {
    image_file
        .seek(SeekFrom::Start(0))
        .map(|_| ())
        .map_err(|e| {
            AppError::new(
                ErrorCode::VerifyReadFailed,
                format!("Failed to rewind image for verification: {}", e),
            )
        })
}

/// Refuse a verification with nothing to compare, or one where the image ended early.
pub(crate) fn check_verified_length(verified: u64, image_size: u64) -> Result<(), AppError> {
    let e = if image_size == 0 {
        AppError::new(
            ErrorCode::ImageInvalid,
            "nothing to verify: image length is 0",
        )
    } else if verified < image_size {
        super::image_length_changed_err(verified, image_size)
    } else {
        return Ok(());
    };
    log_error!(MODULE, "Verification failed: {}", e);
    Err(e)
}

/// Verify written data by comparing the image, read from its start, against a device reader.
pub fn verify_data<I: Read, R: Read>(
    image_file: &mut I,
    device_reader: &mut R,
    state: Arc<FlashState>,
) -> Result<(), AppError> {
    state.is_verifying.store(true, Ordering::SeqCst);
    state.verified_bytes.store(0, Ordering::SeqCst);

    let chunk_size = config::flash::CHUNK_SIZE;
    let mut image_buffer = vec![0u8; chunk_size];
    let mut device_buffer = vec![0u8; chunk_size];
    let mut verified: u64 = 0;

    let image_size = state.total_bytes.load(Ordering::SeqCst);

    let mut tracker = ProgressTracker::new(
        "Verify",
        MODULE,
        image_size,
        config::logging::WRITE_LOG_INTERVAL_MB,
    );

    log_info!(
        MODULE,
        "Starting verification of {} bytes ({:.2} GB)",
        image_size,
        bytes_to_gb(image_size)
    );

    while verified < image_size {
        if state.is_cancelled.load(Ordering::SeqCst) {
            return Err(verify_cancelled_err());
        }

        let to_read = std::cmp::min(chunk_size as u64, image_size - verified) as usize;

        let image_read = image_file
            .read(&mut image_buffer[..to_read])
            .map_err(super::image_read_err)?;

        if image_read == 0 {
            break;
        }

        // Read the matching byte count back from the device.
        let mut device_read = 0;
        while device_read < image_read {
            let n = device_reader
                .read(&mut device_buffer[device_read..image_read])
                .map_err(|e| {
                    AppError::new(
                        ErrorCode::VerifyReadFailed,
                        format!("Failed to read device: {}", e),
                    )
                })?;
            if n == 0 {
                break;
            }
            device_read += n;
        }

        if device_read != image_read {
            return Err(short_read_err(verified, image_read, device_read));
        }

        if image_buffer[..image_read] != device_buffer[..device_read] {
            log_error!(
                MODULE,
                "Verification failed: data mismatch at byte {}",
                verified
            );
            return Err(data_mismatch_err(verified));
        }

        verified += image_read as u64;
        state.verified_bytes.store(verified, Ordering::SeqCst);

        tracker.update(image_read as u64);
    }

    check_verified_length(verified, image_size)?;
    tracker.finish();
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/backend/flash/verify.rs"]
mod tests;
