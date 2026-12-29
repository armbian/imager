// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

//! Opens a file compressed with xz, gzip, bzip2 or zstd, whole: also when it is made of several streams.

use std::io::{BufRead, ErrorKind, Read, Result};

use bzip2::bufread::BzDecoder;
use flate2::bufread::GzDecoder;
use liblzma::bufread::XzDecoder;
use zstd::stream::read::Decoder as ZstdDecoder;

/// A reader of the unpacked content; any other extension is read as it is.
pub fn unpacker(ext: &str, input: impl BufRead + 'static) -> Result<Box<dyn Read>> {
    Ok(match ext.to_lowercase().as_str() {
        "xz" => Box::new(XzDecoder::new_multi_decoder(input)),
        "gz" | "gzip" => Box::new(Streams::new(input, GzDecoder::new, GzDecoder::into_inner)),
        "bz2" => Box::new(Streams::new(input, BzDecoder::new, BzDecoder::into_inner)),
        "zst" | "zstd" => Box::new(ZstdDecoder::with_buffer(input)?),
        _ => Box::new(input),
    })
}

/// One stream after the other. The libraries' own multi decoders refuse the zeros some tools pad a file with.
struct Streams<D, R> {
    current: Option<D>,
    open: fn(R) -> D,
    close: fn(D) -> R,
}

impl<D, R> Streams<D, R> {
    fn new(input: R, open: fn(R) -> D, close: fn(D) -> R) -> Self {
        Self {
            current: Some(open(input)),
            open,
            close,
        }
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
                    self.current = Some((self.open)(rest));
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
