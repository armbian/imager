// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! From the chosen file to the write: unpacked, with its profile, on the disk that was confirmed.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::autoconfig::{prepare_flash_copy, validate_profile, AutoconfigConfig};
use crate::cache::remove_damaged_archive;
use crate::decompress::unpack;
use crate::devices::target::DiskIdentity;
use crate::errors::{AppError, ErrorCode};
use crate::flash::{check_capacity, FlashState};
use crate::log_error;
use crate::utils::{check_image, needs_decompression};
use crate::working_copy::{ImageSource, PrepError, WorkingCopy};

const MODULE: &str = "prepare";

pub(crate) struct ImageJob {
    pub image: PathBuf,
    /// Where the working copies of this write go.
    pub copies: PathBuf,
    pub profile: Option<AutoconfigConfig>,
    pub state: Arc<FlashState>,
}

/// The image as a writer takes it: never compressed, and never the original when it had to change.
pub(crate) async fn prepare_image(
    job: ImageJob,
    capacity: Option<u64>,
) -> Result<ImageSource, PrepError> {
    let ImageJob {
        image,
        copies,
        profile,
        state,
    } = job;
    let size = check_image(&image).map_err(PrepError::Image)?;
    if let Some(profile) = &profile {
        validate_profile(profile).map_err(PrepError::Failed)?;
    }

    let source = if needs_decompression(&image) {
        ImageSource::Copy(unpack_archive(image, copies.clone(), capacity, state.clone()).await?)
    } else {
        if let Some(room) = capacity {
            check_capacity(size, room).map_err(PrepError::Image)?;
        }
        ImageSource::File(image)
    };
    match profile {
        Some(profile) => prepare_flash_copy(source, copies, profile, state)
            .await
            .map(ImageSource::Copy),
        None => Ok(source),
    }
}

async fn unpack_archive(
    image: PathBuf,
    copies: PathBuf,
    capacity: Option<u64>,
    state: Arc<FlashState>,
) -> Result<WorkingCopy, PrepError> {
    tokio::task::spawn_blocking(move || {
        unpack_or_discard(&image, &copies, capacity, &state, remove_damaged_archive)
    })
    .await
    .unwrap_or_else(|e| {
        let stopped = format!("Unpacking stopped: {e}");
        let error = AppError::new(ErrorCode::DecompressFailed, stopped);
        Err(PrepError::Image(error))
    })
}

fn unpack_or_discard(
    image: &Path,
    copies: &Path,
    capacity: Option<u64>,
    state: &FlashState,
    remove: impl FnOnce(&Path),
) -> Result<WorkingCopy, PrepError> {
    unpack(image, copies, capacity, state).inspect_err(|e| {
        if let PrepError::Image(error) = e {
            log_error!(MODULE, "{} not unpacked: {}", image.display(), error);
            if costs_the_file(error) {
                remove(image);
            }
        }
    })
}

/// Memory, space, a failed read or a cancel say nothing about the archive: only its own content does.
pub(crate) fn costs_the_file(error: &AppError) -> bool {
    error.code() == ErrorCode::ImageDamaged
}

/// Unpacking can take a minute: the disk is looked for before it, and again when only the write is left.
pub(crate) async fn prepare_and_write<T, R, W>(
    job: ImageJob,
    find_target: impl Fn() -> R,
    write: impl FnOnce(ImageSource, T) -> W,
) -> Result<(), AppError>
where
    T: AsRef<DiskIdentity>,
    R: Future<Output = Result<T, AppError>>,
    W: Future<Output = Result<(), AppError>>,
{
    let refuse = |e: AppError| {
        log_error!(MODULE, "Refusing to write: {}", e);
        e
    };
    let state = job.state.clone();
    let confirmed = find_target().await?;
    let confirmed = confirmed.as_ref();

    let image = prepare_image(job, Some(confirmed.size()))
        .await
        .map_err(PrepError::into_flash_error)?;
    state.ensure_not_cancelled()?;

    let target = find_target().await?;
    confirmed.check_unchanged(target.as_ref()).map_err(refuse)?;
    check_image(image.path())
        .and_then(|size| check_capacity(size, target.as_ref().size()))
        .map_err(refuse)?;
    state.ensure_not_cancelled()?;
    write(image, target).await
}

#[cfg(test)]
#[path = "../../../tests/backend/commands/prepare.rs"]
mod tests;
