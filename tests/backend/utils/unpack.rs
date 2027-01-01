// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

use std::cell::Cell;
use std::io::Cursor;
use std::rc::Rc;

use crate::utils::test_archives::{
    compressed, in_two_parts, noise, xz_in_blocks, xz_in_blocks_without_sizes, xz_index_start,
};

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
    for ext in ["gz", "bz2", "xz"] {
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

const BLOCK: usize = 128 << 10;

fn four_blocks() -> Vec<u8> {
    noise(4 * BLOCK)
}

fn xz(image: &[u8]) -> Vec<u8> {
    xz_in_blocks(image, BLOCK as u64)
}

#[test]
fn every_way_of_dividing_an_xz_gives_the_whole_image() {
    let image = four_blocks();
    let (first, rest) = image.split_at(BLOCK);
    let (second, third) = rest.split_at(BLOCK);
    let padded = |zeros| [xz(first), vec![0; zeros], xz(rest), vec![0; zeros]].concat();
    for (name, archive) in [
        ("four blocks", xz(&image)),
        ("one block", xz_in_blocks(&image, image.len() as u64)),
        (
            "blocks without sizes",
            xz_in_blocks_without_sizes(&image, BLOCK),
        ),
        ("two streams", [xz(first), xz(rest)].concat()),
        ("three streams", [xz(first), xz(second), xz(third)].concat()),
        ("4 zeros after each stream", padded(4)),
        ("8 zeros after each stream", padded(8)),
        ("3 zeros after each stream", padded(3)),
    ] {
        assert!(unpack("xz", archive).unwrap() == image, "{name}");
    }
}

#[test]
fn an_xz_cut_anywhere_is_refused() {
    let image = four_blocks();
    let whole = xz(&image);
    let index = xz_index_start(&whole);
    let first_block = xz_index_start(&xz(&image[..BLOCK]));
    for (name, len) in [
        ("empty", 0),
        ("in the header", 6),
        ("in the middle of a block", first_block + BLOCK / 2),
        ("between two blocks", first_block),
        ("before the index", index),
        ("in the index", index + 4),
        ("before the footer", whole.len() - 12),
        ("by the last byte", whole.len() - 1),
    ] {
        let refused = unpack("xz", whole[..len].to_vec()).unwrap_err();

        assert_eq!(refused.kind(), ErrorKind::UnexpectedEof, "{name}");
    }
}

#[test]
fn one_changed_bit_in_an_xz_is_refused() {
    let image = four_blocks();
    let whole = xz(&image);
    let index = xz_index_start(&whole);
    let first_block = xz_index_start(&xz(&image[..BLOCK]));
    for (name, at) in [
        ("data of the first block", first_block / 2),
        ("checksum of the first block", first_block - 1),
        ("data of the last block", index - BLOCK / 2),
        ("index", index + 2),
        ("footer", whole.len() - 12),
    ] {
        let mut damaged = whole.clone();
        damaged[at] ^= 1;

        let refused = unpack("xz", damaged).unwrap_err();

        assert_eq!(refused.kind(), ErrorKind::InvalidData, "{name}");
    }
}

#[test]
fn threads_and_memory_do_not_change_what_an_xz_holds() {
    let image = four_blocks();
    for (name, threads, memory) in [
        ("one thread", 1, 1 << 30),
        ("many threads", 16, 1 << 30),
        ("less memory than a block", 16, BLOCK as u64 / 2),
        ("no memory for the threads", 16, 0),
    ] {
        let mut content = Vec::new();

        xz_stream(Cursor::new(xz(&image)), threads, memory)
            .and_then(|mut stream| stream.read_to_end(&mut content))
            .unwrap();

        assert!(content == image, "{name}");
    }
}

#[test]
fn the_threads_of_xz_take_half_of_the_memory_left() {
    const MB: u64 = 1024 * 1024;
    for (name, available, expected) in [
        ("unknown", None, 0),
        ("too little for two blocks", Some(700 * MB), 0),
        ("1 GB left", Some(1024 * MB), 512 * MB),
        ("32 GB left", Some(32_768 * MB), 16_384 * MB),
    ] {
        assert_eq!(xz_memory(available), expected, "{name}");
    }
}

struct Counted {
    input: Cursor<Vec<u8>>,
    taken: Rc<Cell<usize>>,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.input.read(buf)
    }
}

impl BufRead for Counted {
    fn fill_buf(&mut self) -> Result<&[u8]> {
        self.input.fill_buf()
    }
    fn consume(&mut self, amount: usize) {
        self.taken.set(self.taken.get() + amount);
        self.input.consume(amount);
    }
}

/// Bytes of `archive` that `open` reads before it gives the first one of the image.
fn read_for_the_first_byte(
    archive: Vec<u8>,
    open: fn(&str, Counted) -> Result<Box<dyn Read>>,
) -> usize {
    let taken = Rc::new(Cell::new(0));
    let input = Counted {
        input: Cursor::new(archive),
        taken: taken.clone(),
    };
    open("xz", input).unwrap().read_exact(&mut [0]).unwrap();
    taken.get()
}

#[test]
fn every_processor_gets_a_block_of_an_xz() {
    let image = four_blocks();
    let processors = match xz_memory(available_memory()) {
        0 => 1,
        _ => available_parallelism().unwrap().get().min(4),
    };
    let expected = match processors {
        1 => 1,
        many => xz_index_start(&xz(&image[..many * BLOCK])),
    };

    let taken = read_for_the_first_byte(xz(&image), unpacker);

    assert!(
        taken >= expected,
        "{taken} of {expected} bytes for {processors} processors"
    );
}

#[test]
fn the_start_of_an_xz_is_read_without_the_blocks_after_it() {
    let image = four_blocks();
    let first_block = xz_index_start(&xz(&image[..BLOCK]));

    let taken = read_for_the_first_byte(xz(&image), head_unpacker);

    assert!(taken <= first_block, "{taken} of {first_block} bytes");
}

#[test]
fn an_xz_says_how_long_it_is_before_it_is_unpacked() {
    let image = image();
    let len = image.len() as u64;
    for (what, archive, expected) in [
        ("one block", compressed(&image, "xz"), Some(len)),
        ("many blocks", xz_in_blocks(&image, 4096), Some(len)),
        (
            "two streams, the last",
            in_two_parts(&image, "xz"),
            Some(len - len / 3),
        ),
        (
            "zeros at the end",
            [compressed(&image, "xz"), vec![0; 512]].concat(),
            None,
        ),
        ("cut", compressed(&image, "xz")[..1000].to_vec(), None),
        ("shorter than a footer", b"YZ".to_vec(), None),
        (
            "a footer that points before the file",
            b"abcd\x10\0\0\0\0\x04YZ".to_vec(),
            None,
        ),
        (
            "a footer that asks for gigabytes",
            b"abcd\xff\xff\xff\xff\0\x04YZ".to_vec(),
            None,
        ),
        ("a gzip", compressed(&image, "gz"), None),
    ] {
        let mut file = Cursor::new(archive);
        assert_eq!(xz_unpacked_size(&mut file), expected, "{what}");
        assert_eq!(file.position(), 0, "{what}: the unpack starts here");
    }
}

#[test]
fn an_index_with_a_wrong_checksum_gives_no_size() {
    let mut archive = compressed(&[7; 4096], "xz");
    // Footer 12, checksum 4: the last byte before them is padding or a length.
    let changed = archive.len() - 17;
    archive[changed] ^= 1;
    assert_eq!(xz_unpacked_size(&mut Cursor::new(archive)), None);
}

#[test]
fn an_index_that_makes_no_sense_gives_no_size() {
    for index in [
        &b""[..],
        b"\x01\x01\x05\x05",
        b"\0\x02\x05\x05",
        b"\0\x01\x05\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01",
        b"\0\x03\x05\xff\xff\xff\xff\xff\xff\xff\xff\x7f\x05\xff\xff\xff\xff\xff\xff\xff\xff\x7f\x05\x7f",
    ] {
        assert_eq!(xz_index_total(index), None, "{index:?}");
    }
    assert_eq!(xz_index_total(b"\0\x02\x05\x80\x01\x05\x03\0"), Some(131));
}
