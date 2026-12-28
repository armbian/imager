// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Image data on its way to a partition: read, padded and sent one write command at a time.

use std::io::{ErrorKind, Read};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use qdl::firehose_program_storage;

use super::flash::check_cancelled;
use super::link::{Board, StopReason};
use super::{QDL_CANCELLED_ERROR, TAG_QDL_ERROR};
use crate::flash::FlashState;
use crate::log_info;
use crate::utils::{tagged, TAG_IMAGE_INVALID};

#[derive(Debug)]
pub enum ProgramError {
    /// The board said no to the first command, so it holds nothing of the image.
    Refused(String),
    Failed(String),
}

impl std::fmt::Display for ProgramError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Refused(text) | Self::Failed(text)) = self;
        f.write_str(text)
    }
}

pub struct Target<'a> {
    pub label: &'a str,
    pub sectors: usize,
    pub slot: u8,
    pub phys_part_idx: u8,
    pub start_sector: &'a str,
}

/// A cancel ends between two commands, where the board can still be told to restart.
pub fn program_in_pieces<R: Read, F: FnMut(u64)>(
    device: &mut Board,
    reader: &mut ImageReader<R, F>,
    target: &Target,
) -> Result<(), ProgramError> {
    let failed = |text: String| ProgramError::Failed(text);
    let label = target.label;
    // Only the backup partition table has an expression here, counted from the end of the disk.
    let first = target.start_sector.parse::<u64>().ok();
    if first.is_some_and(|first| first.checked_add(target.sectors as u64).is_none()) {
        let reason = format!("{label} starts past the end of any disk");
        return Err(failed(tagged(TAG_IMAGE_INVALID, reason)));
    }
    let most = (device.rw.piece_bytes / device.fh_cfg.storage_sector_size).max(1);
    let piece = first.map_or(target.sectors, |_| most);
    reader.ends_soon = piece <= most;

    let mut done = 0;
    while done < target.sectors {
        check_cancelled(&reader.state).map_err(failed)?;
        let start_sector = first.map_or_else(
            || target.start_sector.to_string(),
            |first| (first + done as u64).to_string(),
        );
        let sectors = piece.min(target.sectors - done);
        let sent_before = reader.bytes_transferred;
        firehose_program_storage(
            device,
            reader,
            label,
            sectors,
            target.slot,
            target.phys_part_idx,
            &start_sector,
        )
        .map_err(|e| {
            let text = format!("{e:#}");
            let refused = text.contains("NAKed")
                && reader.bytes_transferred == sent_before
                && device.rw.stop.check().is_ok();
            match (refused, done) {
                (true, 0) => ProgramError::Refused(text),
                (true, _) => {
                    let reason = format!("The board refused to go on at sector {start_sector}");
                    failed(tagged(TAG_QDL_ERROR, reason))
                }
                _ => failed(text),
            }
        })?;
        done += sectors;
        if reader.cancelled {
            log_info!(
                "qdl::flash",
                "Cancelled in {label} after {done} of {} sectors",
                target.sectors
            );
            return Err(failed(QDL_CANCELLED_ERROR.to_string()));
        }
    }
    Ok(())
}

/// Image source for the qdl crate, which unwraps a read error and reads each block once, ignoring the count.
pub struct ImageReader<R: Read, F: FnMut(u64)> {
    inner: R,
    /// Image bytes still to come. After them the last sector is filled with zeros.
    left: u64,
    bytes_transferred: u64,
    on_progress: F,
    state: Arc<FlashState>,
    stop: StopReason,
    /// The command being sent is short enough to be finished after a cancel.
    ends_soon: bool,
    /// The cancel came while there was still data to send.
    cancelled: bool,
}

impl<R: Read, F: FnMut(u64)> ImageReader<R, F> {
    pub fn new(
        inner: R,
        len: u64,
        state: Arc<FlashState>,
        stop: StopReason,
        on_progress: F,
    ) -> Self {
        Self {
            inner,
            left: len,
            bytes_transferred: 0,
            on_progress,
            state,
            stop,
            ends_soon: false,
            cancelled: false,
        }
    }
}

impl<R: Read, F: FnMut(u64)> Read for ImageReader<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.state.is_cancelled.load(Ordering::SeqCst) {
            self.cancelled = true;
            if !self.ends_soon {
                self.stop.set(QDL_CANCELLED_ERROR);
                return Ok(0);
            }
        }
        let wanted = buf.len().min(self.left.try_into().unwrap_or(usize::MAX));
        let mut filled = 0;
        while filled < wanted {
            let problem = match self.inner.read(&mut buf[filled..wanted]) {
                Ok(0) => "it became shorter during the flash".to_string(),
                Ok(n) => {
                    filled += n;
                    continue;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => e.to_string(),
            };
            let reason = format!("Could not read the image: {problem}");
            self.stop.set(tagged(TAG_QDL_ERROR, reason));
            return Ok(0);
        }
        self.left -= filled as u64;
        self.bytes_transferred += buf.len() as u64;
        (self.on_progress)(self.bytes_transferred);
        Ok(filled)
    }
}
