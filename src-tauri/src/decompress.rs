// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Decompression of OS images in XZ, GZ, BZ2 and ZST.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::config;
use crate::download::DownloadState;
use crate::utils::{
    discard_if_empty, ensure_regular_nonempty, head_unpacker, save_failed, strip_compression_ext,
    tagged, unpacker, ProgressTracker, TAG_CANCELLED,
};
use crate::{log_info, log_warn};

const MODULE: &str = "decompress";

pub(crate) const TAG_DECOMPRESS_FAILED: &str = "[DECOMPRESS_FAILED]";
const DECOMPRESS_CANCELLED: &str = "Decompression cancelled";
const OPEN_INPUT_FAILED: &str = "Failed to open input file";

fn decompress_err(what: &str, e: impl std::fmt::Display) -> String {
    tagged(TAG_DECOMPRESS_FAILED, format!("{}: {}", what, e))
}

/// Check if a file needs decompression based on extension
pub fn needs_decompression(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    config::images::COMPRESSED_EXTENSIONS.contains(&ext.to_lowercase().as_str())
}

/// The first `len` bytes of an image, unpacked when the file is compressed; fewer when it is shorter.
pub fn read_image_head(path: &Path, len: usize) -> std::io::Result<Vec<u8>> {
    let file = BufReader::new(File::open(path)?);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut head = Vec::with_capacity(len);
    head_unpacker(ext, file)?
        .take(len as u64)
        .read_to_end(&mut head)?;
    Ok(head)
}

/// Unpack a file; `ext` says how it is compressed. Every checksum in it is verified.
pub fn decompress_with(
    ext: &str,
    input_path: &Path,
    output_path: &Path,
    state: &Arc<DownloadState>,
) -> Result<(), String> {
    let input_file = File::open(input_path).map_err(|e| decompress_err(OPEN_INPUT_FAILED, e))?;
    let buf_reader = BufReader::with_capacity(config::download::DECOMPRESS_BUFFER_SIZE, input_file);
    let mut decoder =
        unpacker(ext, buf_reader).map_err(|e| decompress_err("Failed to create decoder", e))?;

    let output_file =
        File::create(output_path).map_err(|e| save_failed("Failed to create output file", &e))?;

    let mut buf_writer =
        BufWriter::with_capacity(config::download::DECOMPRESS_BUFFER_SIZE, output_file);
    let mut buffer = vec![0u8; config::download::CHUNK_SIZE];

    // Decompressed size is unknown, so track output bytes against a total of 0.
    let operation_name = format!("Decompress ({})", ext);
    let mut tracker = ProgressTracker::new(
        &operation_name,
        MODULE,
        0,
        config::logging::DECOMPRESS_LOG_INTERVAL_MB,
    );

    loop {
        if state.is_cancelled.load(Ordering::SeqCst) {
            drop(buf_writer);
            let _ = std::fs::remove_file(output_path);
            return Err(tagged(TAG_CANCELLED, DECOMPRESS_CANCELLED));
        }

        let bytes_read = decoder
            .read(&mut buffer)
            .map_err(|e| decompress_err(&format!("{} decompression error", ext), e))?;

        if bytes_read == 0 {
            break;
        }

        buf_writer
            .write_all(&buffer[..bytes_read])
            .map_err(|e| save_failed("Failed to write decompressed data", &e))?;

        tracker.update(bytes_read as u64);
    }

    buf_writer
        .flush()
        .map_err(|e| save_failed("Failed to flush output", &e))?;

    tracker.finish();

    Ok(())
}

/// Decompress a local custom-image file, returning the decompressed path.
pub fn decompress_local_file(
    input_path: &Path,
    state: &Arc<DownloadState>,
) -> Result<PathBuf, String> {
    // Decompress into the cache dir, not the user's directory.
    decompress_local_file_in(input_path, &crate::utils::custom_decompress_dir(), state)
}

fn decompress_local_file_in(
    input_path: &Path,
    out_dir: &Path,
    state: &Arc<DownloadState>,
) -> Result<PathBuf, String> {
    let filename = input_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid filename")?;

    let input_len = ensure_regular_nonempty(input_path)?;

    let base_filename = strip_compression_ext(filename);

    // Timestamp suffix keeps concurrent decompressions from colliding.
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| format!("Failed to get timestamp: {}", e))?
        .as_millis();

    let output_filename = format!("{}-{}", base_filename, timestamp);

    std::fs::create_dir_all(out_dir)
        .map_err(|e| save_failed("Failed to create cache directory", &e))?;

    let output_path = out_dir.join(&output_filename);

    if output_path.exists() && discard_if_empty(&output_path).is_ok() {
        log_info!(
            MODULE,
            "Decompressed file already exists: {}",
            output_path.display()
        );
        return Ok(output_path);
    }

    state.is_decompressing.store(true, Ordering::SeqCst);
    state.total_bytes.store(input_len, Ordering::SeqCst);

    log_info!(
        MODULE,
        "Decompressing custom image: {} -> {}",
        input_path.display(),
        output_path.display()
    );

    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let result = if needs_decompression(input_path) {
        decompress_with(ext, input_path, &output_path, state)
    } else {
        Err(format!("Unsupported compression format for: {}", filename))
    };

    state.is_decompressing.store(false, Ordering::SeqCst);

    if let Err(e) = result {
        if output_path.is_file() {
            match std::fs::remove_file(&output_path) {
                Ok(()) => log_warn!(MODULE, "Removed partial output {}", output_path.display()),
                Err(rm) => log_warn!(
                    MODULE,
                    "Failed to remove partial output {}: {}",
                    output_path.display(),
                    rm
                ),
            }
        }
        return Err(e);
    }

    let output_len = discard_if_empty(&output_path)?;
    log_info!(
        MODULE,
        "Decompression complete: {} ({} bytes)",
        output_path.display(),
        output_len
    );

    Ok(output_path)
}

#[cfg(test)]
#[path = "../../tests/backend/decompress.rs"]
mod tests;
