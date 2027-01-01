// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Decompression of OS images in XZ, GZ, BZ2 and ZST.

use std::fs::File;
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::Path;

use crate::config;
use crate::errors::{AppError, ErrorCode};
use crate::flash::{check_capacity, FlashState};
use crate::log_info;
use crate::utils::{
    head_unpacker, missing_or, not_saved, says_damaged, unpacker, xz_unpacked_size, ProgressTracker,
};
use crate::working_copy::{cancel_check, PrepError, PrepStageGuard, WorkingCopy};

const MODULE: &str = "decompress";

const XZ: &str = "xz";

fn extension(path: &Path) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ext.to_lowercase()
}

/// The first `len` bytes of an image, unpacked when the file is compressed; fewer when it is shorter.
pub fn read_image_head(path: &Path, len: usize) -> std::io::Result<Vec<u8>> {
    let file = BufReader::new(File::open(path)?);
    let mut head = Vec::with_capacity(len);
    head_unpacker(&extension(path), file)?
        .take(len as u64)
        .read_to_end(&mut head)?;
    Ok(head)
}

fn unpack_failed(code: ErrorCode, e: &std::io::Error) -> PrepError {
    PrepError::Image(AppError::new(code, e).context("Failed to unpack the image"))
}

fn read_failed(e: &std::io::Error) -> PrepError {
    let code = if says_damaged(e) {
        ErrorCode::ImageDamaged
    } else {
        ErrorCode::DecompressFailed
    };
    unpack_failed(code, e)
}

fn write_failed(e: &std::io::Error) -> PrepError {
    PrepError::Image(not_saved("Failed to save the unpacked image", e))
}

/// Unpack `source` into a working copy in `dir`, checking every checksum in it. Stops once it passes `capacity`.
pub fn unpack(
    source: &Path,
    dir: &Path,
    capacity: Option<u64>,
    state: &FlashState,
) -> Result<WorkingCopy, PrepError> {
    cancel_check(state)?;
    let _stage = PrepStageGuard::start(state, config::flash::PREP_STAGE_DECOMPRESSING);
    let fits = |bytes: u64| match capacity {
        Some(room) => check_capacity(bytes, room).map_err(PrepError::Image),
        None => Ok(()),
    };

    let ext = extension(source);
    let mut input = File::open(source)
        .map_err(|e| unpack_failed(missing_or(ErrorCode::DecompressFailed, &e), &e))?;
    let announced = (ext == XZ).then(|| xz_unpacked_size(&mut input)).flatten();
    if let Some(bytes) = announced.filter(|bytes| *bytes > 0) {
        fits(bytes)?;
    }
    let input = BufReader::with_capacity(config::download::DECOMPRESS_BUFFER_SIZE, input);
    let mut decoder = unpacker(&ext, input).map_err(|e| read_failed(&e))?;

    // Declared before the writer: a file still open cannot always be removed.
    let (copy, file) = WorkingCopy::create(dir).map_err(|e| write_failed(&e))?;
    let mut output = BufWriter::with_capacity(config::download::DECOMPRESS_BUFFER_SIZE, file);
    log_info!(
        MODULE,
        "Unpacking {} -> {}",
        source.display(),
        copy.path().display()
    );

    let mut buffer = vec![0u8; config::download::CHUNK_SIZE];
    let mut tracker = ProgressTracker::new(
        "Unpack",
        MODULE,
        announced.unwrap_or(0),
        config::logging::DECOMPRESS_LOG_INTERVAL_MB,
    );
    let mut unpacked = 0u64;
    loop {
        cancel_check(state)?;
        let read = match decoder.read(&mut buffer) {
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            read => read.map_err(|e| read_failed(&e))?,
        };
        if read == 0 {
            break;
        }
        unpacked += read as u64;
        fits(unpacked)?;
        output
            .write_all(&buffer[..read])
            .map_err(|e| write_failed(&e))?;
        tracker.update(read as u64);
    }
    // A disk can refuse data it already took: only the sync says so, and the check of the write reads this copy.
    output
        .into_inner()
        .map_err(|e| e.into_error())
        .and_then(|file| file.sync_all())
        .map_err(|e| write_failed(&e))?;
    tracker.finish();

    if unpacked == 0 {
        let code = if ext == XZ {
            ErrorCode::ImageDamaged
        } else {
            ErrorCode::ImageInvalid
        };
        let error = AppError::new(code, "the archive holds nothing");
        return Err(PrepError::Image(error));
    }
    Ok(copy)
}

#[cfg(test)]
#[path = "../../tests/backend/decompress.rs"]
mod tests;
