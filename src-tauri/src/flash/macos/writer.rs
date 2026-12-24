// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

//! macOS device writer: opens devices via authopen authorization and writes data.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::io::{AsRawFd, FromRawFd};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::config;
use crate::devices::{device_changed_error, FlashTarget, TAG_INVALID_PATH};
use crate::flash::gpt::DeviceGeometry;
use crate::flash::verify::{verify_data, ImageStream};
use crate::flash::{
    open_image, reject_simulated, sync_device, unmount_device, FlashResult, FlashState,
};
use crate::utils::{bytes_to_gb, ProgressTracker};
use crate::{log_debug, log_error, log_info};

use super::authorization::{raw_device_path, SavedAuthorization};

const MODULE: &str = "flash::macos::writer";

/// Sector size for raw device I/O alignment on macOS (/dev/rdisk)
const SECTOR_SIZE: usize = 512;

// <sys/disk.h>: _IOR('d', 24, uint32_t) and _IOR('d', 25, uint64_t); libc does not export them.
const DKIOCGETBLOCKSIZE: libc::c_ulong = 0x4004_6418;
const DKIOCGETBLOCKCOUNT: libc::c_ulong = 0x4008_6419;

fn open_device_with_saved_auth(
    device_path: &str,
    auth: &SavedAuthorization,
) -> Result<File, String> {
    if auth.device_path != device_path {
        return Err(format!(
            "Authorization mismatch: saved for {} but trying to open {}",
            auth.device_path, device_path
        ));
    }

    let result = unsafe {
        // Socket pair receives the device fd back from authopen via SCM_RIGHTS.
        let mut sock_pair: [i32; 2] = [0; 2];
        if libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, sock_pair.as_mut_ptr()) != 0 {
            return Err("Failed to create socket pair".to_string());
        }

        // Pipe feeds the external auth form to authopen's stdin.
        let mut stdin_pipe: [i32; 2] = [0; 2];
        if libc::pipe(stdin_pipe.as_mut_ptr()) != 0 {
            libc::close(sock_pair[0]);
            libc::close(sock_pair[1]);
            return Err("Failed to create stdin pipe".to_string());
        }

        let pid = libc::fork();
        if pid < 0 {
            libc::close(sock_pair[0]);
            libc::close(sock_pair[1]);
            libc::close(stdin_pipe[0]);
            libc::close(stdin_pipe[1]);
            return Err("Failed to fork".to_string());
        }

        if pid == 0 {
            // Child: wire stdout to the socket and stdin to the auth pipe, then exec authopen.
            libc::close(sock_pair[0]);
            libc::close(stdin_pipe[1]);

            libc::dup2(sock_pair[1], libc::STDOUT_FILENO);
            libc::dup2(stdin_pipe[0], libc::STDIN_FILENO);

            let authopen = std::ffi::CString::new("/usr/libexec/authopen").expect("static string");
            let arg_stdoutpipe = std::ffi::CString::new("-stdoutpipe").expect("static string");
            let arg_extauth = std::ffi::CString::new("-extauth").expect("static string");
            let arg_o = std::ffi::CString::new("-o").expect("static string");
            let arg_mode = std::ffi::CString::new("2").expect("static string");
            let path = match std::ffi::CString::new(device_path) {
                Ok(p) => p,
                Err(_) => libc::_exit(2),
            };

            libc::execl(
                authopen.as_ptr(),
                authopen.as_ptr(),
                arg_stdoutpipe.as_ptr(),
                arg_extauth.as_ptr(),
                arg_o.as_ptr(),
                arg_mode.as_ptr(),
                path.as_ptr(),
                std::ptr::null::<libc::c_char>(),
            );

            libc::_exit(1);
        }

        // Parent.
        libc::close(sock_pair[1]);
        libc::close(stdin_pipe[0]);

        log_debug!(MODULE, "Sending saved authorization to authopen");
        libc::write(
            stdin_pipe[1],
            auth.external_form.bytes.as_ptr() as *const libc::c_void,
            auth.external_form.bytes.len(),
        );
        libc::close(stdin_pipe[1]);

        // Receive the device fd from authopen over the socket.
        let buf_size = 64;
        let mut buf = vec![0u8; buf_size];

        let cmsg_size = libc::CMSG_SPACE(std::mem::size_of::<i32>() as u32) as usize;
        let mut cmsg_buf = vec![0u8; cmsg_size];

        let mut iov = libc::iovec {
            iov_base: buf.as_mut_ptr() as *mut libc::c_void,
            iov_len: buf_size,
        };

        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cmsg_buf.as_mut_ptr() as *mut libc::c_void;
        msg.msg_controllen = cmsg_size as u32;

        let size = libc::recvmsg(sock_pair[0], &mut msg, 0);
        log_debug!(MODULE, "recvmsg returned size: {}", size);

        // Reap the child, retrying on EINTR.
        let mut status: i32 = 0;
        loop {
            let wpid = libc::waitpid(pid, &mut status, 0);
            if wpid != -1 || *libc::__error() != libc::EINTR {
                break;
            }
        }

        log_debug!(MODULE, "authopen exit code: {}", libc::WEXITSTATUS(status));

        libc::close(sock_pair[0]);

        if size <= 0 {
            return Err(format!("Failed to receive file descriptor (size={})", size));
        }

        if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) != 0 {
            return Err(format!(
                "authopen failed with exit code {}",
                libc::WEXITSTATUS(status)
            ));
        }

        // Pull the fd out of the SCM_RIGHTS control message.
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        if cmsg.is_null() {
            return Err("No control message received".to_string());
        }

        let cmsg_ref = &*cmsg;
        if cmsg_ref.cmsg_type != libc::SCM_RIGHTS {
            return Err("Unexpected control message type".to_string());
        }

        let fd_ptr = libc::CMSG_DATA(cmsg) as *const i32;
        let fd = *fd_ptr;

        if fd < 0 {
            return Err("Received invalid file descriptor".to_string());
        }

        log_debug!(MODULE, "Successfully received fd: {}", fd);
        File::from_raw_fd(fd)
    };

    Ok(result)
}

/// Zero the first portion of the device to wipe the old partition table.
pub fn quick_erase(device: &mut File, device_fd: i32) -> Result<(), String> {
    let erase_size = config::flash::QUICK_ERASE_SIZE;
    let chunk_size = config::flash::ERASE_CHUNK_SIZE;

    log_debug!(
        MODULE,
        "Quick erase: writing zeros to first {} MB",
        erase_size / (1024 * 1024)
    );

    unsafe {
        libc::lseek(device_fd, 0, libc::SEEK_SET);
    }

    crate::flash::write_zeros(device, erase_size, chunk_size)?;

    device
        .flush()
        .map_err(|e| crate::flash::write_failed_err(0, e))?;
    crate::flash::fsync_checked(device_fd, 0)?;

    // Rewind so the image write starts at offset 0.
    unsafe {
        libc::lseek(device_fd, 0, libc::SEEK_SET);
    }

    log_debug!(MODULE, "Quick erase complete");
    Ok(())
}

// Size via ioctl: SEEK_END is not usable on rdisk.
fn check_opened_device(device: &File, target: &FlashTarget) -> Result<DeviceGeometry, String> {
    let metadata = device
        .metadata()
        .map_err(|e| format!("Failed to stat device {}: {}", target.path(), e))?;
    if !metadata.file_type().is_char_device() {
        return Err(format!(
            "{TAG_INVALID_PATH} {:?} did not open as a raw device",
            target.path()
        ));
    }

    let fd = device.as_raw_fd();
    let mut block_size: u32 = 0;
    let mut block_count: u64 = 0;
    let ok = unsafe {
        libc::ioctl(fd, DKIOCGETBLOCKSIZE, &mut block_size as *mut u32) == 0
            && libc::ioctl(fd, DKIOCGETBLOCKCOUNT, &mut block_count as *mut u64) == 0
    };
    if !ok {
        return Err(format!(
            "Failed to read device size: {}",
            std::io::Error::last_os_error()
        ));
    }

    let size = block_count.saturating_mul(u64::from(block_size));
    if size != target.size() {
        return Err(device_changed_error(target.path(), target.size(), size));
    }
    Ok(DeviceGeometry {
        size,
        sector_size: u64::from(block_size),
    })
}

/// Flash an image to a block device on macOS
pub(crate) async fn flash_image(
    image_path: &Path,
    target: &FlashTarget,
    state: Arc<FlashState>,
    verify: bool,
    authorization: Option<SavedAuthorization>,
) -> Result<FlashResult, String> {
    reject_simulated(target.path())?;
    let device_path = target.path();
    state.reset_progress();

    // rdisk is the raw, unbuffered device, much faster to write than disk.
    let raw_device = raw_device_path(device_path);
    let authorization = authorization
        .ok_or_else(|| "No authorization saved - call request_authorization first".to_owned())?;

    unmount_device(device_path)?;

    // Give the unmount a moment to settle before writing.
    std::thread::sleep(std::time::Duration::from_millis(
        config::flash::UNMOUNT_DELAY_MS,
    ));

    // Opened after the unmount: a handle on the target's own filesystem would keep it busy and mounted.
    let (mut image_file, image_size) = open_image(image_path)?;

    state.total_bytes.store(image_size, Ordering::SeqCst);

    // Reuse the auth captured earlier, so no dialog appears now.
    log_debug!(MODULE, "Opening device with saved authorization");
    let mut device = open_device_with_saved_auth(&raw_device, &authorization)?;
    let device_fd = device.as_raw_fd();

    match check_opened_device(&device, target) {
        Ok(geometry) => {
            do_flash_work(
                &mut image_file,
                device_path,
                &mut device,
                device_fd,
                image_size,
                geometry,
                state,
                verify,
            )
            .await
        }
        Err(e) => {
            log_error!(MODULE, "Refusing to write {}: {}", device_path, e);
            Err(e)
        }
    }
}

#[cfg(debug_assertions)]
pub(crate) async fn flash_to_vdisk(
    image_path: &Path,
    label: &str,
    mut file: File,
    state: Arc<FlashState>,
    verify: bool,
) -> Result<FlashResult, String> {
    let metadata = file
        .metadata()
        .map_err(|e| format!("Failed to stat virtual disk {label}: {e}"))?;
    if !metadata.is_file() {
        return Err(format!(
            "{TAG_INVALID_PATH} {label:?} is not a regular file"
        ));
    }

    let (mut image_file, image_size) = open_image(image_path)?;
    // A write past EOF grows a regular file instead of failing, so the fit is checked up front.
    let padded = image_size.div_ceil(SECTOR_SIZE as u64) * SECTOR_SIZE as u64;
    let needed = padded.saturating_add(config::flash::QUICK_ERASE_SIZE as u64);
    crate::flash::check_capacity(needed, metadata.len())?;

    state.reset_progress();
    state.total_bytes.store(image_size, Ordering::SeqCst);
    let fd = file.as_raw_fd();
    log_info!(
        MODULE,
        "Writing {} to virtual disk {}",
        image_path.display(),
        label
    );
    let geometry = DeviceGeometry {
        size: metadata.len(),
        sector_size: SECTOR_SIZE as u64,
    };
    do_flash_work(
        &mut image_file,
        label,
        &mut file,
        fd,
        image_size,
        geometry,
        state,
        verify,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn do_flash_work(
    image_file: &mut File,
    device_path: &str,
    device: &mut File,
    device_fd: i32,
    image_size: u64,
    geometry: DeviceGeometry,
    state: Arc<FlashState>,
    verify: bool,
) -> Result<FlashResult, String> {
    crate::flash::check_capacity(image_size, geometry.size)?;
    state.ensure_not_cancelled()?;
    quick_erase(device, device_fd)?;

    let chunk_size = config::flash::CHUNK_SIZE;
    let mut buffer = vec![0u8; chunk_size];
    let mut written: u64 = 0;
    let mut image_reader = image_file.take(image_size);
    let mut image_stream = verify.then(|| ImageStream::new(image_size, geometry));

    let mut tracker = ProgressTracker::new(
        "Write",
        MODULE,
        image_size,
        config::logging::WRITE_LOG_INTERVAL_MB,
    );

    log_info!(
        MODULE,
        "Starting to write {} bytes ({:.2} GB)",
        image_size,
        bytes_to_gb(image_size)
    );

    loop {
        state.ensure_not_cancelled()?;

        let bytes_read = crate::flash::fill_chunk(&mut image_reader, &mut buffer)
            .map_err(|e| format!("Failed to read image: {}", e))?;

        if bytes_read == 0 {
            break;
        }

        // Raw device requires sector-aligned writes; only the chunk that hit EOF is padded.
        let at_eof = bytes_read < buffer.len();
        let bytes_to_write = if at_eof {
            let padded = crate::flash::padded_len(bytes_read, SECTOR_SIZE);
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

        if let Err(e) = device.write_all(&buffer[..bytes_to_write]) {
            log_error!(
                MODULE,
                "Write error at byte {}/{}: {}",
                written,
                image_size,
                e
            );
            return Err(crate::flash::write_failed_err(written, e));
        }

        if let Some(stream) = &mut image_stream {
            stream.update(&buffer[..bytes_read]);
        }
        // Count real image bytes, not the sector padding.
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

    tracker.finish();
    log_debug!(MODULE, "Syncing...");

    device
        .flush()
        .map_err(|e| crate::flash::write_failed_err(written, e))?;
    crate::flash::fsync_checked(device_fd, written)?;
    sync_device(device_path);

    let result = if let Some(stream) = image_stream {
        device
            .seek(SeekFrom::Start(0))
            .map_err(|e| crate::flash::verify::read_failed_err(0, e))?;
        // BufReader keeps the final raw-device read sector-aligned.
        let mut reader = BufReader::with_capacity(config::flash::CHUNK_SIZE, &*device);
        verify_data(stream.finish()?, &mut reader, &state)?.native_result()
    } else {
        FlashResult::default()
    };

    log_info!(MODULE, "Flash complete!");
    Ok(result)
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::flash::FlashState;
    use std::path::PathBuf;

    fn image(dir: &std::path::Path, len: usize) -> PathBuf {
        let path = dir.join("image.img");
        let data: Vec<u8> = (0..len).map(|i| (i % 253) as u8 + 1).collect();
        std::fs::write(&path, data).unwrap();
        path
    }

    fn vdisk(dir: &std::path::Path, len: u64) -> (PathBuf, File) {
        let path = dir.join("disk.vdisk.img");
        let file = File::create(&path).unwrap();
        file.set_len(len).unwrap();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        (path, file)
    }

    #[tokio::test]
    async fn writes_and_verifies_an_unaligned_image() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image_len = 3 * 1024 * 1024 + 300;
        let image = image(dir, image_len);
        let disk_len = 16 * 1024 * 1024;
        let (disk, file) = vdisk(dir, disk_len);
        let state = Arc::new(FlashState::new());

        flash_to_vdisk(&image, "test", file, state.clone(), true)
            .await
            .unwrap();

        let written = std::fs::read(&disk).unwrap();
        assert_eq!(written.len() as u64, disk_len, "the file must not grow");
        assert_eq!(&written[..image_len], &std::fs::read(&image).unwrap()[..]);
        assert!(written[image_len..image_len + 212].iter().all(|b| *b == 0));
        assert_eq!(
            state.verified_bytes.load(Ordering::SeqCst),
            image_len as u64
        );
    }

    #[tokio::test]
    async fn refuses_a_disk_without_room_for_image_and_erase() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image = image(dir, 1024 * 1024);
        let (disk, file) = vdisk(dir, 11 * 1024 * 1024 - 512);
        let err = flash_to_vdisk(&image, "test", file, Arc::new(FlashState::new()), false)
            .await
            .unwrap_err();
        assert!(err.starts_with("[DEVICE_TOO_SMALL:"), "{err}");
        assert_eq!(
            std::fs::metadata(&disk).unwrap().len(),
            11 * 1024 * 1024 - 512
        );
        assert!(std::fs::read(&disk).unwrap().iter().all(|b| *b == 0));
    }

    #[tokio::test]
    async fn a_cancel_before_the_write_leaves_the_disk_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image = image(dir, 1024 * 1024);
        let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
        let before: Vec<u8> = (0..16 * 1024 * 1024).map(|i| (i % 7) as u8 + 1).collect();
        std::fs::write(&disk, &before).unwrap();
        let state = Arc::new(FlashState::new());
        state.is_cancelled.store(true, Ordering::SeqCst);

        let err = flash_to_vdisk(&image, "test", file, state.clone(), false)
            .await
            .unwrap_err();

        assert_eq!(err, crate::flash::cancelled_err());
        assert!(state.is_cancelled.load(Ordering::SeqCst));
        assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
        assert!(
            std::fs::read(&disk).unwrap() == before,
            "nothing may be erased"
        );
    }

    #[tokio::test]
    async fn a_cancelled_flash_never_writes_once_the_next_one_starts() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image = image(dir, 1024 * 1024);
        let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
        let before: Vec<u8> = (0..16 * 1024 * 1024).map(|i| (i % 5) as u8 + 1).collect();
        std::fs::write(&disk, &before).unwrap();
        let sessions = Arc::new(crate::flash::FlashSessions::default());
        let old = sessions
            .register(Some("old".into()))
            .unwrap()
            .acquire()
            .await
            .unwrap();
        let state = old.state();
        sessions.cancel(Some("old".into())).unwrap();
        let next = sessions.register(Some("next".into())).unwrap();
        let next = tokio::spawn(next.acquire());
        assert!(!next.is_finished());

        let err = flash_to_vdisk(&image, "test", file, state.clone(), false)
            .await
            .unwrap_err();
        drop(old);
        let next = next.await.unwrap().unwrap();

        assert_eq!(err, crate::flash::cancelled_err());
        assert!(
            std::fs::read(&disk).unwrap() == before,
            "nothing may be erased"
        );
        assert!(next.state().ensure_not_cancelled().is_ok());
    }

    #[tokio::test]
    async fn refuses_anything_but_a_regular_file() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image = image(dir, 1024);
        let dir_handle = File::open(dir).unwrap();
        let err = flash_to_vdisk(
            &image,
            "directory",
            dir_handle,
            Arc::new(FlashState::new()),
            false,
        )
        .await
        .unwrap_err();
        assert!(err.starts_with(TAG_INVALID_PATH), "{err}");
    }

    fn sentinel(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 11) as u8 + 1).collect()
    }

    #[tokio::test]
    async fn an_empty_image_leaves_the_disk_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image = image(dir, 0);
        let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
        let before = sentinel(16 * 1024 * 1024);
        std::fs::write(&disk, &before).unwrap();
        let state = Arc::new(FlashState::new());

        let err = flash_to_vdisk(&image, "test", file, state.clone(), true)
            .await
            .unwrap_err();

        assert!(err.starts_with(crate::utils::TAG_IMAGE_INVALID), "{err}");
        assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
        assert!(
            std::fs::read(&disk).unwrap() == before,
            "nothing may be erased"
        );
    }

    #[tokio::test]
    async fn a_directory_as_image_leaves_the_disk_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image_dir = dir.join("image.img");
        std::fs::create_dir(&image_dir).unwrap();
        let (disk, file) = vdisk(dir, 16 * 1024 * 1024);
        let before = sentinel(16 * 1024 * 1024);
        std::fs::write(&disk, &before).unwrap();

        let err = flash_to_vdisk(&image_dir, "test", file, Arc::new(FlashState::new()), false)
            .await
            .unwrap_err();

        assert!(err.starts_with(crate::utils::TAG_IMAGE_INVALID), "{err}");
        assert!(
            std::fs::read(&disk).unwrap() == before,
            "nothing may be erased"
        );
    }

    #[tokio::test]
    async fn an_image_shorter_than_its_length_fails_the_write() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let image_len = 1024 * 1024;
        let image = image(dir, image_len);
        let (_disk, mut file) = vdisk(dir, 16 * 1024 * 1024);
        let fd = file.as_raw_fd();
        let mut image_file = File::open(&image).unwrap();
        let claimed = image_len as u64 + 4096;

        let err = do_flash_work(
            &mut image_file,
            "test",
            &mut file,
            fd,
            claimed,
            DeviceGeometry {
                size: 16 * 1024 * 1024,
                sector_size: 512,
            },
            Arc::new(FlashState::new()),
            false,
        )
        .await
        .unwrap_err();

        assert_eq!(
            err,
            crate::flash::image_length_changed_err(image_len as u64, claimed)
        );
    }

    fn gpt_image(dir: &std::path::Path) -> (PathBuf, Vec<u8>) {
        use crate::flash::gpt::test_support::{build_image, Layout};
        let data = build_image(&Layout::uefi(16384));
        let path = dir.join("uefi.img");
        std::fs::write(&path, &data).unwrap();
        (path, data)
    }

    #[tokio::test]
    async fn native_fallback_never_moves_the_gpt_even_when_verification_passes() {
        for verify in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            let (image, data) = gpt_image(dir);
            let disk_len: u64 = 32 * 1024 * 1024;
            let (disk, file) = vdisk(dir, disk_len);
            let state = Arc::new(FlashState::new());
            let result = flash_to_vdisk(&image, "test", file, state.clone(), verify)
                .await
                .unwrap();
            assert_eq!(
                result.warning,
                verify.then_some(crate::flash::FlashWarning::GptRelocateSkipped)
            );
            assert!(!state.is_finalizing.load(Ordering::SeqCst));
            let written = std::fs::read(&disk).unwrap();
            assert_eq!(written.len() as u64, disk_len);
            assert_eq!(&written[..data.len()], data.as_slice());
            assert!(written[data.len()..].iter().all(|b| *b == 0));
        }
    }

    #[tokio::test]
    async fn a_failed_write_never_moves_the_gpt() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let (image, data) = gpt_image(dir);
        let (disk, mut file) = vdisk(dir, 32 * 1024 * 1024);
        let fd = file.as_raw_fd();
        let mut image_file = File::open(&image).unwrap();
        let err = do_flash_work(
            &mut image_file,
            "test",
            &mut file,
            fd,
            data.len() as u64 + 512,
            DeviceGeometry {
                size: 32 * 1024 * 1024,
                sector_size: 512,
            },
            Arc::new(FlashState::new()),
            true,
        )
        .await
        .unwrap_err();
        assert!(err.starts_with(crate::utils::TAG_IMAGE_INVALID), "{err}");
        let written = std::fs::read(&disk).unwrap();
        assert_eq!(&written[512..1024], &data[512..1024], "primary untouched");
    }
}
