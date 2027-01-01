// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn test_strip_compression_ext() {
    assert_eq!(strip_compression_ext("image.img.xz"), "image.img");
    assert_eq!(strip_compression_ext("image.img.gz"), "image.img");
    assert_eq!(strip_compression_ext("image.img.bz2"), "image.img");
    assert_eq!(strip_compression_ext("image.img.zst"), "image.img");
    assert_eq!(strip_compression_ext("image.img"), "image.img");
    assert_eq!(strip_compression_ext("no-extension"), "no-extension");
}

#[test]
fn path_in_cache_is_canonical_and_contained() {
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    std::fs::create_dir_all(cache.join("sub")).unwrap();
    let inside = validate_path_in_cache(&cache.join("sub/../sub"), &cache).unwrap();
    assert_eq!(inside, cache.canonicalize().unwrap().join("sub"));
    assert!(validate_path_in_cache(&cache.join(".."), &cache).is_err());
    assert!(validate_path_in_cache(&cache.join("missing"), &cache).is_err());
}

#[cfg(unix)]
#[test]
fn path_in_cache_refuses_a_symlink_out() {
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, cache.join("link")).unwrap();
    assert!(validate_path_in_cache(&cache.join("link"), &cache).is_err());
}

#[test]
fn sweep_dir_removes_only_what_the_predicate_accepts() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("work");
    std::fs::create_dir_all(dir.join("nested").join("deep")).unwrap();
    std::fs::write(dir.join("nested").join("deep").join("f"), b"x").unwrap();
    std::fs::write(dir.join("stale.img"), b"x").unwrap();
    std::fs::write(dir.join("keep.img"), b"x").unwrap();
    let outside = root.path().join("stale.img");
    std::fs::write(&outside, b"x").unwrap();

    let removed = sweep_dir("test", &dir, |name, _| name != "keep.img");
    assert_eq!(removed, 2);
    assert!(!dir.join("stale.img").exists());
    assert!(!dir.join("nested").exists());
    assert!(dir.join("keep.img").exists());
    assert!(outside.exists(), "nothing outside the dir");
    assert_eq!(
        sweep_dir("test", &root.path().join("missing"), |_, _| true),
        0
    );
}

#[cfg(unix)]
#[test]
fn sweep_dir_removes_a_link_but_not_its_target() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("work");
    let target = root.path().join("target");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("f"), b"x").unwrap();
    std::os::unix::fs::symlink(&target, dir.join("link")).unwrap();

    assert_eq!(sweep_dir("test", &dir, |_, _| true), 1);
    assert!(!dir.join("link").exists());
    assert!(target.join("f").exists());
}

#[test]
fn leftover_without_a_pid_goes_only_once_old() {
    let now = std::time::SystemTime::now();
    let old = now - std::time::Duration::from_secs(crate::config::cache::STALE_TEMP_SECS + 1);
    assert!(!leftover_is_stale("qdl-extract", Some(now)));
    assert!(leftover_is_stale("qdl-extract", Some(old)));
    assert!(leftover_is_stale("qdl-extract", None));
}

#[test]
fn what_a_process_left_goes_once_it_ends_whatever_its_age() {
    let now = Some(std::time::SystemTime::now());
    let old = Some(std::time::SystemTime::UNIX_EPOCH);
    let ours = format!("{}.1.img", std::process::id());
    assert!(!leftover_is_stale(&ours, old), "this process is running");

    // The test program itself, told to wait on its input.
    let mut other = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "utils::path::tests::waits_for_its_input",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let theirs = format!("{}.1.img", other.id());
    assert!(!leftover_is_stale(&theirs, old), "that process is running");

    drop(other.stdin.take());
    other.wait().unwrap();
    // `other` still holds the process open here: on Windows it can be found, and has ended.
    assert!(leftover_is_stale(&theirs, now), "that process has ended");
    drop(other);
    assert!(leftover_is_stale(&theirs, now), "nobody knows it any more");
    assert!(leftover_is_stale(&format!("{}.1.img", i32::MAX), now));
}

#[test]
#[ignore = "started by what_a_process_left_goes_once_it_ends_whatever_its_age"]
fn waits_for_its_input() {
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).unwrap();
}

#[test]
fn a_recent_qdl_extraction_survives_the_startup_sweep() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("qdl-temp");
    let live = dir.join("qdl-extract");
    let crashed = dir.join("leftover");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::create_dir_all(&crashed).unwrap();
    crate::utils::test_files::set_modified(&crashed, std::time::SystemTime::UNIX_EPOCH);

    let removed = sweep_dir("test", &dir, |name, meta| {
        leftover_is_stale(name, meta.modified().ok())
    });
    assert_eq!(removed, 1);
    assert!(live.exists(), "another instance may be flashing from it");
    assert!(!crashed.exists());
}

#[test]
fn file_name_accepts_a_plain_name() {
    assert_eq!(validate_file_name("x.img.xz"), Ok("x.img.xz"));
    assert_eq!(
        validate_file_name("Armbian_25.8.1_Rock-5b_noble_vendor_6.1.115.img.xz"),
        Ok("Armbian_25.8.1_Rock-5b_noble_vendor_6.1.115.img.xz")
    );
    assert_eq!(validate_file_name("x..img.xz"), Ok("x..img.xz"));
    assert_eq!(validate_file_name("console.img"), Ok("console.img"));
    assert_eq!(validate_file_name("com10.img"), Ok("com10.img"));
    assert_eq!(validate_file_name("x.con.img"), Ok("x.con.img"));
    // No percent-decoding: an encoded backslash stays literal text.
    assert_eq!(validate_file_name("x%5C..img.xz"), Ok("x%5C..img.xz"));
}

#[test]
fn file_name_refuses_anything_that_could_leave_the_dir() {
    let too_long = "a".repeat(crate::config::images::MAX_FILE_NAME_LEN + 1);
    for bad in [
        "",
        ".",
        "..",
        "..\\..\\x.img.xz",
        "C:\\x.img.xz",
        "C:x.img.xz",
        "\\\\server\\share\\x.img.xz",
        "a/b",
        "/x.img.xz",
        "../x.img.xz",
        "x\0.img.xz",
        "x.img.",
        "x.img ",
        "CON",
        "CON.img",
        "nul.img.xz",
        "com1.img",
        "Lpt9.img",
        "aux .img",
        "COM\u{b9}.img",
        too_long.as_str(),
    ] {
        let err = validate_file_name(bad).unwrap_err();
        assert_eq!(err.code(), ErrorCode::InvalidFileName, "{bad:?}: {err}");
    }
    let longest = "a".repeat(crate::config::images::MAX_FILE_NAME_LEN);
    assert!(validate_file_name(&longest).is_ok());
}

fn refused(r: Result<u64, AppError>) -> String {
    let err = r.unwrap_err();
    assert_eq!(err.code(), ErrorCode::ImageInvalid, "{err}");
    err.to_string()
}

#[test]
fn a_regular_image_gives_its_length() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.img");
    std::fs::write(&file, [0u8; 300]).unwrap();
    assert_eq!(check_image(&file), Ok(300));
}

#[test]
fn an_empty_image_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.img");
    std::fs::write(&file, b"").unwrap();
    assert!(refused(check_image(&file)).contains("is empty (0 bytes)"));
    assert!(file.exists(), "the check never deletes");
}

#[test]
fn a_directory_image_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    assert!(refused(check_image(dir.path())).contains("is a directory"));
}

#[test]
fn a_missing_image_says_so_and_only_the_download_does_not() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["missing.img", "gone/a.img"] {
        let path = dir.path().join(name);
        for error in [check_image(&path), check_raw_image(&path)] {
            assert_eq!(error.unwrap_err().code(), ErrorCode::ImageMissing, "{name}");
        }
        // The file of a download is not one that somebody chose.
        let output = discard_if_empty(&path).unwrap_err();
        assert_eq!(output.code(), ErrorCode::Unknown, "{output}");
    }
}

#[test]
fn an_archive_is_never_written_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let raw = dir.path().join("a.img");
    let archive = dir.path().join("a.img.xz");
    std::fs::write(&raw, [0u8; 300]).unwrap();
    std::fs::write(&archive, [0u8; 300]).unwrap();
    assert_eq!(check_raw_image(&raw), Ok(300));
    assert!(refused(check_raw_image(&archive)).contains("is still compressed"));
}

#[cfg(unix)]
#[test]
fn a_symlink_is_judged_by_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let full = dir.path().join("full.img");
    let empty = dir.path().join("empty.img");
    std::fs::write(&full, [1u8; 512]).unwrap();
    std::fs::write(&empty, b"").unwrap();
    std::os::unix::fs::symlink(&full, dir.path().join("to-full")).unwrap();
    std::os::unix::fs::symlink(&empty, dir.path().join("to-empty")).unwrap();
    assert_eq!(check_image(&dir.path().join("to-full")), Ok(512));
    refused(check_image(&dir.path().join("to-empty")));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_fifo_is_refused_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("pipe.img");
    let c_path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(check_image(&fifo));
    });
    let result = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the check must not block on a FIFO");
    assert!(refused(result).contains("is a FIFO"));
}

#[test]
fn discard_removes_only_an_empty_regular_file() {
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("empty.img");
    let full = dir.path().join("full.img");
    std::fs::write(&empty, b"").unwrap();
    std::fs::write(&full, [1u8; 4]).unwrap();
    refused(discard_if_empty(&empty));
    assert!(!empty.exists());
    assert_eq!(discard_if_empty(&full), Ok(4));
    assert!(full.exists());
    refused(discard_if_empty(dir.path()));
    assert!(dir.path().exists());
}
