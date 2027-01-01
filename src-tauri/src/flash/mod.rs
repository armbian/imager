// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Platform-specific image flashing: privilege escalation + raw device writing.
//! macOS uses authopen (Touch ID), Linux asks through UDisks2, Windows needs Administrator.

pub(crate) mod verify;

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
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, OwnedMutexGuard};

use crate::devices::invalid_path_error;
#[cfg(target_os = "windows")]
use crate::devices::FlashTarget;
use crate::errors::{AppError, ErrorCode};
use crate::utils::missing_or;
use crate::{log_error, log_info};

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

// Each flash command takes the next number.
static GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn current_generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

#[derive(Debug, PartialEq, Eq)]
pub enum SessionRefusal {
    Cancelled(u64),
    Busy(u64),
}

impl SessionRefusal {
    pub fn generation(&self) -> u64 {
        match self {
            SessionRefusal::Cancelled(g) | SessionRefusal::Busy(g) => *g,
        }
    }

    /// For the block-device path; QDL callers map `Cancelled` to their own error.
    pub fn error(&self) -> AppError {
        match self {
            SessionRefusal::Cancelled(_) => cancelled_err(),
            SessionRefusal::Busy(_) => {
                AppError::new(ErrorCode::FlashBusy, crate::config::flash::BUSY_ERROR)
            }
        }
    }
}

pub struct FlashSession {
    generation: u64,
    _slot: OwnedMutexGuard<()>,
}

struct WaitingGuard<'a>(&'a AtomicU64);

impl Drop for WaitingGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl FlashSession {
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// Flash progress state shared between frontend and backend
pub struct FlashState {
    pub total_bytes: AtomicU64,
    pub written_bytes: AtomicU64,
    pub verified_bytes: AtomicU64,
    pub is_verifying: AtomicBool,
    pub is_cancelled: AtomicBool,
    pub qdl: QdlProgress,
    prep_stage: std::sync::Mutex<Option<&'static str>>,
    slot: Arc<Mutex<()>>,
    session_generation: AtomicU64,
    cancelled_generation: AtomicU64,
    waiting: AtomicU64,
}

impl FlashState {
    pub fn new() -> Self {
        Self {
            total_bytes: AtomicU64::new(0),
            written_bytes: AtomicU64::new(0),
            verified_bytes: AtomicU64::new(0),
            is_verifying: AtomicBool::new(false),
            is_cancelled: AtomicBool::new(false),
            qdl: QdlProgress::new(),
            prep_stage: std::sync::Mutex::new(None),
            slot: Arc::new(Mutex::new(())),
            session_generation: AtomicU64::new(0),
            cancelled_generation: AtomicU64::new(0),
            waiting: AtomicU64::new(0),
        }
    }

    /// Cancel every flash started so far, including one still waiting for its turn.
    pub fn cancel(&self) {
        // The global counter, so a flash that has just taken its number is covered too.
        self.cancelled_generation
            .fetch_max(GENERATION.load(Ordering::SeqCst), Ordering::SeqCst);
        self.is_cancelled.store(true, Ordering::SeqCst);
    }

    /// Wait for the previous flash to release the device, then clear progress.
    pub async fn begin_session(&self) -> Result<FlashSession, SessionRefusal> {
        self.begin_session_within(Duration::from_secs(crate::config::flash::BUSY_WAIT_SECS))
            .await
    }

    async fn begin_session_within(&self, wait: Duration) -> Result<FlashSession, SessionRefusal> {
        let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        self.waiting.fetch_add(1, Ordering::SeqCst);
        // Released after the progress reset, so a poll that sees no waiter never reads the previous flash.
        let _waiting = WaitingGuard(&self.waiting);
        let deadline = Instant::now() + wait;
        let mut waited = false;
        loop {
            if self.cancelled_generation.load(Ordering::SeqCst) >= generation {
                return Err(SessionRefusal::Cancelled(generation));
            }
            if let Ok(slot) = self.slot.clone().try_lock_owned() {
                self.session_generation.store(generation, Ordering::SeqCst);
                self.reset_progress();
                // Clear first, then re-check, so a cancel landing in between is never lost.
                self.is_cancelled.store(false, Ordering::SeqCst);
                if self.cancelled_generation.load(Ordering::SeqCst) >= generation {
                    self.is_cancelled.store(true, Ordering::SeqCst);
                }
                return Ok(FlashSession {
                    generation,
                    _slot: slot,
                });
            }
            if Instant::now() >= deadline {
                return Err(SessionRefusal::Busy(generation));
            }
            if !waited {
                waited = true;
                log_info!("flash", "Waiting for the previous flash to finish");
            }
            tokio::time::sleep(Duration::from_millis(crate::config::flash::BUSY_POLL_MS)).await;
        }
    }

    /// True while a flash waits for its turn; progress still describes the previous flash then.
    pub fn is_waiting(&self) -> bool {
        self.waiting.load(Ordering::SeqCst) > 0
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn session_generation(&self) -> u64 {
        self.session_generation.load(Ordering::SeqCst)
    }

    /// Writers call this instead of a full reset, so a cancel pressed before the write still stops it.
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

    pub fn ensure_not_cancelled(&self) -> Result<(), AppError> {
        if self.is_cancelled.load(Ordering::SeqCst) {
            return Err(cancelled_err());
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub use linux::flash_image;
#[cfg(target_os = "macos")]
pub use macos::flash_image;
#[cfg(target_os = "windows")]
pub use windows::flash_image;

#[cfg(all(debug_assertions, target_os = "macos"))]
pub(crate) use macos::flash_to_vdisk;

/// Drop an authorization saved before flash `generation` began; a newer one belongs to a later flash.
pub fn discard_saved_authorization(generation: u64) {
    #[cfg(target_os = "macos")]
    macos::discard_saved_authorization(generation);
    #[cfg(not(target_os = "macos"))]
    let _ = generation;
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn saved_before(saved_at: u64, generation: u64) -> bool {
    saved_at < generation
}

#[cfg(target_os = "linux")]
pub use linux::request_authorization;
#[cfg(target_os = "macos")]
pub use macos::request_authorization;

/// Nothing to ask here: Windows asked for Administrator when the app started.
#[cfg(target_os = "windows")]
pub fn request_authorization(target: &FlashTarget) -> Result<bool, AppError> {
    reject_simulated(target.path())?;
    Ok(true)
}

pub(crate) fn is_simulated_path(path: &str) -> bool {
    path.trim()
        .to_ascii_lowercase()
        .starts_with(crate::config::flash::SIMULATED_DEVICE_PREFIX)
}

/// Called again at every writer entry so a simulated path can never reach real device I/O.
pub(crate) fn reject_simulated(path: &str) -> Result<(), AppError> {
    if is_simulated_path(path) {
        // The prefix is formatted as data so the release binary check can find it.
        return Err(invalid_path_error(format!(
            "simulated device path refused: {path:?} ({} paths are never written)",
            crate::config::flash::SIMULATED_DEVICE_PREFIX
        )));
    }
    Ok(())
}

/// Open the image and take its length from the handle, refusing anything but a non-empty regular file, unpacked.
pub(crate) fn open_image(path: &Path) -> Result<(File, u64), AppError> {
    crate::utils::check_raw_image(path)?;
    let file = File::open(path).map_err(|e| {
        let code = missing_or(ErrorCode::Unknown, &e);
        let e = AppError::new(code, format!("Failed to open image {path:?}: {e}"));
        log_error!(MODULE, "{}", e);
        e
    })?;
    // Re-checked on the handle: the path may have been swapped since the stat.
    let meta = file.metadata().map_err(|e| {
        let e = AppError::new(
            ErrorCode::Unknown,
            format!("Failed to read image file info for {path:?}: {e}"),
        );
        log_error!(MODULE, "{}", e);
        e
    })?;
    let len = crate::utils::check_image_metadata(path, &meta)?;
    Ok((file, len))
}

/// The image delivered fewer (or more) bytes than its length said.
pub(crate) fn image_length_changed_err(read: u64, expected: u64) -> AppError {
    AppError::new(
        ErrorCode::ImageInvalid,
        format!("image delivered {read} bytes, expected {expected}"),
    )
}

pub(crate) fn check_capacity(image_size: u64, device_size: u64) -> Result<(), AppError> {
    if image_size == 0 {
        return Err(AppError::new(
            ErrorCode::ImageInvalid,
            "image is empty (0 bytes)",
        ));
    }
    // Device sizes are whole sectors, so this also covers the sector padding of the last write.
    if device_size == 0 || image_size > device_size {
        return Err(AppError::new(
            ErrorCode::DeviceTooSmall {
                needed: image_size,
                available: device_size,
            },
            format!("image needs {image_size} bytes, device has {device_size}"),
        ));
    }
    Ok(())
}

/// Unmount a device before flashing (platform-specific)
#[allow(dead_code)]
pub(crate) fn unmount_device(device_path: &str) -> Result<(), AppError> {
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

pub(crate) fn write_failed_err(offset: u64, e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::WriteFailed { offset }, e)
}

/// What stopped the first write of all. Part of it may have reached the disk.
pub(crate) fn first_write_err(offset: u64, e: &io::Error) -> AppError {
    let code = if cfg!(target_os = "linux") {
        linux_first_write_code(e.raw_os_error(), offset)
    } else {
        ErrorCode::DeviceNotWritable
    };
    AppError::new(code, format!("First write failed at byte {offset}: {e}"))
}

/// Linux refuses a write to a read-only disk with EPERM, and one past its end with ENOSPC (`block/fops.c`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_first_write_code(errno: Option<i32>, offset: u64) -> ErrorCode {
    const EPERM: i32 = 1;
    const ENOSPC: i32 = 28;
    match errno {
        // Past the first byte something is already erased, and a read-only disk is told as unchanged.
        Some(EPERM) if offset == 0 => ErrorCode::DeviceReadOnly,
        Some(ENOSPC) => ErrorCode::WriteFailed { offset },
        _ => ErrorCode::DeviceNotWritable,
    }
}

/// Windows says that somebody else holds the disk with two codes only: a refused access is not one of them.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn windows_open_code(error: u32) -> ErrorCode {
    const ERROR_SHARING_VIOLATION: u32 = 32;
    const ERROR_LOCK_VIOLATION: u32 = 33;
    match error {
        ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION => ErrorCode::DeviceInUse,
        _ => ErrorCode::DeviceOpenFailed,
    }
}

pub(crate) fn image_read_err(e: io::Error) -> AppError {
    AppError::new(ErrorCode::ImageReadFailed, e).context("Failed to read image")
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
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
pub(crate) fn validate_sector_size(sector: u64, chunk: usize) -> Result<usize, AppError> {
    use crate::config::flash::{MAX_SECTOR_SIZE, MIN_SECTOR_SIZE};
    usize::try_from(sector)
        .ok()
        .filter(|s| {
            (MIN_SECTOR_SIZE..=MAX_SECTOR_SIZE).contains(s)
                && s.is_power_of_two()
                && chunk.is_multiple_of(*s)
        })
        .ok_or_else(|| {
            AppError::new(
                ErrorCode::Unknown,
                format!("Device reported an unsupported sector size: {sector} bytes"),
            )
        })
}

/// Windows refuses raw writes only inside a mounted file system, so other volumes don't need the lock.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn refused_lock_stops_write(
    has_file_system: bool,
    volume_start: Option<u64>,
    write_len: u64,
) -> bool {
    has_file_system && volume_start.is_none_or(|start| start < write_len)
}

pub(crate) fn cancelled_err() -> AppError {
    AppError::new(ErrorCode::Cancelled, crate::config::flash::CANCELLED_ERROR)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn fsync_checked(fd: i32, written: u64) -> Result<(), AppError> {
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
) -> Result<(), AppError> {
    let zero_buffer = vec![0u8; chunk_size];
    let mut erased: usize = 0;
    while erased < total {
        let to_write = std::cmp::min(chunk_size, total - erased);
        device
            .write_all(&zero_buffer[..to_write])
            .map_err(|e| first_write_err(erased as u64, &e))?;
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

#[cfg(test)]
#[path = "../../../tests/backend/flash/mod.rs"]
mod tests;
