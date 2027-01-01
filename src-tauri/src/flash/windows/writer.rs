// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! Windows-specific flash implementation. Requires Administrator for raw disk access.

use super::partitions::clear_read_only;
use super::volumes::VolumeLocks;
use crate::config;
use crate::config::devices::WINDOWS_GEOMETRY_BUFFER_SIZE;
use crate::devices::{
    device_changed_error, device_read_only_error, opened_disk_is_write_protected,
    parse_disk_geometry_ex, FlashTarget,
};
use crate::errors::{AppError, ErrorCode};
use crate::flash::verify::{data_mismatch_err, short_read_err, verify_cancelled_err};
use crate::flash::{reject_simulated, FlashState};
use crate::utils::{bytes_to_gb, ProgressTracker};
use crate::{log_debug, log_error, log_info, log_warn};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const MODULE: &str = "flash::windows";

#[cfg(target_os = "windows")]
use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;
#[cfg(target_os = "windows")]
use std::os::windows::io::FromRawHandle;

#[cfg(target_os = "windows")]
const FILE_FLAG_NO_BUFFERING: u32 = 0x20000000;
#[cfg(target_os = "windows")]
const FILE_FLAG_WRITE_THROUGH: u32 = 0x80000000;

/// Flashes an image to a block device. Requires Administrator privileges.
pub async fn flash_image(
    image_path: &Path,
    target: &FlashTarget,
    state: Arc<FlashState>,
    verify: bool,
) -> Result<(), AppError> {
    reject_simulated(target.path())?;
    let device_path = target.path();
    state.reset_progress();

    log_info!(
        MODULE,
        "Starting flash: {} -> {}",
        image_path.display(),
        device_path
    );

    let disk_number = extract_disk_number(device_path)?;

    let write_len = crate::utils::check_image(image_path)?;

    // Declared before the device: the locks must outlive its handle.
    let mut volume_locks = VolumeLocks::default();

    // Held through the lock wait: by then the disk number could belong to another disk.
    log_debug!(MODULE, "Opening device for writing...");
    let mut device = open_device_for_write(device_path)?;
    check_opened_device(&device, target)?;

    log_info!(MODULE, "Locking volumes on disk {}...", disk_number);
    volume_locks.acquire(disk_number, write_len, &state)?;
    std::thread::sleep(std::time::Duration::from_millis(
        config::flash::UNMOUNT_DELAY_MS,
    ));

    // Opened after the volume lock: a handle on the target's own volume would make the lock fail.
    let (mut image_file, image_size) = crate::flash::open_image(image_path)?;

    state.total_bytes.store(image_size, Ordering::SeqCst);

    log_info!(
        MODULE,
        "Image size: {} bytes ({:.2} GB)",
        image_size,
        bytes_to_gb(image_size)
    );

    // Again: a volume may have appeared, or the card been swapped, during the wait.
    check_opened_device(&device, target)?;
    state.ensure_not_cancelled()?;
    clear_read_only(&device, disk_number, image_size)?;
    volume_locks.acquire(disk_number, image_size, &state)?;
    let (opened_size, sector_size) = check_opened_device(&device, target)?;
    log_info!(MODULE, "Device sector size: {} bytes", sector_size);

    let chunk_size = config::flash::CHUNK_SIZE;
    let mut buffer = vec![0u8; chunk_size];
    let mut written: u64 = 0;
    // The device was checked against image_size, so never read past it.
    let mut image_reader = Read::by_ref(&mut image_file).take(image_size);

    let mut tracker = ProgressTracker::new(
        "Write",
        MODULE,
        image_size,
        config::logging::WRITE_LOG_INTERVAL_MB,
    );

    log_info!(MODULE, "Writing image to device...");

    loop {
        if state.is_cancelled.load(Ordering::SeqCst) {
            log_info!(MODULE, "Flash cancelled by user");
            return Err(crate::flash::cancelled_err());
        }

        let bytes_read = crate::flash::fill_chunk(&mut image_reader, &mut buffer).map_err(|e| {
            log_error!(MODULE, "Failed to read image: {}", e);
            crate::flash::image_read_err(e)
        })?;

        if bytes_read == 0 {
            break;
        }

        // disk.sys rejects any PhysicalDrive I/O that is not a whole number of sectors.
        let at_eof = bytes_read < buffer.len();
        let to_write = if at_eof {
            let padded = crate::flash::padded_len(bytes_read, sector_size);
            buffer[bytes_read..padded].fill(0);
            if padded != bytes_read {
                log_debug!(
                    MODULE,
                    "Padding final write from {} to {} bytes (sector alignment)",
                    bytes_read,
                    padded
                );
            }
            padded
        } else {
            bytes_read
        };

        let write_end = written.saturating_add(to_write as u64);
        if let Err(e) = crate::flash::check_capacity(write_end, opened_size) {
            log_error!(
                MODULE,
                "Refusing to write past the end of {}: {}",
                device_path,
                e
            );
            return Err(e);
        }

        device.write_all(&buffer[..to_write]).map_err(|e| {
            log_error!(
                MODULE,
                "Failed to write to device at byte {}: {}",
                written,
                e
            );
            match written {
                0 => crate::flash::first_write_err(0, &e),
                _ => crate::flash::write_failed_err(written, e),
            }
        })?;

        written += bytes_read as u64;
        state.written_bytes.store(written, Ordering::SeqCst);

        tracker.update(bytes_read as u64);

        if at_eof {
            break;
        }
    }

    if written != image_size {
        let e = crate::flash::image_length_changed_err(written, image_size);
        log_error!(MODULE, "Image changed during the write: {}", e);
        return Err(e);
    }

    log_debug!(MODULE, "Flushing write cache...");
    device
        .flush()
        .map_err(|e| crate::flash::write_failed_err(written, e))?;
    flush_device_buffers(&device).map_err(|e| crate::flash::write_failed_err(written, e))?;

    tracker.finish();

    if verify {
        log_info!(MODULE, "Starting verification...");
        // Opened before the write handle closes, so it cannot be another disk.
        let written_device = open_device_for_read(device_path)?;
        drop(device);
        std::thread::sleep(std::time::Duration::from_millis(
            config::flash::UNMOUNT_DELAY_MS,
        ));
        verify_with_sector_alignment(&mut image_file, written_device, state)?;
    }

    log_info!(MODULE, "Flash complete, releasing volume locks...");
    Ok(())
}

/// A failure of Windows that no code explains.
fn unnamed(detail: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Unknown, detail)
}

/// Extracts the disk number from a device path (e.g., `\\.\PhysicalDrive1` -> `1`).
fn extract_disk_number(device_path: &str) -> Result<u32, AppError> {
    let prefix = r"\\.\PhysicalDrive";
    if !device_path.starts_with(prefix) {
        return Err(unnamed(format!(
            "Invalid device path: {}. Expected: {}<number>",
            device_path, prefix
        )));
    }

    device_path[prefix.len()..]
        .parse::<u32>()
        .map_err(|e| unnamed(format!("Failed to parse disk number: {e}")))
}

/// Size and sector size of the opened disk, refused unless it is still the one the user confirmed.
fn check_opened_device(
    device: &std::fs::File,
    target: &FlashTarget,
) -> Result<(u64, usize), AppError> {
    let checked = opened_device_geometry(device).and_then(|(size, sector)| {
        let sector_size = crate::flash::validate_sector_size(sector, config::flash::CHUNK_SIZE)?;
        if size != target.size() {
            return Err(device_changed_error(target.path(), target.size(), size));
        }
        if opened_disk_is_write_protected(device) {
            return Err(device_read_only_error(target.path()));
        }
        Ok((size, sector_size))
    });
    checked.inspect_err(|e| log_error!(MODULE, "Refusing to write {}: {}", target.path(), e))
}

/// Flushes all pending writes to the physical device.
#[cfg(target_os = "windows")]
fn flush_device_buffers(device: &std::fs::File) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::FlushFileBuffers;

    unsafe {
        let handle = device.as_raw_handle();
        let result = FlushFileBuffers(handle as *mut _);

        if result == 0 {
            let error_code = windows_sys::Win32::Foundation::GetLastError();
            log_error!(MODULE, "FlushFileBuffers failed: error {}", error_code);
            return Err(format!("Failed to flush buffers: error {}", error_code));
        }
    }

    log_debug!(MODULE, "Buffers flushed successfully");
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn flush_device_buffers(_device: &std::fs::File) -> Result<(), String> {
    Ok(())
}

/// Verifies written data using sector-aligned reads, required by `FILE_FLAG_NO_BUFFERING` (bypasses OS cache).
#[cfg(target_os = "windows")]
fn verify_with_sector_alignment(
    image_file: &mut std::fs::File,
    mut device: std::fs::File,
    state: Arc<FlashState>,
) -> Result<(), AppError> {
    state.is_verifying.store(true, Ordering::SeqCst);
    state.verified_bytes.store(0, Ordering::SeqCst);

    crate::flash::verify::rewind_image(image_file)?;

    let image_size = state.total_bytes.load(Ordering::SeqCst);

    log_info!(
        MODULE,
        "Verifying {} bytes ({:.2} GB)",
        image_size,
        bytes_to_gb(image_size)
    );

    let sector_size = get_device_sector_size(&device)?;
    let chunk_size = config::flash::CHUNK_SIZE;
    let aligned_chunk_size = (chunk_size / sector_size) * sector_size;

    log_debug!(
        MODULE,
        "Sector size: {} bytes, chunk size: {} bytes",
        sector_size,
        aligned_chunk_size
    );

    let mut image_buffer = vec![0u8; aligned_chunk_size];
    let mut device_buffer = vec![0u8; aligned_chunk_size];
    let mut verified: u64 = 0;

    let mut tracker = ProgressTracker::new(
        "Verify",
        MODULE,
        image_size,
        config::logging::WRITE_LOG_INTERVAL_MB,
    );

    while verified < image_size {
        if state.is_cancelled.load(Ordering::SeqCst) {
            return Err(verify_cancelled_err());
        }

        let remaining = image_size - verified;
        let read_size = std::cmp::min(aligned_chunk_size as u64, remaining) as usize;

        let image_read = crate::flash::fill_chunk(image_file, &mut image_buffer[..read_size])
            .map_err(crate::flash::image_read_err)?;

        if image_read == 0 {
            break;
        }

        // Round the device read up to a whole sector (no-buffering requirement).
        let device_read_size = crate::flash::padded_len(image_read, sector_size);

        let mut total_read = 0;
        while total_read < device_read_size {
            let n = device
                .read(&mut device_buffer[total_read..device_read_size])
                .map_err(|e| {
                    AppError::new(
                        ErrorCode::VerifyReadFailed,
                        format!(
                            "Failed to read device at byte {}: {}",
                            verified + total_read as u64,
                            e
                        ),
                    )
                })?;
            if n == 0 {
                break;
            }
            total_read += n;
        }

        if total_read < image_read {
            return Err(short_read_err(verified, image_read, total_read));
        }

        if image_buffer[..image_read] != device_buffer[..image_read] {
            log_error!(MODULE, "Data mismatch at byte {}", verified);

            for i in 0..std::cmp::min(image_read, 16) {
                if image_buffer[i] != device_buffer[i] {
                    log_error!(
                        MODULE,
                        "First mismatch at offset {}: expected {:02x}, got {:02x}",
                        i,
                        image_buffer[i],
                        device_buffer[i]
                    );
                    break;
                }
            }

            return Err(data_mismatch_err(verified));
        }

        verified += image_read as u64;
        state.verified_bytes.store(verified, Ordering::SeqCst);

        tracker.update(image_read as u64);
    }

    crate::flash::verify::check_verified_length(verified, image_size)?;
    tracker.finish();
    Ok(())
}

/// Size and logical sector size of the opened disk, from the same IOCTL device detection uses.
#[cfg(target_os = "windows")]
fn opened_device_geometry(device: &std::fs::File) -> Result<(u64, u64), AppError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Ioctl::IOCTL_DISK_GET_DRIVE_GEOMETRY_EX;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let mut buffer = [0u8; WINDOWS_GEOMETRY_BUFFER_SIZE];
    let mut bytes_returned: u32 = 0;

    let result = unsafe {
        DeviceIoControl(
            device.as_raw_handle() as *mut _,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            std::ptr::null(),
            0,
            buffer.as_mut_ptr() as *mut _,
            buffer.len() as u32,
            &mut bytes_returned,
            std::ptr::null_mut(),
        )
    };
    if result == 0 {
        let error_code = unsafe { GetLastError() };
        return Err(unnamed(format!(
            "Failed to read device size: error {error_code}"
        )));
    }

    let (_, size, sector_size) = parse_disk_geometry_ex(&buffer, bytes_returned)
        .ok_or_else(|| unnamed("Device geometry response was too short"))?;
    i64::try_from(size).map_err(|_| unnamed("Device reported a negative size"))?;
    Ok((size, u64::from(sector_size)))
}

/// Retrieves the logical sector size of the device.
#[cfg(target_os = "windows")]
fn get_device_sector_size(device: &std::fs::File) -> Result<usize, AppError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::IOCTL_DISK_GET_DRIVE_GEOMETRY;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    #[repr(C)]
    struct DiskGeometry {
        cylinders: i64,
        media_type: u32,
        tracks_per_cylinder: u32,
        sectors_per_track: u32,
        bytes_per_sector: u32,
    }

    unsafe {
        let handle = device.as_raw_handle();
        let mut geometry: DiskGeometry = std::mem::zeroed();
        let mut bytes_returned: u32 = 0;

        let result = DeviceIoControl(
            handle as *mut _,
            IOCTL_DISK_GET_DRIVE_GEOMETRY,
            std::ptr::null(),
            0,
            &mut geometry as *mut _ as *mut _,
            std::mem::size_of::<DiskGeometry>() as u32,
            &mut bytes_returned,
            std::ptr::null_mut(),
        );

        if result == 0 {
            log_warn!(MODULE, "Failed to query sector size, using default 512");
            return Ok(512);
        }

        let sector_size = geometry.bytes_per_sector as usize;

        if !(config::flash::MIN_SECTOR_SIZE..=config::flash::MAX_SECTOR_SIZE).contains(&sector_size)
            || !sector_size.is_power_of_two()
        {
            log_warn!(
                MODULE,
                "Invalid sector size {}, using default 512",
                sector_size
            );
            return Ok(512);
        }

        Ok(sector_size)
    }
}

/// Opens device for writing with write-through caching.
#[cfg(target_os = "windows")]
fn open_device_for_write(device_path: &str) -> Result<std::fs::File, AppError> {
    use windows_sys::Win32::Foundation::{
        GetLastError, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    log_debug!(MODULE, "Opening {} for writing", device_path);

    let wide_path: Vec<u16> = OsStr::new(device_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let handle = CreateFileW(
            wide_path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_WRITE_THROUGH,
            std::ptr::null_mut(),
        );

        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            let error_code = GetLastError();
            let msg = match error_code {
                5 => "Access denied. Run as Administrator.".to_string(),
                32 => "Device in use by another process.".to_string(),
                33 => "Device is locked.".to_string(),
                _ => format!("Error code {}", error_code),
            };
            return Err(AppError::new(
                crate::flash::windows_open_code(error_code),
                format!("Failed to open {device_path}: {msg}"),
            ));
        }

        log_debug!(MODULE, "Device opened for writing");
        Ok(std::fs::File::from_raw_handle(handle as *mut _))
    }
}

#[cfg(not(target_os = "windows"))]
fn open_device_for_write(device_path: &str) -> Result<std::fs::File, AppError> {
    std::fs::OpenOptions::new()
        .write(true)
        .read(true)
        .open(device_path)
        .map_err(|e| AppError::new(ErrorCode::DeviceOpenFailed, e).context("Failed to open device"))
}

/// Opens device for reading with cache bypass for verification.
#[cfg(target_os = "windows")]
fn open_device_for_read(device_path: &str) -> Result<std::fs::File, AppError> {
    use windows_sys::Win32::Foundation::{GetLastError, GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    log_debug!(MODULE, "Opening {} for reading", device_path);

    let wide_path: Vec<u16> = OsStr::new(device_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let handle = CreateFileW(
            wide_path.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_NO_BUFFERING,
            std::ptr::null_mut(),
        );

        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            let error_code = GetLastError();
            // Never DEVICE_IN_USE: its text says that nothing was written, and by now everything was.
            return Err(AppError::new(
                ErrorCode::DeviceOpenFailed,
                format!("Failed to open {device_path} for reading: error {error_code}"),
            ));
        }

        log_debug!(MODULE, "Device opened for reading");
        Ok(std::fs::File::from_raw_handle(handle as *mut _))
    }
}

#[cfg(not(target_os = "windows"))]
fn open_device_for_read(device_path: &str) -> Result<std::fs::File, AppError> {
    std::fs::OpenOptions::new()
        .read(true)
        .open(device_path)
        .map_err(|e| AppError::new(ErrorCode::DeviceOpenFailed, e).context("Failed to open device"))
}
