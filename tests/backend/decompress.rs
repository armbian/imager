// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::needs_decompression;
use crate::utils::test_archives::{compressed, in_two_parts, noise};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

struct Fixture {
    root: tempfile::TempDir,
    state: FlashState,
}

fn fixture() -> Fixture {
    Fixture {
        root: tempfile::tempdir().unwrap(),
        state: FlashState::new(),
    }
}

impl Fixture {
    fn archive(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn copies(&self) -> PathBuf {
        self.root.path().join("copies")
    }

    fn unpack(&self, source: &Path, capacity: Option<u64>) -> Result<WorkingCopy, PrepError> {
        unpack(source, &self.copies(), capacity, &self.state)
    }

    fn unpacked(&self, source: &Path) -> Vec<u8> {
        std::fs::read(self.unpack(source, None).unwrap().path()).unwrap()
    }

    /// The message of a refusal, which leaves the archive, no copy and no stage behind.
    fn refusal(&self, source: &Path, capacity: Option<u64>) -> String {
        let error = self.unpack(source, capacity).unwrap_err();
        let left = std::fs::read_dir(self.copies()).map_or(0, |entries| entries.count());
        assert_eq!(left, 0, "a cut image was left: {error:?}");
        assert_eq!(self.state.prep_stage(), None);
        error.into_flash_error().to_string()
    }
}

#[test]
fn every_kind_of_compressed_image_is_unpacked() {
    for (name, ext) in [
        ("a.img.xz", "xz"),
        ("a.img.gz", "gz"),
        ("a.img.gzip", "gz"),
        ("a.img.bz2", "bz2"),
        ("a.img.zst", "zst"),
        ("a.img.zstd", "zst"),
        ("A.IMG.ZSTD", "zst"),
    ] {
        let f = fixture();
        let input = f.archive(name, &compressed(&[5u8; 4096], ext));

        assert!(needs_decompression(&input), "{name}");
        let copy = f.unpack(&input, Some(4096)).unwrap();

        assert_eq!(std::fs::read(copy.path()).unwrap(), [5u8; 4096], "{name}");
        assert!(!needs_decompression(copy.path()), "{name}");
    }
    assert!(!needs_decompression(Path::new("a.img")));
}

#[test]
fn an_archive_in_two_parts_is_read_to_its_end() {
    let image: Vec<u8> = (0..200_000u32).flat_map(u32::to_le_bytes).collect();
    for ext in ["gz", "bz2", "xz", "zst"] {
        let f = fixture();
        let input = f.archive(&format!("a.img.{ext}"), &in_two_parts(&image, ext));
        assert!(f.unpacked(&input) == image, "{ext}: image cut");
    }
}

#[test]
fn the_head_of_an_image_goes_on_into_the_second_part() {
    let image: Vec<u8> = (0..2_000u32).flat_map(u32::to_le_bytes).collect();
    for ext in ["gz", "bz2", "xz", "zst"] {
        let f = fixture();
        let input = f.archive(&format!("a.img.{ext}"), &in_two_parts(&image, ext));
        assert!(
            read_image_head(&input, image.len()).unwrap() == image,
            "{ext}"
        );
    }
}

#[test]
fn a_cut_or_changed_xz_is_damaged_and_nothing_else_is() {
    let image = noise(300_000);
    let whole = compressed(&image, "xz");
    let mut changed = whole.clone();
    changed[whole.len() / 2] ^= 1;
    let mut second_cut = in_two_parts(&image, "xz");
    second_cut.truncate(second_cut.len() - 6);
    for (what, content) in [
        ("cut", &whole[..whole.len() / 2]),
        ("cut in its second part", &second_cut[..]),
        ("one byte changed", &changed[..]),
        ("not an xz", b"<html>not found</html>"),
        ("an xz of nothing", &compressed(b"", "xz")[..]),
    ] {
        let f = fixture();
        let input = f.archive("a.img.xz", content);
        let error = f.refusal(&input, None);
        assert!(error.starts_with("[IMAGE_DAMAGED] "), "{what}: {error}");
        assert_eq!(std::fs::read(&input).unwrap(), content, "{what}");
    }
}

#[test]
fn the_other_kinds_cut_or_changed_are_refused_too() {
    let image = noise(300_000);
    for ext in ["gz", "bz2", "zst"] {
        let mut cut = in_two_parts(&image, ext);
        cut.truncate(cut.len() - 6);
        let mut changed = compressed(&image, ext);
        let middle = changed.len() / 2;
        changed[middle] ^= 1;
        // The test encoder writes no checksum in a zstd.
        let cases = if ext == "zst" {
            vec![cut]
        } else {
            vec![cut, changed]
        };
        for content in cases {
            let f = fixture();
            let error = f.refusal(&f.archive(&format!("a.img.{ext}"), &content), None);
            assert!(
                error.starts_with("[IMAGE_DAMAGED] ") || error.starts_with("[DECOMPRESS_FAILED] "),
                "{ext}: {error}"
            );
        }
    }
}

#[test]
fn an_image_of_nothing_is_refused_and_removed() {
    let f = fixture();
    let error = f.refusal(&f.archive("a.img.gz", &compressed(b"", "gz")), None);
    assert!(error.starts_with("[IMAGE_INVALID] "), "{error}");
}

#[test]
fn only_what_the_file_holds_can_call_it_damaged() {
    use std::io::Error;
    for (error, tag) in [
        (Error::from(ErrorKind::InvalidData), "[IMAGE_DAMAGED] "),
        (Error::from(ErrorKind::UnexpectedEof), "[IMAGE_DAMAGED] "),
        // As liblzma tells a refused allocation.
        (
            Error::other(liblzma::stream::Error::Mem),
            "[DECOMPRESS_FAILED] ",
        ),
        (
            Error::from(liblzma::stream::Error::Mem),
            "[DECOMPRESS_FAILED] ",
        ),
        // EIO, and a volume that was unplugged on Windows.
        (Error::from_raw_os_error(5), "[DECOMPRESS_FAILED] "),
        (Error::from_raw_os_error(1006), "[DECOMPRESS_FAILED] "),
        (Error::from(ErrorKind::NotFound), "[DECOMPRESS_FAILED] "),
    ] {
        let told = read_failed(&error).into_flash_error().to_string();
        assert!(told.starts_with(tag), "{error:?}: {told}");
    }
    let full = write_failed(&Error::from(ErrorKind::StorageFull))
        .into_flash_error()
        .to_string();
    assert!(full.starts_with("[NO_SPACE] "), "{full}");
}

#[test]
fn a_folder_that_cannot_hold_the_copy_does_not_blame_the_archive() {
    let f = fixture();
    let input = f.archive("a.img.xz", &compressed(&[5; 4096], "xz"));
    std::fs::write(f.copies(), b"a file, not a folder").unwrap();

    let error = f.refusal(&input, None);

    assert!(error.starts_with("[IMAGE_NOT_SAVED] "), "{error}");
}

#[test]
fn a_cancel_before_or_during_the_unpack_leaves_no_copy() {
    let f = fixture();
    let input = f.archive("a.img.xz", &compressed(&noise(100_000), "xz"));
    f.state.is_cancelled.store(true, Ordering::SeqCst);
    assert_eq!(f.unpack(&input, None).unwrap_err(), PrepError::Cancelled);
    assert!(!f.copies().exists());

    let f = fixture();
    // 2 GB of zeros: long enough to be cancelled half way, and sparse nowhere.
    let input = f.archive("big.img.zst", &{
        let mut encoder = zstd::Encoder::new(Vec::new(), 1).unwrap();
        for _ in 0..500 {
            encoder.write_all(&vec![0u8; 4 << 20]).unwrap();
        }
        encoder.finish().unwrap()
    });
    std::thread::scope(|scope| {
        let run = scope.spawn(|| f.unpack(&input, None).err());
        while f.state.prep_stage() != Some("decompressing")
            || std::fs::read_dir(f.copies()).map_or(0, |entries| entries.count()) == 0
        {
            assert!(!run.is_finished(), "it ended before the cancel");
            std::thread::yield_now();
        }
        f.state.is_cancelled.store(true, Ordering::SeqCst);
        assert_eq!(run.join().unwrap(), Some(PrepError::Cancelled));
    });
    assert_eq!(std::fs::read_dir(f.copies()).unwrap().count(), 0);
    assert!(input.exists());
}

#[test]
fn an_xz_larger_than_the_disk_is_refused_with_its_real_size_before_any_copy() {
    let f = fixture();
    let input = f.archive("a.img.xz", &compressed(&vec![0u8; 3 << 20], "xz"));

    let error = f.refusal(&input, Some((3 << 20) - 1));

    assert!(
        error.starts_with("[DEVICE_TOO_SMALL:3145728:3145727]"),
        "{error}"
    );
    assert!(!f.copies().exists(), "nothing was unpacked");
    assert!(f.unpack(&input, Some(3 << 20)).is_ok(), "it fits exactly");
}

#[test]
fn an_unpack_that_passes_the_disk_stops_there() {
    let room = 5 << 20;
    // No size to read in advance: the second part of an xz, and a gzip.
    for ext in ["xz", "gz"] {
        let f = fixture();
        let image = vec![0u8; 200 << 20];
        let (large, last) = image.split_at((200 << 20) - 4096);
        let content = [compressed(large, ext), compressed(last, ext)].concat();
        let error = f.refusal(&f.archive(&format!("a.img.{ext}"), &content), Some(room));

        let reached = error
            .strip_prefix("[DEVICE_TOO_SMALL:")
            .and_then(|rest| rest.split(':').next()?.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("{ext}: {error}"));
        assert!(
            reached > room && reached <= room + config::download::CHUNK_SIZE as u64,
            "{ext}: went on to {reached}"
        );
    }
}
