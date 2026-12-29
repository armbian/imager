// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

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
