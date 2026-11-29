// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::test_support::*;
use super::*;
use crate::config::flash::{
    GPT_TEST_EXTRA_BYTES, GPT_TEST_IMAGE_ENV, GPT_TEST_OUTPUT_ENV, GPT_TEST_OUTPUT_NAME,
};
use crate::flash::verify::{ImageStream, TAG_VERIFY_READ_FAILED};
use crate::flash::FlashWarning;
use std::fs::{File, OpenOptions};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const M: u64 = 20_000;
const N: u64 = 35_001;
const TAIL: u64 = N - 33;

fn written(image: &[u8], geometry: DeviceGeometry) -> WrittenImage {
    let mut stream = ImageStream::new(image.len() as u64, geometry);
    for chunk in image.chunks(19_937) {
        stream.update(chunk);
    }
    stream.finish().unwrap()
}

fn run(image: &[u8], dev: &mut MemDisk, state: &FlashState) -> Result<Outcome, String> {
    let stamp = dev.stamp;
    verify_and_relocate(dev, Some(written(image, stamp.geometry)), stamp, state)
}

fn flashed(layout: &Layout, sectors: u64) -> (Vec<u8>, MemDisk) {
    let image = build_image(layout);
    let disk = MemDisk::with_image(&image, sectors);
    (image, disk)
}

fn sector_mut(image: &mut [u8], lba: u64) -> &mut [u8] {
    &mut image[(lba * SECTOR) as usize..][..SECTOR_LEN]
}

fn edit_first_partition_array_entry(
    image: &mut [u8],
    layout: &Layout,
    mut edit: impl FnMut(&mut [u8]),
) {
    let primary = (layout.entry_lba * SECTOR) as usize;
    let backup = ((layout.sectors - 1 - layout.entry_sectors()) * SECTOR) as usize;
    for start in [primary, backup] {
        edit(&mut image[start..][..layout.entry_size as usize]);
    }
    reseal_partition_arrays(image, layout);
}

fn reseal_partition_arrays(image: &mut [u8], layout: &Layout) {
    let primary = (layout.entry_lba * SECTOR) as usize;
    let array_len = layout.entry_count as usize * layout.entry_size as usize;
    let crc = crc32fast::hash(&image[primary..][..array_len]);
    for lba in [1, layout.sectors - 1] {
        let header = sector_mut(image, lba);
        put_u32(header, HDR_ENTRIES_CRC, crc);
        reseal(header);
    }
}

fn assert_failed(result: Result<Outcome, String>, detail: &str) {
    let error = result.unwrap_err();
    assert!(
        error.starts_with(TAG_GPT_RELOCATE_FAILED) && error.contains(detail),
        "{error}"
    );
}

#[test]
fn healthy_relocation_proves_full_image_and_both_gpts_in_backup_first_order() {
    let (image, mut disk) = flashed(&Layout::uefi(M), N);
    let state = FlashState::new();
    assert_eq!(run(&image, &mut disk, &state), Ok(Outcome::Relocated));
    assert_eq!(
        state.verified_bytes.load(Ordering::SeqCst),
        image.len() as u64
    );
    assert_eq!(
        state.finalizing_bytes.load(Ordering::SeqCst),
        2 * image.len() as u64
    );
    assert_eq!(
        state.finalizing_total_bytes.load(Ordering::SeqCst),
        2 * image.len() as u64
    );
    use Event::*;
    assert_eq!(
        disk.events,
        [
            Write(TAIL, 33),
            Flush,
            Write(1, 1),
            Write(0, 1),
            Flush,
            Write(M - 1, 1),
            Flush
        ]
    );

    let out = disk.to_vec();
    let mut dev = Cursor::new(&out);
    let primary = gptman::GPT::read_from(&mut dev, SECTOR).unwrap();
    dev.seek(SeekFrom::Start((N - 1) * SECTOR)).unwrap();
    let backup = gptman::GPTHeader::read_from(&mut dev).unwrap();
    let mut src = Cursor::new(&image);
    let original = gptman::GPT::read_from(&mut src, SECTOR).unwrap();
    assert_eq!(primary.header.backup_lba, N - 1);
    assert_eq!(primary.header.last_usable_lba, TAIL - 1);
    assert_eq!(backup.partition_entry_lba, TAIL);
    assert_eq!(primary[1], original[1]);
    assert_eq!(primary[2], original[2]);
    assert_eq!(
        backup.read_partitions(&mut dev, SECTOR).unwrap(),
        primary.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>()
    );
    let mut expected_pmbr = image[..SECTOR_LEN].to_vec();
    put_u32(&mut expected_pmbr, MBR_RECORD_SIZE, (N - 1) as u32);
    assert_eq!(disk.sector(0), expected_pmbr.as_slice());
    let mut retired_header = image[image.len() - SECTOR_LEN..].to_vec();
    retired_header[..GPT_SIGNATURE.len()].fill(0);
    assert_eq!(disk.sector(M - 1), retired_header.as_slice());
    assert_eq!(
        &out[2 * SECTOR_LEN..image.len() - SECTOR_LEN],
        &image[2 * SECTOR_LEN..image.len() - SECTOR_LEN]
    );
}

#[test]
fn repeat_flash_on_healthy_media_produces_identical_bytes_and_does_not_trust_old_baseline() {
    let (image, mut disk) = flashed(&Layout::uefi(M), N);
    assert_eq!(
        run(&image, &mut disk, &FlashState::new()),
        Ok(Outcome::Relocated)
    );
    let final_disk = disk.sectors.clone();
    disk.events.clear();
    assert!(
        matches!(run(&image, &mut disk, &FlashState::new()), Err(e) if e.starts_with(TAG_VERIFY_MISMATCH))
    );
    assert!(disk.events.is_empty());
    assert_eq!(disk.sectors, final_disk);

    let final_image = disk.to_vec();
    assert_eq!(
        run(&final_image, &mut disk, &FlashState::new()),
        Ok(Outcome::NotNeeded)
    );
    assert!(disk.events.is_empty());
    disk.load_image(&image);
    assert_eq!(
        run(&image, &mut disk, &FlashState::new()),
        Ok(Outcome::Relocated)
    );
    assert_eq!(disk.sectors, final_disk);
}

#[test]
fn a_nondefault_primary_array_location_is_preserved() {
    let mut layout = Layout::uefi(M);
    layout.entry_lba = 8160;
    layout.first_usable = 8192;
    layout.partitions = vec![
        (ESP_GUID, 8192, 10239),
        (LINUX_FS_GUID, 10240, layout.last_usable()),
    ];
    let (image, mut disk) = flashed(&layout, N);
    assert_eq!(
        run(&image, &mut disk, &FlashState::new()),
        Ok(Outcome::Relocated)
    );
    assert_eq!(parse_header(&disk.sector(1)).unwrap().entry_lba, 8160);
    assert!(disk
        .events
        .iter()
        .all(|e| !matches!(e, Event::Write(8160, _))));
}

#[test]
fn rejects_invalid_or_short_original_gpt_without_writing() {
    type Change = fn(&mut Vec<u8>);
    let invalid: &[Change] = &[
        |image| sector_mut(image, 0)[MBR_RECORDS + MBR_RECORD_LEN + 4] = 0x0C,
        |image| sector_mut(image, 0)[MBR_RECORD_SIZE] ^= 1,
        |image| image[ISO9660_ID_OFFSET as usize..][..ISO9660_ID.len()].copy_from_slice(ISO9660_ID),
        |image| {
            let h = sector_mut(image, 1);
            put_u32(h, HDR_REVISION, 0x0001_0001);
            reseal(h);
        },
        |image| {
            let h = sector_mut(image, 1);
            put_u32(h, HDR_SIZE, 91);
            reseal(h);
        },
        |image| {
            let h = sector_mut(image, 1);
            h[HDR_RESERVED] = 1;
            reseal(h);
        },
        |image| sector_mut(image, M - 1)[HDR_V1_SIZE] = 1,
        |image| sector_mut(image, 1)[HDR_DISK_GUID] ^= 1,
        |image| sector_mut(image, M - 1)[0] = 0,
        |image| {
            let h = sector_mut(image, M - 1);
            put_u64(h, HDR_ALT_LBA, 2);
            reseal(h);
        },
        |image| {
            let h = sector_mut(image, M - 1);
            put_u64(h, HDR_ENTRY_LBA, u64::MAX);
            reseal(h);
        },
        |image| sector_mut(image, 2)[0] ^= 1,
        |image| sector_mut(image, M - 33)[0] ^= 1,
        |image| {
            let h = sector_mut(image, 1);
            put_u64(h, HDR_FIRST_USABLE, 33);
            reseal(h);
        },
        |image| image.truncate(image.len() - 10),
    ];
    for (i, change) in invalid.iter().enumerate() {
        let mut image = build_image(&Layout::uefi(M));
        change(&mut image);
        let mut disk = MemDisk::with_image(&image, N);
        assert_eq!(
            run(&image, &mut disk, &FlashState::new()),
            Ok(Outcome::NotNeeded),
            "case {i}"
        );
        assert!(disk.events.is_empty(), "case {i}");
    }
    let mut short = Layout::uefi(M);
    short.entry_count = 32;
    let (image, mut disk) = flashed(&short, N);
    assert_eq!(
        run(&image, &mut disk, &FlashState::new()),
        Ok(Outcome::NotNeeded)
    );
    assert!(disk.events.is_empty());

    let mut layout = Layout::uefi(M);
    layout.partitions[0].0 = LINUX_FS_GUID;
    let (image, mut disk) = flashed(&layout, N);
    assert_eq!(
        run(&image, &mut disk, &FlashState::new()),
        Ok(Outcome::NotNeeded)
    );
    assert!(disk.events.is_empty());
}

#[test]
fn extended_gpt_entries_require_zero_reserved_bytes_even_when_unused() {
    let mut layout = Layout::uefi(M);
    layout.entry_size = 2 * ENTRY_MIN_SIZE;
    layout.entry_count /= 2;
    let (image, mut disk) = flashed(&layout, N);
    assert_eq!(
        run(&image, &mut disk, &FlashState::new()),
        Ok(Outcome::Relocated)
    );

    let primary = (layout.entry_lba * SECTOR) as usize;
    let backup = ((M - 1 - layout.entry_sectors()) * SECTOR) as usize;
    for index in [0, layout.partitions.len()] {
        let mut image = image.clone();
        let offset = index * layout.entry_size as usize + ENTRY_MIN_SIZE as usize;
        image[primary + offset] = 1;
        image[backup + offset] = 1;
        reseal_partition_arrays(&mut image, &layout);

        let mut disk = MemDisk::with_image(&image, N);
        let state = FlashState::new();
        assert_eq!(run(&image, &mut disk, &state), Ok(Outcome::NotNeeded));
        assert!(disk.events.is_empty());
        assert!(!state.is_finalizing.load(Ordering::SeqCst));
    }
}

#[test]
fn standard_gpt_entries_preserve_allowed_attributes_and_reject_reserved_bits() {
    let layout = Layout::uefi(M);
    let mut image = build_image(&layout);
    let allowed = 0xFFFF_0000_0000_0007;
    edit_first_partition_array_entry(&mut image, &layout, |entry| {
        put_u64(entry, ENTRY_ATTRIBUTES, allowed);
    });
    let mut disk = MemDisk::with_image(&image, N);
    assert_eq!(
        run(&image, &mut disk, &FlashState::new()),
        Ok(Outcome::Relocated)
    );
    for lba in [layout.entry_lba, TAIL] {
        assert_eq!(le_u64(&disk.sector(lba), ENTRY_ATTRIBUTES), allowed);
    }

    for bit in [3, 47] {
        edit_first_partition_array_entry(&mut image, &layout, |entry| {
            put_u64(entry, ENTRY_ATTRIBUTES, allowed | (1 << bit));
        });
        let mut disk = MemDisk::with_image(&image, N);
        let state = FlashState::new();
        assert_eq!(run(&image, &mut disk, &state), Ok(Outcome::NotNeeded));
        assert!(disk.events.is_empty());
        assert!(!state.is_finalizing.load(Ordering::SeqCst));
    }
}

#[test]
fn tail_geometry_requires_complete_reservation_and_clamps_protective_mbr() {
    let layout = Layout::uefi(M);
    for size in [M, M + 32] {
        let (image, mut disk) = flashed(&layout, size);
        assert_eq!(
            run(&image, &mut disk, &FlashState::new()),
            Ok(Outcome::NotNeeded)
        );
        assert!(disk.events.is_empty());
    }
    for size in [M + 33, 1u64 << 32, (1u64 << 32) + 5] {
        let (image, mut disk) = flashed(&layout, size);
        assert_eq!(
            run(&image, &mut disk, &FlashState::new()),
            Ok(Outcome::Relocated)
        );
        assert_eq!(le_u32(&disk.sector(0), MBR_RECORD_SIZE), pmbr_span(size));
        assert_eq!(
            parse_header(&disk.sector(size - 1)).unwrap().entry_lba,
            size - 33
        );
    }
}

#[test]
fn same_size_reattach_with_original_lba1_is_a_prewrite_read_error() {
    let (image, mut disk) = flashed(&Layout::uefi(M), N);
    let lba1 = disk.sector(1);
    disk.change_media_at = Some(1);
    disk.modify_at = Some((1, M - 1));
    let error = run(&image, &mut disk, &FlashState::new()).unwrap_err();
    assert!(
        error.starts_with(TAG_VERIFY_READ_FAILED) && error.contains("media changed"),
        "{error}"
    );
    assert_eq!(disk.sector(1), lba1);
    assert!(disk.events.is_empty());
}

#[test]
fn observed_original_metadata_mismatch_and_device_loss_are_errors() {
    for lba in [0, 1, 2, M - 33, M - 1] {
        let (image, mut disk) = flashed(&Layout::uefi(M), N);
        disk.modify_at = Some((1, lba));
        let error = run(&image, &mut disk, &FlashState::new()).unwrap_err();
        assert!(
            error.starts_with(TAG_VERIFY_MISMATCH)
                && error.contains("original GPT metadata changed"),
            "{error}"
        );
        assert!(disk.events.is_empty());
    }
    let (image, mut disk) = flashed(&Layout::uefi(M), N);
    disk.fail_read = Some((1, 0));
    let error = run(&image, &mut disk, &FlashState::new()).unwrap_err();
    assert!(error.starts_with(TAG_VERIFY_READ_FAILED), "{error}");
    assert!(disk.events.is_empty());
}

#[test]
fn partial_mutation_and_every_flush_failure_are_relocation_errors() {
    for write in 0..4 {
        let (image, mut disk) = flashed(&Layout::uefi(M), N);
        let previous = disk.sectors.clone();
        disk.partial_write = Some(write);
        assert_failed(run(&image, &mut disk, &FlashState::new()), "partial write");
        assert_ne!(disk.sectors, previous);
    }
    for flush in 0..3 {
        let (image, mut disk) = flashed(&Layout::uefi(M), N);
        disk.fail_flush = Some(flush);
        assert_failed(run(&image, &mut disk, &FlashState::new()), "flush failure");
    }
}

#[test]
fn backup_read_failures_and_after_mutation_media_loss_are_relocation_errors() {
    for (lba, starts_after) in [(TAIL, 1), (M / 2, 1), (1, 2), (M / 2, 4), (TAIL, 4)] {
        let (image, mut disk) = flashed(&Layout::uefi(M), N);
        disk.fail_read = Some((lba, starts_after));
        assert_failed(run(&image, &mut disk, &FlashState::new()), "read failure");
    }
    for call in [3, 4, 5, 6, 7] {
        let (image, mut disk) = flashed(&Layout::uefi(M), N);
        disk.change_media_at = Some(call);
        assert_failed(run(&image, &mut disk, &FlashState::new()), "lost media");
    }
}

#[test]
fn final_digest_tail_and_retired_signature_mismatches_are_errors() {
    for (lba, detail) in [
        (M / 2, "final written image"),
        (N - 1, "backup GPT tail"),
        (M - 1, "read-back differs"),
    ] {
        let (image, mut disk) = flashed(&Layout::uefi(M), N);
        disk.corrupt_read = Some((lba, 4));
        assert_failed(run(&image, &mut disk, &FlashState::new()), detail);
    }
}

#[test]
fn off_sample_alias_and_last_lba_alias_of_lba1_stop_before_primary_write() {
    for (reported, real, alias) in [(35_001, 25_001, 9_999), (25_003, 25_001, 1)] {
        let (image, mut disk) = flashed(&Layout::uefi(M), reported);
        disk.wrap = Some(real);
        let before = disk.sector(alias);
        assert_failed(
            run(&image, &mut disk, &FlashState::new()),
            "original written image changed",
        );
        assert_ne!(disk.sector(alias), before);
        assert_eq!(disk.events, [Event::Write(reported - 33, 33), Event::Flush]);
    }
}

#[test]
fn skip_and_cancel_before_cutoff_write_nothing_and_cancel_after_cutoff_cannot_interrupt() {
    let (image, mut disk) = flashed(&Layout::uefi(M), N);
    let stamp = disk.stamp;
    assert_eq!(
        verify_and_relocate(&mut disk, None, stamp, &FlashState::new()),
        Ok(Outcome::NotNeeded)
    );
    assert!(disk.events.is_empty());

    for check in [0, 2] {
        let mut disk = MemDisk::with_image(&image, N);
        let state = Arc::new(FlashState::new());
        disk.cancel_at = Some((check, state.clone()));
        assert_eq!(run(&image, &mut disk, &state), Err(verify_cancelled_err()));
        assert!(disk.events.is_empty());
    }
    let state = Arc::new(FlashState::new());
    disk.cancel_at = Some((3, state.clone()));
    assert_eq!(run(&image, &mut disk, &state), Ok(Outcome::Relocated));
    assert!(state.ensure_not_cancelled().is_ok());
}

#[test]
fn proof_and_plan_use_streamed_metadata_even_if_the_source_changes() {
    let (mut image, mut disk) = flashed(&Layout::uefi(M), N);
    let stamp = disk.stamp;
    let expected = written(&image, stamp.geometry);
    sector_mut(&mut image, 0)[MBR_RECORD_TYPE] = 0;
    sector_mut(&mut image, 1).fill(0);
    sector_mut(&mut image, M - 1).fill(0);
    assert_eq!(
        verify_and_relocate(&mut disk, Some(expected), stamp, &FlashState::new()),
        Ok(Outcome::Relocated)
    );
}

#[test]
fn native_fallback_returns_only_a_typed_warning_after_verified_eligibility() {
    let (image, mut disk) = flashed(&Layout::uefi(M), N);
    let geometry = disk.stamp.geometry;
    let state = FlashState::new();
    let mut buffer = vec![0; config::flash::CHUNK_SIZE];
    let result = verify_with(
        written(&image, geometry),
        &state,
        &mut buffer,
        SECTOR_LEN,
        |offset, buf| disk.read_exact_at(offset, buf),
    )
    .unwrap()
    .native_result();
    assert_eq!(result.warning, Some(FlashWarning::GptRelocateSkipped));
    assert_eq!(
        serde_json::to_value(result).unwrap(),
        serde_json::json!({ "warning": "GPT_RELOCATE_SKIPPED" })
    );
    assert!(disk.events.is_empty());
    assert!(!state.is_finalizing.load(Ordering::SeqCst));
}

struct FileDevice(File);

impl SectorDevice for FileDevice {
    fn confirm_media(&mut self, stamp: MediaStamp) -> io::Result<()> {
        let meta = self.0.metadata()?;
        if !meta.is_file() || meta.len() != stamp.geometry.size {
            return Err(io::Error::other("not the intended regular fixture file"));
        }
        Ok(())
    }

    fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(offset))?;
        self.0.read_exact(buf)
    }

    fn write_all_at(&mut self, offset: u64, buf: &[u8]) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(offset))?;
        self.0.write_all(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.sync_all()
    }
}

fn regular_input(path: &Path) -> io::Result<File> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("fixture input must be a regular file"));
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("fixture opened as a non-regular input"));
    }
    Ok(file)
}

fn fresh_output(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("fixture opened as a non-regular output"));
    }
    Ok(file)
}

#[test]
fn fixture_rejects_nonregular_input_and_never_replaces_existing_output() {
    let dir = tempfile::tempdir().unwrap();
    assert!(regular_input(dir.path()).is_err());
    let path = dir.path().join(GPT_TEST_OUTPUT_NAME);
    std::fs::write(&path, b"unchanged").unwrap();
    assert_eq!(
        fresh_output(&path).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"unchanged");
    #[cfg(unix)]
    {
        let link = dir.path().join("fixture-link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(regular_input(&link).is_err());
        assert_eq!(
            fresh_output(&link).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }
}

#[test]
#[ignore = "opt-in regular-file integration fixture"]
fn relocates_a_real_armbian_image() {
    let path =
        PathBuf::from(std::env::var_os(GPT_TEST_IMAGE_ENV).expect("set ARMBIAN_GPT_TEST_IMAGE"));
    let image = regular_input(&path).unwrap();
    let size = image.metadata().unwrap().len();
    assert!(size > 0 && size.is_multiple_of(SECTOR));
    let dir = tempfile::tempdir().unwrap();
    let path = std::env::var_os(GPT_TEST_OUTPUT_ENV)
        .map_or_else(|| dir.path().join(GPT_TEST_OUTPUT_NAME), PathBuf::from);
    let mut out = fresh_output(&path).unwrap();
    let geometry = DeviceGeometry {
        size: size.checked_add(GPT_TEST_EXTRA_BYTES).unwrap(),
        sector_size: SECTOR,
    };
    let stamp = MediaStamp {
        geometry,
        incarnation: 1,
    };
    let mut stream = ImageStream::new(size, geometry);
    let mut input = image.take(size);
    let mut buf = vec![0; config::flash::CHUNK_SIZE];
    loop {
        let count = crate::flash::fill_chunk(&mut input, &mut buf).unwrap();
        if count == 0 {
            break;
        }
        out.write_all(&buf[..count]).unwrap();
        stream.update(&buf[..count]);
    }
    out.set_len(geometry.size).unwrap();
    out.sync_all().unwrap();
    out.seek(SeekFrom::Start(0)).unwrap();
    let before = gptman::GPT::read_from(&mut out, SECTOR).unwrap();
    let mut device = FileDevice(out);
    assert_eq!(
        verify_and_relocate(
            &mut device,
            Some(stream.finish().unwrap()),
            stamp,
            &FlashState::new()
        ),
        Ok(Outcome::Relocated)
    );
    device.0.seek(SeekFrom::Start(0)).unwrap();
    let after = gptman::GPT::read_from(&mut device.0, SECTOR).unwrap();
    let last = geometry.size / SECTOR - 1;
    device.0.seek(SeekFrom::Start(last * SECTOR)).unwrap();
    let backup = gptman::GPTHeader::read_from(&mut device.0).unwrap();
    let entries: Vec<_> = before.iter().map(|(_, part)| part.clone()).collect();
    assert_eq!(after.header.backup_lba, last);
    assert_eq!(
        after.header.partition_entry_lba,
        before.header.partition_entry_lba
    );
    assert_eq!(
        after.header.first_usable_lba,
        before.header.first_usable_lba
    );
    assert_eq!(
        after
            .iter()
            .map(|(_, part)| part.clone())
            .collect::<Vec<_>>(),
        entries
    );
    assert_eq!(backup.primary_lba, last);
    assert_eq!(backup.backup_lba, 1);
    assert_eq!(
        backup.read_partitions(&mut device.0, SECTOR).unwrap(),
        entries
    );
}
