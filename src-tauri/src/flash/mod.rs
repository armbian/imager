// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Platform-specific image flashing: privilege escalation + raw device writing.
//! macOS uses authopen (Touch ID), Linux uses pkexec, Windows needs Administrator.

pub(crate) mod gpt;
mod session;
pub(crate) mod verify;

pub(crate) use session::{FlashSessions, SessionRefusal};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

#[cfg(target_os = "windows")]
use crate::devices::FlashTarget;
use crate::log_error;
use crate::utils::{tagged, TAG_IMAGE_INVALID};

const MODULE: &str = "flash";

/// QDL (Qualcomm EDL) progress state. Uses `std::sync::Mutex` because `qdl_flash`
/// runs in `spawn_blocking`.
pub struct QdlProgress {
    pub is_active: AtomicBool,
    /// Current stage (e.g., "sahara", "firehose", "partition:boot.img")
    pub stage: std::sync::Mutex<String>,
    pub partitions_total: AtomicU64,
    pub partitions_written: AtomicU64,
}

impl QdlProgress {
    pub fn new() -> Self {
        Self {
            is_active: AtomicBool::new(false),
            stage: std::sync::Mutex::new(String::new()),
            partitions_total: AtomicU64::new(0),
            partitions_written: AtomicU64::new(0),
        }
    }

    pub fn reset(&self) {
        self.is_active.store(false, Ordering::SeqCst);
        {
            let mut s = self.stage.lock().unwrap_or_else(|p| p.into_inner());
            *s = String::new();
        }
        self.partitions_total.store(0, Ordering::SeqCst);
        self.partitions_written.store(0, Ordering::SeqCst);
    }
}

#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct FlashResult {
    pub warning: Option<FlashWarning>,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FlashWarning {
    GptRelocateSkipped,
}

/// Flash progress state shared between frontend and backend
pub struct FlashState {
    pub total_bytes: AtomicU64,
    pub written_bytes: AtomicU64,
    pub verified_bytes: AtomicU64,
    pub is_verifying: AtomicBool,
    pub is_cancelled: AtomicBool,
    pub is_waiting: AtomicBool,
    pub is_finalizing: AtomicBool,
    pub finalizing_bytes: AtomicU64,
    pub finalizing_total_bytes: AtomicU64,
    pub qdl: QdlProgress,
    prep_stage: Mutex<Option<&'static str>>,
    finalize_gate: Mutex<()>,
}

impl FlashState {
    pub(crate) fn new() -> Self {
        Self {
            total_bytes: AtomicU64::new(0),
            written_bytes: AtomicU64::new(0),
            verified_bytes: AtomicU64::new(0),
            is_verifying: AtomicBool::new(false),
            is_cancelled: AtomicBool::new(false),
            is_waiting: AtomicBool::new(false),
            is_finalizing: AtomicBool::new(false),
            finalizing_bytes: AtomicU64::new(0),
            finalizing_total_bytes: AtomicU64::new(0),
            qdl: QdlProgress::new(),
            prep_stage: Mutex::new(None),
            finalize_gate: Mutex::new(()),
        }
    }

    pub(crate) fn request_cancel(&self) {
        let _gate = self.finalize_gate.lock().unwrap_or_else(|p| p.into_inner());
        if !self.is_finalizing.load(Ordering::SeqCst) {
            self.is_cancelled.store(true, Ordering::SeqCst);
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub(crate) fn enter_finalizing(&self, total: u64) -> Result<(), String> {
        let _gate = self.finalize_gate.lock().unwrap_or_else(|p| p.into_inner());
        self.ensure_not_cancelled()?;
        self.finalizing_total_bytes.store(total, Ordering::SeqCst);
        self.is_finalizing.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn reset_progress(&self) {
        self.total_bytes.store(0, Ordering::SeqCst);
        self.written_bytes.store(0, Ordering::SeqCst);
        self.verified_bytes.store(0, Ordering::SeqCst);
        self.is_verifying.store(false, Ordering::SeqCst);
        self.qdl.reset();
        self.set_prep_stage(None);
    }

    pub fn set_prep_stage(&self, stage: Option<&'static str>) {
        *self.prep_stage.lock().unwrap_or_else(|p| p.into_inner()) = stage;
    }

    pub fn prep_stage(&self) -> Option<&'static str> {
        *self.prep_stage.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn ensure_not_cancelled(&self) -> Result<(), String> {
        if self.is_cancelled.load(Ordering::SeqCst) {
            return Err(cancelled_err());
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub use linux::flash_image;
#[cfg(target_os = "macos")]
pub(crate) use macos::{claim_saved_authorization, flash_image, SavedAuthorization};
#[cfg(target_os = "windows")]
pub use windows::flash_image;

#[cfg(all(debug_assertions, target_os = "macos"))]
pub(crate) use macos::flash_to_vdisk;

#[cfg(target_os = "linux")]
pub use linux::request_authorization;
#[cfg(target_os = "macos")]
pub use macos::request_authorization;

/// Request authorization before flashing: Touch ID on macOS, pkexec re-launch
/// on Linux when not root, no-op on Windows.
#[cfg(target_os = "windows")]
pub fn request_authorization(target: &FlashTarget) -> Result<bool, String> {
    reject_simulated(target.path())?;
    Ok(true)
}

pub(crate) fn is_simulated_path(path: &str) -> bool {
    path.trim()
        .to_ascii_lowercase()
        .starts_with(crate::config::flash::SIMULATED_DEVICE_PREFIX)
}

/// Called again at every writer entry so a simulated path can never reach real device I/O.
pub(crate) fn reject_simulated(path: &str) -> Result<(), String> {
    if is_simulated_path(path) {
        // The prefix is formatted as data so the release binary check can find it.
        return Err(format!(
            "{} simulated device path refused: {path:?} ({} paths are never written)",
            crate::devices::TAG_INVALID_PATH,
            crate::config::flash::SIMULATED_DEVICE_PREFIX
        ));
    }
    Ok(())
}

/// Open the image and take its length from the handle, refusing anything but a non-empty regular file.
pub(crate) fn open_image(path: &Path) -> Result<(File, u64), String> {
    crate::utils::ensure_regular_nonempty(path)?;
    let file = File::open(path).map_err(|e| {
        let e = format!("Failed to open image {path:?}: {e}");
        log_error!(MODULE, "{}", e);
        e
    })?;
    // Re-checked on the handle: the path may have been swapped since the stat.
    let meta = file.metadata().map_err(|e| {
        let e = format!("Failed to read image file info for {path:?}: {e}");
        log_error!(MODULE, "{}", e);
        e
    })?;
    let len = crate::utils::ensure_regular_nonempty_metadata(path, &meta)?;
    Ok((file, len))
}

/// The image delivered fewer (or more) bytes than its length said.
pub(crate) fn image_length_changed_err(read: u64, expected: u64) -> String {
    tagged(
        TAG_IMAGE_INVALID,
        format!("image delivered {read} bytes, expected {expected}"),
    )
}

pub(crate) fn check_capacity(image_size: u64, device_size: u64) -> Result<(), String> {
    if image_size == 0 {
        return Err(tagged(TAG_IMAGE_INVALID, "image is empty (0 bytes)"));
    }
    // Device sizes are whole sectors, so this also covers the sector padding of the last write.
    if device_size == 0 || image_size > device_size {
        return Err(format!(
            "[DEVICE_TOO_SMALL:{image_size}:{device_size}] image needs {image_size} bytes, device has {device_size}"
        ));
    }
    Ok(())
}

/// Unmount a device before flashing (platform-specific)
#[allow(dead_code)]
pub(crate) fn unmount_device(device_path: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("diskutil")
            .args(["unmountDisk", device_path])
            .output();
    }

    #[cfg(target_os = "linux")]
    {
        let output = Command::new("lsblk")
            .args(["-ln", "-o", "NAME", device_path])
            .output();

        if let Ok(output) = output {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                let part_path = format!("/dev/{}", line.trim());
                let _ = Command::new("umount").arg(&part_path).output();
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = device_path;
    }

    Ok(())
}

/// Tagged device-write failure; the frontend maps `[WRITE_FAILED:<offset>]` to a translated message.
pub(crate) fn write_failed_err(offset: u64, e: impl std::fmt::Display) -> String {
    format!("[WRITE_FAILED:{}] {}", offset, e)
}

pub(crate) fn padded_len(len: usize, sector: usize) -> usize {
    len.div_ceil(sector) * sector
}

/// Read until `buf` is full or the reader is at EOF, so a short count always means EOF.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn fill_chunk<R: Read>(reader: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// Accept only a logical sector size that a padded write of `chunk` bytes can align to.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn validate_sector_size(sector: u64, chunk: usize) -> Result<usize, String> {
    use crate::config::flash::{MAX_SECTOR_SIZE, MIN_SECTOR_SIZE};
    usize::try_from(sector)
        .ok()
        .filter(|s| {
            (MIN_SECTOR_SIZE..=MAX_SECTOR_SIZE).contains(s)
                && s.is_power_of_two()
                && chunk.is_multiple_of(*s)
        })
        .ok_or_else(|| format!("Device reported an unsupported sector size: {sector} bytes"))
}

pub(crate) fn cancelled_err() -> String {
    crate::utils::tagged(
        crate::utils::TAG_CANCELLED,
        crate::config::flash::CANCELLED_ERROR,
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn fsync_checked(fd: i32, written: u64) -> Result<(), String> {
    if unsafe { libc::fsync(fd) } != 0 {
        return Err(write_failed_err(written, std::io::Error::last_os_error()));
    }
    Ok(())
}

/// Write `total` zero bytes in `chunk_size` chunks, shared by the platform
/// quick_erase routines (which keep their own seek/sync).
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn write_zeros(
    device: &mut impl std::io::Write,
    total: usize,
    chunk_size: usize,
) -> Result<(), String> {
    let zero_buffer = vec![0u8; chunk_size];
    let mut erased: usize = 0;
    while erased < total {
        let to_write = std::cmp::min(chunk_size, total - erased);
        device
            .write_all(&zero_buffer[..to_write])
            .map_err(|e| format!("Quick erase failed at byte {}: {}", erased, e))?;
        erased += to_write;
    }
    Ok(())
}

/// Sync device to ensure all data is written to disk
#[allow(dead_code)]
pub(crate) fn sync_device(_device_path: &str) {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let _ = Command::new("sync").output();
    }
}

/// Zeroed `len` bytes starting on an `align` boundary, for raw devices that reject unaligned buffers.
#[cfg(any(test, target_os = "windows"))]
pub(crate) struct AlignedBuf {
    raw: Vec<u8>,
    start: usize,
    len: usize,
}

#[cfg(any(test, target_os = "windows"))]
impl AlignedBuf {
    pub(crate) fn new(len: usize, align: usize) -> io::Result<Self> {
        if !align.is_power_of_two() {
            return Err(io::Error::other(format!(
                "buffer alignment {align} is not a power of two"
            )));
        }
        let total = len
            .checked_add(align)
            .ok_or_else(|| io::Error::other(format!("buffer of {len} bytes is too large")))?;
        let raw = vec![0u8; total];
        let start = raw.as_ptr().align_offset(align);
        if start >= align {
            return Err(io::Error::other("cannot align the I/O buffer"));
        }
        Ok(Self { raw, start, len })
    }
}

#[cfg(any(test, target_os = "windows"))]
impl std::ops::Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.raw[self.start..self.start + self.len]
    }
}

#[cfg(any(test, target_os = "windows"))]
impl std::ops::DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.raw[self.start..self.start + self.len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_simulated_matches_any_case_and_padding() {
        for path in [
            "devsim://sd-32g",
            "DEVSIM://sd-32g",
            "DevSim://x",
            "  devsim://x ",
            "\tdevsim://x\n",
            "devsim://",
        ] {
            assert!(reject_simulated(path).is_err(), "{path:?} was accepted");
        }
        assert!(reject_simulated("devsim://x")
            .unwrap_err()
            .starts_with(crate::devices::TAG_INVALID_PATH));
    }

    #[test]
    fn reject_simulated_lets_real_paths_through() {
        for path in [
            "/dev/disk4",
            "/dev/sdb",
            r"\\.\PhysicalDrive1",
            "qdl://1/5",
            "",
            "/dev/devsim",
        ] {
            assert!(reject_simulated(path).is_ok(), "{path:?} was refused");
        }
    }

    #[test]
    fn reset_progress_keeps_a_pending_cancel() {
        let state = FlashState::new();
        state.written_bytes.store(42, Ordering::SeqCst);
        state.is_cancelled.store(true, Ordering::SeqCst);
        state.set_prep_stage(Some(crate::config::flash::PREP_STAGE_COPYING));
        state.reset_progress();
        assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
        assert_eq!(state.prep_stage(), None);
        assert_eq!(
            state.ensure_not_cancelled().unwrap_err(),
            "[CANCELLED] Flash cancelled"
        );
    }

    #[test]
    fn capacity_allows_exact_fit() {
        assert!(check_capacity(1024, 1024).is_ok());
    }

    #[test]
    fn capacity_refuses_an_empty_image_as_an_image_error() {
        for device_size in [1024, 0] {
            let err = check_capacity(0, device_size).unwrap_err();
            assert!(err.starts_with(TAG_IMAGE_INVALID), "{err}");
            assert!(!err.contains("DEVICE_TOO_SMALL"), "{err}");
        }
    }

    #[test]
    fn open_image_takes_the_length_from_the_handle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.img");
        std::fs::write(&path, [1u8; 700]).unwrap();
        let (_, len) = open_image(&path).unwrap();
        assert_eq!(len, 700);
    }

    #[test]
    fn open_image_refuses_an_empty_file_and_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.img");
        std::fs::write(&path, b"").unwrap();
        for p in [path.as_path(), dir.path()] {
            let err = open_image(p).unwrap_err();
            assert!(err.starts_with(TAG_IMAGE_INVALID), "{err}");
        }
    }

    #[test]
    fn capacity_refuses_one_byte_over() {
        let err = check_capacity(1025, 1024).unwrap_err();
        assert!(err.starts_with("[DEVICE_TOO_SMALL:1025:1024]"));
    }

    #[test]
    fn padded_len_rounds_up_to_whole_sectors() {
        assert_eq!(padded_len(0, 512), 0);
        assert_eq!(padded_len(1024, 512), 1024);
        assert_eq!(padded_len(1, 512), 512);
        assert_eq!(padded_len(513, 512), 1024);
        assert_eq!(padded_len(1, 4096), 4096);
        assert_eq!(padded_len(4097, 4096), 8192);
        let chunk = crate::config::flash::CHUNK_SIZE;
        assert_eq!(padded_len(chunk, 512), chunk);
        assert_eq!(padded_len(chunk, 4096), chunk);
    }

    #[test]
    fn padded_len_covers_the_reported_windows_tail() {
        // 132120858-byte image: the 32nd 4 MiB chunk carries the last 2097434 bytes.
        let image: usize = 132_120_858;
        let tail = image % crate::config::flash::CHUNK_SIZE;
        assert_eq!(tail, 2_097_434);
        assert_eq!(padded_len(tail, 512), 2_097_664);
        assert_eq!(padded_len(tail, 4096), 2_101_248);
    }

    #[test]
    fn padding_never_passes_a_whole_sector_device() {
        for sector in [512usize, 4096] {
            for dev_sectors in [1usize, 2, 7, 1000] {
                let dev = dev_sectors * sector;
                let images = [1, sector - 1, sector, sector + 1, dev - 1, dev];
                for image in images.into_iter().filter(|i| *i <= dev) {
                    assert!(padded_len(image, sector) <= dev, "{image} on {dev}");
                }
            }
        }
    }

    struct ChoppyReader {
        data: Vec<u8>,
        pos: usize,
        step: usize,
        interrupt_next: bool,
    }

    impl Read for ChoppyReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.interrupt_next {
                self.interrupt_next = false;
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            self.interrupt_next = true;
            let n = buf.len().min(self.step).min(self.data.len() - self.pos);
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    #[test]
    fn fill_chunk_fills_across_short_and_interrupted_reads() {
        let data: Vec<u8> = (0..2500u32).map(|i| (i % 251) as u8).collect();
        let mut reader = ChoppyReader {
            data: data.clone(),
            pos: 0,
            step: 300,
            interrupt_next: true,
        };
        let mut buf = vec![0xAAu8; 1024];

        assert_eq!(fill_chunk(&mut reader, &mut buf).unwrap(), 1024);
        assert_eq!(&buf[..], &data[..1024]);
        assert_eq!(fill_chunk(&mut reader, &mut buf).unwrap(), 1024);
        assert_eq!(&buf[..], &data[1024..2048]);
        assert_eq!(fill_chunk(&mut reader, &mut buf).unwrap(), 452);
        assert_eq!(&buf[..452], &data[2048..]);
        assert_eq!(fill_chunk(&mut reader, &mut buf).unwrap(), 0);
    }

    #[test]
    fn fill_chunk_stops_at_a_take_limit() {
        let data = vec![7u8; 4096];
        let mut reader = (&data[..]).take(1000);
        let mut buf = vec![0u8; 4096];
        assert_eq!(fill_chunk(&mut reader, &mut buf).unwrap(), 1000);
        assert_eq!(fill_chunk(&mut reader, &mut buf).unwrap(), 0);
    }

    #[test]
    fn fill_chunk_passes_real_errors_through() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("boom"))
            }
        }
        let err = fill_chunk(&mut Broken, &mut [0u8; 16]).unwrap_err();
        assert_eq!(err.to_string(), "boom");
    }

    #[test]
    fn sector_size_accepts_only_aligned_powers_of_two() {
        let chunk = crate::config::flash::CHUNK_SIZE;
        for ok in [512u64, 1024, 2048, 4096, 8192] {
            assert_eq!(validate_sector_size(ok, chunk).unwrap(), ok as usize);
        }
        for bad in [0u64, 1, 256, 520, 3000, 4095, 16384, u64::MAX] {
            assert!(validate_sector_size(bad, chunk).is_err(), "{bad} accepted");
        }
        assert!(validate_sector_size(4096, 4096 + 512).is_err());
    }

    #[test]
    fn cancel_and_start_of_gpt_mutation_have_a_single_cutoff() {
        let cancelled = FlashState::new();
        cancelled.request_cancel();
        assert_eq!(cancelled.enter_finalizing(100), Err(cancelled_err()));
        assert!(!cancelled.is_finalizing.load(Ordering::SeqCst));
        let committing = FlashState::new();
        committing.enter_finalizing(100).unwrap();
        committing.request_cancel();
        assert!(committing.ensure_not_cancelled().is_ok());
        assert!(committing.is_finalizing.load(Ordering::SeqCst));
    }

    #[test]
    fn aligned_buf_starts_on_the_boundary_and_is_zeroed() {
        for (len, align) in [(512, 4096), (16384, 16384), (0, 512), (513, 4096)] {
            let buf = AlignedBuf::new(len, align).unwrap();
            assert_eq!(buf.len(), len);
            assert_eq!(buf.as_ptr() as usize % align, 0, "{len}/{align}");
            assert!(buf.iter().all(|b| *b == 0));
        }
        assert!(AlignedBuf::new(512, 3000).is_err());
        assert!(AlignedBuf::new(usize::MAX, 4096).is_err());
    }

    #[test]
    fn capacity_refuses_unknown_device_size() {
        assert!(check_capacity(1, 0)
            .unwrap_err()
            .starts_with("[DEVICE_TOO_SMALL:1:0]"));
    }
}
