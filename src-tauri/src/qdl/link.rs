// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! The USB link handed to the qdl crate, which unwraps an image read error and answers a failed write with another write.

use std::error::Error as StdError;
use std::fmt::Display;
use std::io::{BufRead, Error, ErrorKind, Read, Result, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use qdl::types::{QdlDevice, QdlReadWrite};

use super::failed;
use super::flash::check_cancelled;
use crate::config::flash::{QDL_PIECE_BYTES, QDL_SILENT_READS};
use crate::errors::{AppError, ErrorCode};
use crate::flash::FlashState;

const SAHARA_READ_DATA: u32 = 3;
const SAHARA_END_OF_IMAGE: u32 = 4;
const SAHARA_READ_DATA_64: u32 = 0x12;

pub type Board = QdlDevice<BoardLink>;

#[derive(Default)]
struct Stop {
    reason: Option<AppError>,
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
    pub fn set(&self, reason: AppError) -> Error {
        let mut stop = self.lock();
        Error::other(stop.reason.get_or_insert(reason).clone())
    }

    pub fn check(&self) -> Result<()> {
        self.lock().error().map_or(Ok(()), Err)
    }
}

/// The code the link put in an error of the crate. Not the reason to stop: after a refusal that one only says that the board left.
pub fn code_of(error: &(dyn StdError + 'static)) -> Option<ErrorCode> {
    // An `io::Error` does not give what it holds as its source, so each one is opened.
    std::iter::successors(Some(error), |error| (*error).source())
        .find_map(|error| {
            let held = error.downcast_ref::<Error>()?.get_ref()?;
            held.downcast_ref::<AppError>()
        })
        .map(AppError::code)
}

pub fn explain(error: impl AsRef<dyn StdError> + Display) -> AppError {
    let code = code_of(error.as_ref()).unwrap_or(ErrorCode::QdlError);
    AppError::new(code, format!("{error:#}"))
}

fn disconnected(error: Error) -> AppError {
    AppError::new(ErrorCode::QdlDisconnected, error)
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

/// What the board said while it was loading: the crate drops the code of a refusal.
#[derive(Default)]
struct LoadingTalk {
    packet: Vec<u8>,
    last_request: Option<(u32, u32)>,
    refusal: Option<u32>,
}

impl LoadingTalk {
    fn hear(&mut self, bytes: &[u8]) {
        self.packet.extend_from_slice(bytes);
        let words: Vec<u32> = self
            .packet
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        match words[..] {
            [SAHARA_READ_DATA, 20, _, offset, len]
            | [SAHARA_READ_DATA_64, 32, _, _, offset, _, len, _] => {
                self.last_request = Some((offset, len));
            }
            [SAHARA_END_OF_IMAGE, 16, _, status] if status != 0 => self.refusal = Some(status),
            _ => {}
        }
        if words
            .get(1)
            .is_some_and(|len| self.packet.len() >= *len as usize)
        {
            self.packet.clear();
        }
    }
}

pub struct BoardLink {
    usb: Box<dyn QdlReadWrite>,
    state: Arc<FlashState>,
    pub stop: StopReason,
    pub phase: Phase,
    pub piece_bytes: usize,
    restart_sent: bool,
    talk: LoadingTalk,
}

impl BoardLink {
    pub fn new(usb: Box<dyn QdlReadWrite>, state: Arc<FlashState>) -> Self {
        Self {
            usb,
            state,
            stop: StopReason::default(),
            phase: Phase::Loading,
            piece_bytes: QDL_PIECE_BYTES,
            restart_sent: false,
            talk: LoadingTalk::default(),
        }
    }

    /// The code the board gave for refusing the loader, and the last part of it that it had asked for.
    pub fn loader_refusal(&self) -> Option<String> {
        let status = self.talk.refusal?;
        let last = match self.talk.last_request {
            Some((offset, len)) => format!("after asking for {len} bytes at {offset}"),
            None => "before asking for any of it".to_string(),
        };
        Some(format!("status {status:#x} {last}"))
    }

    pub fn forget_loading(&mut self) {
        self.talk = LoadingTalk::default();
    }

    fn lost(&self, error: Error) -> Error {
        if self.phase == Phase::Loading {
            return match error.kind() {
                // write_all and skip_until would retry it forever.
                ErrorKind::Interrupted => Error::other(error),
                _ => error,
            };
        }
        self.stop.set(disconnected(error))
    }
}

impl Write for BoardLink {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        self.talk.packet.clear();
        // A loader being sent may hold the same text.
        if self.phase != Phase::Loading && is_restart(buf) {
            self.phase = Phase::Listening;
            // The crate answers a refused restart with another one, without end.
            if std::mem::replace(&mut self.restart_sent, true) {
                self.stop.set(failed("The board refused to restart"));
            }
        }
        if self.stop.check().is_ok() {
            match self.usb.write(buf) {
                Ok(n) if n == buf.len() || self.phase == Phase::Loading => return Ok(n),
                Ok(n) => {
                    let part = format!("The board took {n} of {} bytes", buf.len());
                    self.stop.set(failed(part));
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
        let n = self.usb.read(buf).map_err(|e| self.lost(e))?;
        if self.phase == Phase::Loading {
            self.talk.hear(&buf[..n]);
        }
        Ok(n)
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
                    return Err(Error::new(ErrorKind::TimedOut, disconnected(e)));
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
