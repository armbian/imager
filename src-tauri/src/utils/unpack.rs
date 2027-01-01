// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Opens a file compressed with xz, gzip, bzip2 or zstd, whole: also when it is made of several streams.

use std::io::{BufRead, Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::thread::available_parallelism;

use bzip2::bufread::BzDecoder;
use flate2::{bufread::GzDecoder, Crc};
use liblzma::{bufread::XzDecoder, stream::MtStreamBuilder};
use zstd::stream::read::Decoder as ZstdDecoder;

use super::available_memory;
use crate::config::download::{XZ_INDEX_MAX_BYTES, XZ_MEMORY_SHARE, XZ_MEMORY_WORTH_IT};

/// A reader of the unpacked content; any other extension is read as it is.
pub fn unpacker(ext: &str, input: impl BufRead + 'static) -> Result<Box<dyn Read>> {
    unpacker_with(ext, input, open_xz)
}

/// The same content for who reads only its start: on many threads xz would unpack a block on each.
pub fn head_unpacker(ext: &str, input: impl BufRead + 'static) -> Result<Box<dyn Read>> {
    unpacker_with(ext, input, |input| xz_stream(input, 1, 0))
}

fn unpacker_with<R: BufRead + 'static>(
    ext: &str,
    input: R,
    open_xz: fn(R) -> Result<XzDecoder<R>>,
) -> Result<Box<dyn Read>> {
    Ok(match ext.to_lowercase().as_str() {
        "xz" => Box::new(Streams::new(input, open_xz, XzDecoder::into_inner)?),
        "gz" | "gzip" => Box::new(Streams::new(
            input,
            |input| Ok(GzDecoder::new(input)),
            GzDecoder::into_inner,
        )?),
        "bz2" => Box::new(Streams::new(
            input,
            |input| Ok(BzDecoder::new(input)),
            BzDecoder::into_inner,
        )?),
        "zst" | "zstd" => Box::new(ZstdDecoder::with_buffer(input)?),
        _ => Box::new(input),
    })
}

fn open_xz<R: BufRead>(input: R) -> Result<XzDecoder<R>> {
    let threads = available_parallelism().map_or(1, |n| n.get() as u32);
    xz_stream(input, threads, xz_memory(available_memory()))
}

/// Memory for the threads of xz, fixed when a file is opened; 0 unpacks on one, in a few megabytes.
fn xz_memory(available: Option<u64>) -> u64 {
    match available.unwrap_or(0) / XZ_MEMORY_SHARE {
        share if share < XZ_MEMORY_WORTH_IT => 0,
        share => share,
    }
}

// Not XzDecoder::new_parallel: it gives the threads no memory, so it unpacks on one.
fn xz_stream<R: BufRead>(input: R, threads: u32, memory: u64) -> Result<XzDecoder<R>> {
    let decoder = MtStreamBuilder::new()
        .threads(threads)
        // XzDecoder takes a call that timed out for a damaged file.
        .timeout_ms(0)
        .memlimit_threading(memory)
        // No limit: a good file that needs more would be refused.
        .memlimit_stop(u64::MAX)
        .decoder()?;
    Ok(XzDecoder::new_stream(input, decoder))
}

/// Whether a reader above failed because of what the file holds, not of the computer that reads it.
pub fn says_damaged(e: &Error) -> bool {
    e.raw_os_error().is_none()
        && matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::UnexpectedEof)
}

/// How long the last stream of an xz file says it is once unpacked, from its index; `None` when it cannot be read.
pub fn xz_unpacked_size(file: &mut (impl Read + Seek)) -> Option<u64> {
    let size = xz_index(file).and_then(|index| xz_index_total(&index));
    file.seek(SeekFrom::Start(0)).ok()?;
    size
}

/// The index ends with its own checksum and sits before a footer of 12 bytes: checksum, length of the index, flags, "YZ".
fn xz_index(file: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let mut footer = [0u8; 12];
    file.seek(SeekFrom::End(-12)).ok()?;
    file.read_exact(&mut footer).ok()?;
    if !footer.ends_with(b"YZ") {
        return None;
    }
    let words = u32::from_le_bytes(footer[4..8].try_into().ok()?);
    let len = (u64::from(words) + 1) * 4;
    if len > XZ_INDEX_MAX_BYTES {
        return None;
    }
    file.seek(SeekFrom::End(-12 - i64::try_from(len).ok()?))
        .ok()?;
    let mut index = vec![0u8; usize::try_from(len).ok()?];
    file.read_exact(&mut index).ok()?;
    let checksum = index.split_off(index.len() - 4);
    let mut crc = Crc::new();
    crc.update(&index);
    (crc.sum().to_le_bytes() == checksum[..]).then_some(index)
}

/// A zero, the number of blocks, then for each block its length in the file and its length unpacked.
fn xz_index_total(index: &[u8]) -> Option<u64> {
    let (0, mut rest) = index.split_first().map(|(first, rest)| (*first, rest))? else {
        return None;
    };
    let blocks = xz_number(&mut rest)?;
    let mut total = 0u64;
    for _ in 0..blocks {
        xz_number(&mut rest)?;
        total = total.checked_add(xz_number(&mut rest)?)?;
    }
    Some(total)
}

/// Seven bits for each byte, the lowest first; the high bit says that another byte follows.
fn xz_number(bytes: &mut &[u8]) -> Option<u64> {
    let mut number = 0u64;
    for shift in (0..63).step_by(7) {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        number |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(number);
        }
    }
    None
}

/// One stream after the other. The libraries' own multi decoders refuse the zeros some tools pad a file with.
struct Streams<D, R> {
    current: Option<D>,
    open: fn(R) -> Result<D>,
    close: fn(D) -> R,
}

impl<D, R> Streams<D, R> {
    fn new(input: R, open: fn(R) -> Result<D>, close: fn(D) -> R) -> Result<Self> {
        Ok(Self {
            current: Some(open(input)?),
            open,
            close,
        })
    }
}

impl<D: Read, R: BufRead> Read for Streams<D, R> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        while let Some(stream) = &mut self.current {
            let read = stream.read(buf)?;
            if read > 0 || buf.is_empty() {
                return Ok(read);
            }
            if let Some(mut rest) = self.current.take().map(self.close) {
                if !only_zeros_left(&mut rest)? {
                    self.current = Some((self.open)(rest)?);
                }
            }
        }
        Ok(0)
    }
}

/// Stops at the first other byte. An interruption must stay here: outside, the next read would find the end.
fn only_zeros_left(input: &mut impl BufRead) -> Result<bool> {
    loop {
        let chunk = match input.fill_buf() {
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            chunk => chunk?,
        };
        if chunk.is_empty() {
            return Ok(true);
        }
        let zeros = chunk.iter().take_while(|byte| **byte == 0).count();
        let found_data = zeros < chunk.len();
        input.consume(zeros);
        if found_data {
            return Ok(false);
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/utils/unpack.rs"]
mod tests;
