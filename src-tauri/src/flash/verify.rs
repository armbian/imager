// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Shared verification of the exact bytes streamed to the device.

use std::io;
#[cfg(any(test, not(target_os = "windows")))]
use std::io::Read;
use std::sync::atomic::Ordering;

use sha2::{Digest, Sha256};

use crate::config;
use crate::utils::{tagged, ProgressTracker, TAG_CANCELLED};
use crate::{log_error, log_info};

use super::gpt::{Capture, DeviceGeometry, Plan};
use super::{FlashResult, FlashState, FlashWarning};

const MODULE: &str = "flash::verify";

pub(crate) const TAG_VERIFY_MISMATCH: &str = "[VERIFY_MISMATCH]";
pub(crate) const TAG_VERIFY_READ_FAILED: &str = "[VERIFY_READ_FAILED]";
const VERIFY_CANCELLED: &str = "Verification cancelled";

pub(crate) fn verify_cancelled_err() -> String {
    tagged(TAG_CANCELLED, VERIFY_CANCELLED)
}

#[cfg(debug_assertions)]
pub(crate) fn data_mismatch_err(offset: u64) -> String {
    tagged(
        TAG_VERIFY_MISMATCH,
        format!("Verification failed: data mismatch at byte {offset}"),
    )
}

pub(crate) fn read_failed_err(offset: u64, e: impl std::fmt::Display) -> String {
    tagged(
        TAG_VERIFY_READ_FAILED,
        format!("Failed to read device at byte {offset}: {e}"),
    )
}

pub(crate) struct ImageStream {
    size: u64,
    offset: u64,
    digest: Sha256,
    gpt: Option<Capture>,
}

impl ImageStream {
    pub(crate) fn new(size: u64, geometry: DeviceGeometry) -> Self {
        Self {
            size,
            offset: 0,
            digest: Sha256::new(),
            gpt: Capture::new(size, geometry),
        }
    }

    pub(crate) fn update(&mut self, data: &[u8]) {
        let end = self.offset.saturating_add(data.len() as u64);
        if end <= self.size {
            self.digest.update(data);
            if let Some(gpt) = &mut self.gpt {
                gpt.update(self.offset, data);
            }
        }
        self.offset = end;
    }

    pub(crate) fn finish(self) -> Result<WrittenImage, String> {
        let Self {
            size,
            offset,
            digest,
            gpt,
        } = self;
        if offset != size || size == 0 {
            return Err(super::image_length_changed_err(offset, size));
        }
        Ok(WrittenImage {
            size,
            digest: digest.finalize().into(),
            gpt,
        })
    }
}

pub(crate) struct WrittenImage {
    size: u64,
    digest: [u8; 32],
    gpt: Option<Capture>,
}

pub(crate) struct VerifiedImage(WrittenImage);

impl VerifiedImage {
    pub(crate) fn native_result(self) -> FlashResult {
        if self.plan().is_some() {
            log_info!(MODULE, "Backup GPT left unchanged: the native device handle is not qualified for relocation");
            return FlashResult {
                warning: Some(FlashWarning::GptRelocateSkipped),
            };
        }
        FlashResult::default()
    }

    fn plan(self) -> Option<Plan> {
        match self.0.gpt?.plan() {
            Ok(plan) => Some(plan),
            Err(reason) => {
                log_info!(MODULE, "Backup GPT left unchanged: {reason}");
                None
            }
        }
    }

    #[cfg(test)]
    pub(super) fn into_relocation(self) -> (u64, [u8; 32], Option<Plan>) {
        (self.0.size, self.0.digest, self.plan())
    }
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn verify_data<R: Read>(
    image: WrittenImage,
    device: &mut R,
    state: &FlashState,
) -> Result<VerifiedImage, String> {
    let mut buffer = vec![0; config::flash::CHUNK_SIZE];
    verify_with(image, state, &mut buffer, 1, |_, buf| {
        device.read_exact(buf)
    })
}

pub(crate) fn verify_with(
    image: WrittenImage,
    state: &FlashState,
    buffer: &mut [u8],
    sector: usize,
    mut read: impl FnMut(u64, &mut [u8]) -> io::Result<()>,
) -> Result<VerifiedImage, String> {
    debug_assert!(!buffer.is_empty() && buffer.len().is_multiple_of(sector));
    state.is_verifying.store(true, Ordering::SeqCst);
    state.verified_bytes.store(0, Ordering::SeqCst);

    let mut digest = Sha256::new();
    let mut verified = 0;
    let mut tracker = ProgressTracker::new(
        "Verify",
        MODULE,
        image.size,
        config::logging::WRITE_LOG_INTERVAL_MB,
    );
    log_info!(
        MODULE,
        "Starting verification of {} written bytes",
        image.size
    );
    while verified < image.size {
        if state.is_cancelled.load(Ordering::SeqCst) {
            return Err(verify_cancelled_err());
        }
        let count = (image.size - verified).min(buffer.len() as u64) as usize;
        let padded = super::padded_len(count, sector);
        read(verified, &mut buffer[..padded]).map_err(|e| {
            if e.kind() == io::ErrorKind::UnexpectedEof {
                tagged(
                    TAG_VERIFY_MISMATCH,
                    format!("Short device read at byte {verified}: expected {padded} bytes"),
                )
            } else {
                read_failed_err(verified, e)
            }
        })?;
        digest.update(&buffer[..count]);
        verified += count as u64;
        if verified < image.size {
            state.verified_bytes.store(verified, Ordering::SeqCst);
        }
        tracker.update(count as u64);
    }
    if state.is_cancelled.load(Ordering::SeqCst) {
        return Err(verify_cancelled_err());
    }
    let actual: [u8; 32] = digest.finalize().into();
    if actual != image.digest {
        let error = tagged(
            TAG_VERIFY_MISMATCH,
            "Device read-back does not match the SHA-256 digest of the written image",
        );
        log_error!(MODULE, "{}", error);
        return Err(error);
    }
    state.verified_bytes.store(verified, Ordering::SeqCst);
    tracker.finish();
    Ok(VerifiedImage(image))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn stream(image: &[u8], size: u64) -> ImageStream {
        let mut stream = ImageStream::new(
            size,
            DeviceGeometry {
                size,
                sector_size: 512,
            },
        );
        for chunk in image.chunks(17) {
            stream.update(chunk);
        }
        stream
    }

    fn verify(
        stream: ImageStream,
        read: impl FnMut(u64, &mut [u8]) -> io::Result<()>,
    ) -> Result<VerifiedImage, String> {
        verify_with(stream.finish()?, &FlashState::new(), &mut [0; 512], 1, read)
    }

    #[test]
    fn verifies_exact_stream_across_chunk_boundaries() {
        let bytes = vec![7; 1000];
        let mut device = Cursor::new(&bytes);
        assert!(verify(stream(&bytes, 1000), |_, buf| device.read_exact(buf)).is_ok());
    }

    #[test]
    fn mutable_source_cannot_redefine_expected_device_content() {
        let mut image = vec![7; 1000];
        let written = stream(&image, 1000);
        image[980] = 8;
        let mut device = Cursor::new(&image);
        assert!(
            matches!(verify(written, |_, buf| device.read_exact(buf)), Err(e) if e.starts_with(TAG_VERIFY_MISMATCH))
        );
    }

    #[test]
    fn short_stream_and_short_device_are_refused() {
        let mut device = Cursor::new([7; 10]);
        for bytes in [0, 10, 1001] {
            assert!(
                matches!(stream(&vec![7; bytes], 1000).finish(), Err(e) if e.starts_with(crate::utils::TAG_IMAGE_INVALID))
            );
        }
        assert!(
            matches!(verify(stream(&[7; 1000], 1000), |_, buf| device.read_exact(buf)), Err(e) if e.starts_with(TAG_VERIFY_MISMATCH))
        );
    }

    #[test]
    fn read_error_is_distinct_from_mismatch() {
        assert!(
            matches!(verify(stream(&[7; 10], 10), |_, _| Err(io::Error::other("boom"))), Err(e) if e.starts_with(TAG_VERIFY_READ_FAILED))
        );
    }

    #[test]
    fn cancellation_while_reading_last_chunk_never_issues_proof() {
        let state = FlashState::new();
        let result = verify_with(
            stream(&[7; 10], 10).finish().unwrap(),
            &state,
            &mut [0; 512],
            1,
            |_, buf| {
                buf.fill(7);
                state.request_cancel();
                Ok(())
            },
        );
        assert!(matches!(result, Err(e) if e == verify_cancelled_err()));
    }

    #[test]
    fn partial_sector_verifies_only_the_streamed_bytes_after_complete_physical_read() {
        let mut calls = Vec::new();
        let result = verify_with(
            stream(&[7; 520], 520).finish().unwrap(),
            &FlashState::new(),
            &mut [0; 512],
            512,
            |offset, buf| {
                calls.push((offset, buf.len()));
                buf.fill(7);
                if offset == 512 {
                    buf[8..].fill(0);
                }
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(calls, [(0, 512), (512, 512)]);
    }
}
