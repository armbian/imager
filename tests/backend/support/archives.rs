// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

/// `image` compressed in two parts, one after the other, as pbzip2, bgzip and `cat a.gz b.gz` write it.
pub fn in_two_parts(image: &[u8], ext: &str) -> Vec<u8> {
    let (first, second) = image.split_at(image.len() / 3);
    [first, second].map(|part| compressed(part, ext)).concat()
}

pub fn compressed(part: &[u8], ext: &str) -> Vec<u8> {
    use std::io::Write as _;
    match ext {
        "gz" => {
            let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            enc.write_all(part).unwrap();
            enc.finish().unwrap()
        }
        "bz2" => {
            let mut enc = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
            enc.write_all(part).unwrap();
            enc.finish().unwrap()
        }
        "xz" => {
            let mut enc = liblzma::write::XzEncoder::new(Vec::new(), 1);
            enc.write_all(part).unwrap();
            enc.finish().unwrap()
        }
        "zst" => zstd::encode_all(part, 1).unwrap(),
        other => panic!("no encoder for {other}"),
    }
}

/// Bytes that do not compress: a changed one still unpacks, only the checksum knows.
pub fn noise(len: usize) -> Vec<u8> {
    let mut seed = 1u32;
    std::iter::repeat_with(|| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    })
    .take(len)
    .collect()
}

/// Divided as `xz -T` writes it, the images of the catalog too: every block says how long it is.
pub fn xz_in_blocks(image: &[u8], block: u64) -> Vec<u8> {
    use std::io::Write as _;
    let encoder = liblzma::stream::MtStreamBuilder::new()
        .preset(1)
        .check(liblzma::stream::Check::Crc64)
        .threads(2)
        .block_size(block)
        .encoder()
        .unwrap();
    let mut enc = liblzma::write::XzEncoder::new_stream(Vec::new(), encoder);
    enc.write_all(image).unwrap();
    enc.finish().unwrap()
}

/// Divided by a program that writes one block at a time: none says how long it is.
pub fn xz_in_blocks_without_sizes(image: &[u8], block: usize) -> Vec<u8> {
    use std::io::Write as _;
    let mut enc = liblzma::write::XzEncoder::new(Vec::new(), 1);
    for part in image.chunks(block) {
        enc.write_all(part).unwrap();
        enc.flush().unwrap();
    }
    enc.finish().unwrap()
}

/// Where the blocks of the only stream of `archive` end and its index begins, read from the footer.
pub fn xz_index_start(archive: &[u8]) -> usize {
    let footer = archive.len() - 12;
    let index_len = u32::from_le_bytes(archive[footer + 4..footer + 8].try_into().unwrap());
    footer - (index_len as usize + 1) * 4
}
