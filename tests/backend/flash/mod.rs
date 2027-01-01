// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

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
    assert_eq!(
        reject_simulated("devsim://x").unwrap_err().code(),
        ErrorCode::DeviceInvalidPath
    );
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
        state.ensure_not_cancelled().unwrap_err().to_string(),
        "[CANCELLED] Flash cancelled"
    );
}

fn spawn_session(
    state: &Arc<FlashState>,
    wait: Duration,
) -> tokio::task::JoinHandle<Result<FlashSession, SessionRefusal>> {
    let state = state.clone();
    tokio::spawn(async move { state.begin_session_within(wait).await })
}

#[tokio::test]
async fn a_cancel_survives_a_new_flash_starting() {
    let state = Arc::new(FlashState::new());
    let old = state.begin_session().await.unwrap();
    state.cancel();
    let new = spawn_session(&state, Duration::from_secs(5));
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert!(state.ensure_not_cancelled().is_err(), "old flash must stop");
    assert!(!new.is_finished(), "new flash waits for the old one");
    drop(old);
    let new = new.await.unwrap().unwrap();
    assert!(state.ensure_not_cancelled().is_ok());
    assert!(new.generation() > 0);
}

#[tokio::test]
async fn a_cancel_while_waiting_stops_the_waiting_flash() {
    let state = Arc::new(FlashState::new());
    let old = state.begin_session().await.unwrap();
    let new = spawn_session(&state, Duration::from_secs(5));
    tokio::time::sleep(Duration::from_millis(200)).await;
    state.cancel();

    assert!(matches!(
        new.await.unwrap().err(),
        Some(SessionRefusal::Cancelled(_))
    ));
    assert!(state.ensure_not_cancelled().is_err());
    drop(old);
    assert!(state.begin_session().await.is_ok());
    assert!(state.ensure_not_cancelled().is_ok());
}

#[tokio::test]
async fn the_numbers_change_owner_only_when_the_next_flash_has_its_turn() {
    let state = Arc::new(FlashState::new());
    let old = state.begin_session().await.unwrap();
    state.written_bytes.store(42, Ordering::SeqCst);
    let new = spawn_session(&state, Duration::from_secs(5));
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(state.session_generation(), old.generation());
    drop(old);
    let new = new.await.unwrap().unwrap();
    assert_eq!(state.session_generation(), new.generation());
    assert_eq!(state.written_bytes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_refused_flash_never_owns_the_numbers() {
    let state = Arc::new(FlashState::new());
    let old = state.begin_session().await.unwrap();
    let refusal = spawn_session(&state, Duration::from_millis(200))
        .await
        .unwrap();
    assert!(matches!(refusal.err(), Some(SessionRefusal::Busy(_))));
    assert_eq!(state.session_generation(), old.generation());
}

#[tokio::test]
async fn a_stuck_flash_refuses_the_next_one() {
    let state = Arc::new(FlashState::new());
    let _old = state.begin_session().await.unwrap();
    let new = spawn_session(&state, Duration::from_millis(300));
    let refusal = new.await.unwrap().err().unwrap();
    assert!(matches!(refusal, SessionRefusal::Busy(_)));
    assert_eq!(refusal.error().code(), ErrorCode::FlashBusy);
}

#[test]
fn a_cancel_covers_a_flash_that_only_took_its_number() {
    let state = FlashState::new();
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    state.cancel();
    assert!(state.cancelled_generation.load(Ordering::SeqCst) >= generation);
}

#[test]
fn only_an_authorization_older_than_the_flash_is_discarded() {
    assert!(saved_before(4, 5));
    assert!(!saved_before(5, 5));
    assert!(!saved_before(6, 5));
}

#[test]
fn capacity_allows_exact_fit() {
    assert!(check_capacity(1024, 1024).is_ok());
}

#[test]
fn capacity_refuses_an_empty_image_as_an_image_error() {
    for device_size in [1024, 0] {
        let err = check_capacity(0, device_size).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ImageInvalid, "{err}");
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
        assert_eq!(err.code(), ErrorCode::ImageInvalid, "{err}");
    }
}

#[test]
fn a_writer_never_opens_an_image_still_compressed() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.img.xz", "A.IMG.ZST"] {
        let path = dir.path().join(name);
        std::fs::write(&path, [1u8; 700]).unwrap();
        let err = open_image(&path).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ImageInvalid, "{name}: {err}");
    }
}

#[test]
fn capacity_refuses_one_byte_over() {
    let err = check_capacity(1025, 1024).unwrap_err();
    assert!(err.to_string().starts_with("[DEVICE_TOO_SMALL:1025:1024]"));
}

#[test]
fn a_refused_lock_stops_only_a_write_into_a_file_system() {
    const START: u64 = 1024 * 1024;
    for (has_file_system, start, write_len, stops) in [
        (true, Some(START), START + 1, true),
        (true, Some(0), 1, true),
        (true, Some(START), START, false),
        (false, Some(START), START + 1, false),
        (true, None, 1, true),
    ] {
        assert_eq!(
            refused_lock_stops_write(has_file_system, start, write_len),
            stops,
            "{has_file_system} {start:?} {write_len}"
        );
    }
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
fn capacity_refuses_unknown_device_size() {
    assert!(check_capacity(1, 0)
        .unwrap_err()
        .to_string()
        .starts_with("[DEVICE_TOO_SMALL:1:0]"));
}

#[test]
fn a_failed_write_and_a_failed_read_of_the_image_have_their_own_tags() {
    let gone = || io::Error::other("gone");
    assert_eq!(
        write_failed_err(1_048_576, gone()).to_string(),
        "[WRITE_FAILED:1048576] gone"
    );
    assert_eq!(
        image_read_err(gone()).to_string(),
        "[IMAGE_READ_FAILED] Failed to read image: gone"
    );
}

#[test]
fn an_image_that_is_gone_when_it_is_opened_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let error = open_image(&dir.path().join("a.img")).unwrap_err();
    assert_eq!(error.code(), ErrorCode::ImageMissing, "{error}");
}

#[test]
fn the_first_write_on_linux_tells_a_read_only_disk_from_its_end() {
    for (errno, code) in [
        (Some(1), ErrorCode::DeviceNotWritable),
        (Some(28), ErrorCode::WriteFailed { offset: 4096 }),
        (Some(5), ErrorCode::DeviceNotWritable),
        (Some(6), ErrorCode::DeviceNotWritable),
        (Some(30), ErrorCode::DeviceNotWritable),
        (None, ErrorCode::DeviceNotWritable),
    ] {
        assert_eq!(linux_first_write_code(errno, 4096), code, "{errno:?}");
    }
    assert_eq!(
        linux_first_write_code(Some(1), 0),
        ErrorCode::DeviceReadOnly
    );
}

#[test]
fn windows_calls_a_disk_in_use_only_for_the_two_codes_that_say_it() {
    for (error, code) in [
        (32, ErrorCode::DeviceInUse),
        (33, ErrorCode::DeviceInUse),
        (5, ErrorCode::DeviceOpenFailed),
        (2, ErrorCode::DeviceOpenFailed),
        (19, ErrorCode::DeviceOpenFailed),
        (0, ErrorCode::DeviceOpenFailed),
    ] {
        assert_eq!(windows_open_code(error), code, "{error}");
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_first_write_that_fails_does_not_say_that_the_image_was_being_written() {
    struct Broken {
        room: usize,
        errno: i32,
    }
    impl io::Write for Broken {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(io::Error::from_raw_os_error(self.errno));
            }
            let taken = buf.len().min(self.room);
            self.room -= taken;
            Ok(taken)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let on_linux = cfg!(target_os = "linux");
    for (errno, linux) in [
        (1, "[DEVICE_NOT_WRITABLE]"),
        (28, "[WRITE_FAILED:1024]"),
        (5, "[DEVICE_NOT_WRITABLE]"),
    ] {
        let mut disk = Broken { room: 1024, errno };
        let error = write_zeros(&mut disk, 4096, 512).unwrap_err().to_string();
        let tag = if on_linux {
            linux
        } else {
            "[DEVICE_NOT_WRITABLE]"
        };
        assert!(
            error.starts_with(&format!("{tag} First write failed at byte 1024: ")),
            "{errno}: {error}"
        );
    }
}
