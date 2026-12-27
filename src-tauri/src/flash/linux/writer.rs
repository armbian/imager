// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Linux device writer. Uses UDisks2 (polkit auth) so the app can run as a
//! normal user, falling back to a direct open only when UDisks2 could not be asked.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::os::unix::io::{AsRawFd, FromRawFd};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::config;
use crate::devices::{device_changed_error, FlashTarget, TAG_INVALID_PATH};
use crate::flash::{open_image, reject_simulated, sync_device, unmount_device, FlashState};
use crate::utils::{bytes_to_gb, tagged, ProgressTracker};
use crate::{log_debug, log_error, log_info};

const MODULE: &str = "flash::linux::writer";

// Twins of DEVICE_ERROR_KEYS in src/utils/errorUtils.ts
const TAG_AUTH_CANCELLED: &str = "[AUTH_CANCELLED]";
const TAG_AUTH_FAILED: &str = "[AUTH_FAILED]";
const TAG_OPEN_FAILED: &str = "[DEVICE_OPEN_FAILED]";

#[derive(Debug)]
enum UdisksFailure {
    /// No request left, so nobody can have refused it.
    NotAsked(String),
    /// Maybe refused: UDisks2 also answers `Failed` when polkit breaks. Nothing else may open the device.
    Asked(String),
}

/// Open a block device for writing via UDisks2, which prompts polkit auth as needed.
async fn open_device_udisks2(device_path: &str) -> Result<File, UdisksFailure> {
    use std::collections::HashMap;
    use UdisksFailure::{Asked, NotAsked};

    log_debug!(MODULE, "Opening device via UDisks2: {}", device_path);

    let client = udisks2::Client::new()
        .await
        .map_err(|e| NotAsked(format!("Failed to connect to UDisks2: {}", e)))?;

    // /dev/sdX maps to /org/freedesktop/UDisks2/block_devices/sdX.
    let dev_name = device_path
        .strip_prefix("/dev/")
        .ok_or_else(|| NotAsked(format!("Invalid device path: {}", device_path)))?;

    let object_path = format!("/org/freedesktop/UDisks2/block_devices/{}", dev_name);

    log_debug!(MODULE, "UDisks2 object path: {}", object_path);

    let object = client
        .object(object_path.as_str())
        .map_err(|e| NotAsked(format!("Not found in UDisks2: {} ({})", device_path, e)))?;

    let block = object
        .block()
        .await
        .map_err(|e| NotAsked(format!("Failed to get block interface: {}", e)))?;

    let options: HashMap<&str, udisks2::zbus::zvariant::Value<'_>> = HashMap::new();

    let fd = block
        .open_device("rw", options)
        .await
        .map_err(|e| Asked(open_error(&e)))?;

    log_info!(MODULE, "Device opened via UDisks2");

    // Take ownership of the fd as a File, then forget the OwnedFd so it isn't closed twice.
    let raw_fd = fd.as_raw_fd();
    let file = unsafe { File::from_raw_fd(raw_fd) };
    std::mem::forget(fd);

    Ok(file)
}

fn open_error(error: &udisks2::Error) -> String {
    use udisks2::Error::{NotAuthorized, NotAuthorizedCanObtain, NotAuthorizedDismissed};
    let tag = match error {
        NotAuthorizedDismissed => TAG_AUTH_CANCELLED,
        NotAuthorized | NotAuthorizedCanObtain => TAG_AUTH_FAILED,
        _ => TAG_OPEN_FAILED,
    };
    tagged(tag, format!("UDisks2 did not open the device: {error}"))
}

/// The kernel decides here: only root and the `disk` group get through.
fn open_after_udisks(failure: UdisksFailure, device_path: &str) -> Result<File, String> {
    match failure {
        UdisksFailure::Asked(reason) => Err(reason),
        UdisksFailure::NotAsked(reason) => {
            log_info!(MODULE, "{}. Opening the device directly", reason);
            open_device_direct(device_path)
        }
    }
}

fn open_device_direct(device_path: &str) -> Result<File, String> {
    use std::fs::OpenOptions;

    if !device_path.starts_with("/dev/") || device_path.contains("..") {
        return Err(format!(
            "{TAG_INVALID_PATH} refusing direct open of {device_path:?}"
        ));
    }

    log_debug!(MODULE, "Attempting direct device open: {}", device_path);

    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(device_path)
        .map_err(|e| {
            let tag = match e.kind() {
                std::io::ErrorKind::PermissionDenied => TAG_AUTH_FAILED,
                _ => TAG_OPEN_FAILED,
            };
            tagged(tag, format!("Failed to open device {device_path}: {e}"))
        })
}

fn check_opened_device(device: &mut File, target: &FlashTarget) -> Result<(), String> {
    let metadata = device
        .metadata()
        .map_err(|e| format!("Failed to stat device {}: {}", target.path(), e))?;
    if !metadata.file_type().is_block_device() {
        return Err(format!(
            "{TAG_INVALID_PATH} {:?} is not a block device",
            target.path()
        ));
    }

    let size = device
        .seek(SeekFrom::End(0))
        .map_err(|e| format!("Failed to read device size: {}", e))?;
    device
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("Failed to seek to start: {}", e))?;

    if size != target.size() {
        return Err(device_changed_error(target.path(), target.size(), size));
    }
    Ok(())
}

/// Flash an image to a block device
pub async fn flash_image(
    image_path: &Path,
    target: &FlashTarget,
    state: Arc<FlashState>,
    verify: bool,
) -> Result<(), String> {
    reject_simulated(target.path())?;
    let device_path = target.path();
    state.reset_progress();

    log_info!(
        MODULE,
        "Starting flash: {} -> {}",
        image_path.display(),
        device_path
    );

    log_info!(MODULE, "Unmounting device partitions...");
    unmount_device(device_path)?;

    // Give the unmount a moment to settle before writing.
    std::thread::sleep(std::time::Duration::from_millis(
        config::flash::UNMOUNT_DELAY_MS,
    ));

    // Opened after the unmount: a handle on the target's own filesystem would keep it busy and mounted.
    let (mut image_file, image_size) = open_image(image_path)?;

    state.total_bytes.store(image_size, Ordering::SeqCst);

    log_info!(
        MODULE,
        "Image size: {} bytes ({:.2} GB)",
        image_size,
        bytes_to_gb(image_size)
    );

    log_debug!(MODULE, "Opening device for writing...");
    let mut device = match open_device_udisks2(device_path).await {
        Ok(file) => file,
        Err(failure) => open_after_udisks(failure, device_path).inspect_err(|e| {
            log_error!(MODULE, "Not writing {}: {}", device_path, e);
        })?,
    };

    if let Err(e) = check_opened_device(&mut device, target) {
        log_error!(MODULE, "Refusing to write {}: {}", device_path, e);
        return Err(e);
    }

    let device_fd = device.as_raw_fd();

    state.ensure_not_cancelled()?;
    quick_erase(&mut device)?;

    let chunk_size = config::flash::CHUNK_SIZE;
    let mut buffer = vec![0u8; chunk_size];
    let mut written: u64 = 0;

    let mut tracker = ProgressTracker::new(
        "Write",
        MODULE,
        image_size,
        config::logging::WRITE_LOG_INTERVAL_MB,
    );

    log_info!(MODULE, "Writing image...");

    // Sync periodically so progress reflects actual disk writes, not page cache
    let mut bytes_since_sync: u64 = 0;

    loop {
        state.ensure_not_cancelled()?;

        let bytes_read = image_file
            .read(&mut buffer)
            .map_err(|e| format!("Failed to read image: {}", e))?;

        if bytes_read == 0 {
            break;
        }

        if let Err(e) = device.write_all(&buffer[..bytes_read]) {
            log_error!(MODULE, "Write error at byte {}: {}", written, e);
            return Err(crate::flash::write_failed_err(written, e));
        }

        written += bytes_read as u64;
        bytes_since_sync += bytes_read as u64;

        if bytes_since_sync >= config::logging::LINUX_SYNC_INTERVAL {
            // A failing card often surfaces only here, when buffered pages hit the device.
            if unsafe { libc::fdatasync(device_fd) } != 0 {
                let e = std::io::Error::last_os_error();
                log_error!(MODULE, "fdatasync failed at byte {}: {}", written, e);
                return Err(crate::flash::write_failed_err(written, e));
            }
            bytes_since_sync = 0;
            state.written_bytes.store(written, Ordering::SeqCst);
        }

        tracker.update(bytes_read as u64);
    }

    if written != image_size {
        let e = crate::flash::image_length_changed_err(written, image_size);
        log_error!(MODULE, "Image changed during the write: {}", e);
        return Err(e);
    }

    tracker.finish();
    log_debug!(MODULE, "Syncing...");

    device
        .flush()
        .map_err(|e| crate::flash::write_failed_err(written, e))?;
    crate::flash::fsync_checked(device_fd, written)?;
    sync_device(device_path);

    if verify {
        log_info!(MODULE, "Starting verification...");
        state.is_verifying.store(true, Ordering::SeqCst);
        state.verified_bytes.store(0, Ordering::SeqCst);

        // Drop page cache so verification reads from the device, not cached data
        unsafe {
            libc::posix_fadvise(device_fd, 0, image_size as i64, libc::POSIX_FADV_DONTNEED);
        }

        device
            .seek(SeekFrom::Start(0))
            .map_err(|e| format!("Failed to seek device: {}", e))?;

        verify_written_data(&mut image_file, &mut device, state.clone())?;
    }

    log_info!(MODULE, "Flash complete!");
    Ok(())
}

/// Zero the first portion of the device to wipe the old partition table.
fn quick_erase(device: &mut File) -> Result<(), String> {
    let erase_size = config::flash::QUICK_ERASE_SIZE;
    let chunk_size = config::flash::ERASE_CHUNK_SIZE;

    log_debug!(
        MODULE,
        "Quick erase: writing zeros to first {} MB",
        erase_size / (1024 * 1024)
    );

    device
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("Failed to seek to start: {}", e))?;

    crate::flash::write_zeros(device, erase_size, chunk_size)?;

    device
        .flush()
        .map_err(|e| crate::flash::write_failed_err(0, e))?;

    // Rewind so the image write starts at offset 0.
    device
        .seek(SeekFrom::Start(0))
        .map_err(|e| format!("Failed to seek to start: {}", e))?;

    log_debug!(MODULE, "Quick erase complete");
    Ok(())
}

/// Verify written data
fn verify_written_data(
    image_file: &mut File,
    device: &mut File,
    state: Arc<FlashState>,
) -> Result<(), String> {
    crate::flash::verify::rewind_image(image_file)?;
    crate::flash::verify::verify_data(image_file, device, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use udisks2::Error;

    // Every user can open it, like a `disk` group user can open a card.
    const OPEN_TO_ALL: &str = "/dev/null";

    #[test]
    fn a_device_that_was_asked_for_is_never_opened_another_way() {
        for error in [
            Error::NotAuthorizedDismissed,
            Error::NotAuthorized,
            Error::NotAuthorizedCanObtain,
            Error::Failed,
            Error::Zbus(udisks2::zbus::Error::InterfaceNotFound),
        ] {
            let failure = UdisksFailure::Asked(open_error(&error));
            assert!(
                open_after_udisks(failure, OPEN_TO_ALL).is_err(),
                "{error:?}"
            );
        }
    }

    #[test]
    fn without_udisks_the_kernel_decides() {
        let absent = || UdisksFailure::NotAsked("no UDisks2".into());
        assert!(open_after_udisks(absent(), OPEN_TO_ALL).is_ok());
        let gone = open_after_udisks(absent(), "/dev/no-such-disk").unwrap_err();
        assert!(gone.starts_with(TAG_OPEN_FAILED), "{gone}");
    }

    #[test]
    fn a_refusal_says_how_it_went() {
        for (error, tag) in [
            (Error::NotAuthorizedDismissed, TAG_AUTH_CANCELLED),
            (Error::NotAuthorized, TAG_AUTH_FAILED),
            (Error::NotAuthorizedCanObtain, TAG_AUTH_FAILED),
            (Error::Failed, TAG_OPEN_FAILED),
        ] {
            assert!(open_error(&error).starts_with(tag), "{error:?}");
        }
    }
}
