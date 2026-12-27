// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! The USB link handed to the qdl crate, which unwraps an image read error and answers a failed write with another write.

use std::fmt::Display;
use std::io::{BufRead, Error, ErrorKind, Read, Result, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use qdl::types::{QdlDevice, QdlReadWrite};

use super::flash::check_cancelled;
use super::{TAG_QDL_DISCONNECTED, TAG_QDL_ERROR};
use crate::config::flash::QDL_SILENT_READS;
use crate::flash::FlashState;
use crate::utils::tagged;

pub type Board = QdlDevice<BoardLink>;

#[derive(Default)]
struct Stop {
    reason: Option<String>,
    reported: bool,
}

impl Stop {
    fn error(&self) -> Option<Error> {
        self.reason.clone().map(Error::other)
    }
}

/// Why nothing more may reach the board. The first reason stays.
#[derive(Clone, Default)]
pub struct StopReason(Arc<Mutex<Stop>>);

impl StopReason {
    fn lock(&self) -> MutexGuard<'_, Stop> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns the reason that holds, this one or an earlier one.
    pub fn set(&self, reason: impl Display) -> Error {
        let mut stop = self.lock();
        let reason = stop.reason.get_or_insert_with(|| reason.to_string());
        Error::other(reason.clone())
    }

    pub fn check(&self) -> Result<()> {
        self.lock().error().map_or(Ok(()), Err)
    }
}

/// How much trouble the link forgives.
#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    /// Sahara: the crate deals with every error.
    Loading,
    /// The welcome, and after a restart: a timeout only means the board has nothing more to say.
    Listening,
    /// Every other command: the crate would take a log line followed by silence as a yes, so silence ends the session.
    Answering,
}

/// Image data always comes in whole sectors, a command never does.
fn is_restart(packet: &[u8]) -> bool {
    !packet.len().is_multiple_of(512) && packet.windows(6).any(|part| part == b"<power")
}

pub struct BoardLink {
    usb: Box<dyn QdlReadWrite>,
    state: Arc<FlashState>,
    pub stop: StopReason,
    pub phase: Phase,
    restart_sent: bool,
}

impl BoardLink {
    pub fn new(usb: Box<dyn QdlReadWrite>, state: Arc<FlashState>) -> Self {
        Self {
            usb,
            state,
            stop: StopReason::default(),
            phase: Phase::Loading,
            restart_sent: false,
        }
    }

    fn lost(&self, error: Error) -> Error {
        if self.phase == Phase::Loading {
            return match error.kind() {
                // write_all and skip_until would retry it forever.
                ErrorKind::Interrupted => Error::other(error),
                _ => error,
            };
        }
        self.stop.set(tagged(TAG_QDL_DISCONNECTED, error))
    }
}

impl Write for BoardLink {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        // A loader being sent may hold the same text.
        if self.phase != Phase::Loading && is_restart(buf) {
            self.phase = Phase::Listening;
            // The crate answers a refused restart with another one, without end.
            if std::mem::replace(&mut self.restart_sent, true) {
                let refused = "The board refused to restart";
                self.stop.set(tagged(TAG_QDL_ERROR, refused));
            }
        }
        if self.stop.check().is_ok() {
            match self.usb.write(buf) {
                Ok(n) if n == buf.len() || self.phase == Phase::Loading => return Ok(n),
                Ok(n) => {
                    let part = format!("The board took {n} of {} bytes", buf.len());
                    self.stop.set(tagged(TAG_QDL_ERROR, part));
                }
                Err(e) if self.phase == Phase::Loading => return Err(self.lost(e)),
                Err(e) => drop(self.lost(e)),
            }
        }
        let mut stop = self.stop.lock();
        match stop.error() {
            Some(error) if !std::mem::replace(&mut stop.reported, true) => Err(error),
            // Dropped as if sent: the crate stops writing only to read the answer, and that read always fails.
            _ => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> Result<()> {
        self.stop.check()?;
        self.usb.flush()
    }
}

impl Read for BoardLink {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.stop.check()?;
        self.usb.read(buf).map_err(|e| self.lost(e))
    }
}

impl BufRead for BoardLink {
    fn fill_buf(&mut self) -> Result<&[u8]> {
        self.stop.check()?;
        let mut silent = 0;
        loop {
            match self.usb.fill_buf().map(<[u8]>::is_empty) {
                Ok(true) => return Ok(&[]),
                Ok(false) => break,
                Err(e) if e.kind() != ErrorKind::TimedOut => return Err(self.lost(e)),
                Err(e) if self.phase == Phase::Loading => return Err(e),
                // Still a timeout for the crate, with a text for the user if no message came at all.
                Err(e) if self.phase == Phase::Listening => {
                    let text = tagged(TAG_QDL_DISCONNECTED, e);
                    return Err(Error::new(ErrorKind::TimedOut, text));
                }
                Err(e) => match check_cancelled(&self.state) {
                    Err(cancelled) => return Err(self.stop.set(cancelled)),
                    Ok(()) if silent + 1 < QDL_SILENT_READS => silent += 1,
                    Ok(()) => return Err(self.lost(e)),
                },
            }
        }
        // Already buffered, so this does not read from USB again.
        self.usb.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.usb.consume(amount);
    }
}

impl QdlReadWrite for BoardLink {}
