// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;

use std::io::Cursor;

use crate::utils::test_archives::{compressed, in_two_parts};

fn unpack(ext: &str, archive: Vec<u8>) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    unpacker(ext, Cursor::new(archive))?.read_to_end(&mut content)?;
    Ok(content)
}

fn image() -> Vec<u8> {
    (0..50_000u32).flat_map(u32::to_le_bytes).collect()
}

#[test]
fn zeros_after_the_last_stream_are_padding() {
    for ext in ["gz", "bz2", "xz"] {
        for zeros in [512, 300_000] {
            let mut archive = in_two_parts(&image(), ext);
            archive.resize(archive.len() + zeros, 0);

            assert!(
                unpack(ext, archive).unwrap() == image(),
                "{ext} and {zeros} zeros"
            );
        }
    }
}

#[test]
fn anything_else_after_the_last_stream_is_refused() {
    for tail in [&b"text"[..], b"\0\0\0\0text"] {
        for ext in ["gz", "bz2", "xz", "zst"] {
            let mut archive = compressed(&image(), ext);
            archive.extend_from_slice(tail);

            assert!(unpack(ext, archive).is_err(), "{ext} and {tail:?}");
        }
    }
}

#[test]
fn a_stream_of_only_zeros_is_not_an_empty_image() {
    for ext in ["gz", "bz2", "xz", "zst"] {
        assert!(unpack(ext, vec![0; 512]).is_err(), "{ext}");
    }
}

#[test]
fn an_interrupted_read_between_two_streams_loses_nothing() {
    struct Interrupted {
        input: Cursor<Vec<u8>>,
        calls: usize,
    }
    impl Read for Interrupted {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
            self.input.read(buf)
        }
    }
    impl BufRead for Interrupted {
        fn fill_buf(&mut self) -> Result<&[u8]> {
            self.calls += 1;
            if self.calls.is_multiple_of(2) {
                return Err(ErrorKind::Interrupted.into());
            }
            // One byte at a time, so that an interruption falls between the two streams too.
            let left = self.input.fill_buf()?;
            Ok(&left[..left.len().min(1)])
        }
        fn consume(&mut self, amount: usize) {
            self.input.consume(amount);
        }
    }
    let small: Vec<u8> = (0..600u32).flat_map(u32::to_le_bytes).collect();
    for ext in ["gz", "bz2"] {
        let input = Interrupted {
            input: Cursor::new(in_two_parts(&small, ext)),
            calls: 0,
        };
        let mut content = Vec::new();

        unpacker(ext, input)
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();

        assert!(content == small, "{ext}: {} bytes", content.len());
    }
}
