// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use std::io::Write;

fn names_in(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| entries.count())
}

#[test]
fn a_copy_holds_the_same_bytes_and_goes_alone() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, [7u8; 5000]).unwrap();
    let work = dir.path().join("work");

    let copy = WorkingCopy::of(&source, &work).unwrap();
    assert_eq!(std::fs::read(copy.path()).unwrap(), [7u8; 5000]);
    std::fs::write(copy.path(), b"changed").unwrap();
    drop(copy);

    assert_eq!(std::fs::read(&source).unwrap(), [7u8; 5000]);
    assert_eq!(names_in(&work), 0);
}

#[test]
fn every_copy_is_a_new_file_that_names_its_process() {
    let dir = tempfile::tempdir().unwrap();
    let (first, mut file) = WorkingCopy::create(dir.path()).unwrap();
    file.write_all(b"in use").unwrap();
    let (second, _) = WorkingCopy::create(dir.path()).unwrap();

    assert_ne!(first.path(), second.path());
    for copy in [&first, &second] {
        let name = copy.path().file_name().unwrap().to_str().unwrap();
        assert!(
            name.starts_with(&format!("{}.", std::process::id())),
            "{name}"
        );
    }
    drop(second);
    assert_eq!(std::fs::read(first.path()).unwrap(), b"in use");
}

#[test]
fn a_copy_is_never_built_around_a_file_already_there() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    let taken = dir.path().join("mine.img");
    std::fs::write(&source, b"image").unwrap();
    std::fs::write(&taken, b"mine").unwrap();

    let error = WorkingCopy::create_at(taken.clone()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    #[cfg(target_os = "macos")]
    {
        let error = WorkingCopy::clone_at(taken.clone(), &source).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    }

    assert_eq!(std::fs::read(&taken).unwrap(), b"mine");
}

#[cfg(unix)]
#[test]
fn only_the_owner_reads_a_copy_even_of_an_open_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, b"image").unwrap();
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o644)).unwrap();
    let work = dir.path().join("work");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;

    let (empty, _file) = WorkingCopy::create(&work).unwrap();
    let copy = WorkingCopy::of(&source, &work).unwrap();

    assert_eq!(mode(empty.path()), 0o600, "before anything is written");
    assert_eq!(mode(copy.path()), 0o600);
    assert_eq!(mode(&work), 0o700);
    assert_eq!(mode(&source), 0o644, "the source keeps its own mode");
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, b"image").unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let link = dir.path().join("work");
    std::os::unix::fs::symlink(&elsewhere, &link).unwrap();

    assert!(WorkingCopy::create(&link).is_err());
    assert!(WorkingCopy::of(&source, &link).is_err());
    assert_eq!(names_in(&elsewhere), 0);
}

#[cfg(unix)]
#[test]
fn the_startup_sweep_removes_only_stale_copies_in_its_dir() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(work.join("nested")).unwrap();
    let ours = work.join(format!("{}.1.img", std::process::id()));
    let dead = work.join(format!("{}.1.img", i32::MAX));
    // The parent of this process is alive: the same as a dead owner whose number was given again.
    let reused = work.join(format!("{}.1.img", std::os::unix::process::parent_id()));
    let in_use = work.join(format!("{}.2.img", std::os::unix::process::parent_id()));
    let junk = work.join("leftover.img");
    let fresh = work.join("fresh.img");
    let nested = work.join("nested").join("1.1.img");
    let outside = dir.path().join("1.1.img");
    for path in [
        &ours, &dead, &reused, &in_use, &junk, &fresh, &nested, &outside,
    ] {
        std::fs::write(path, b"PRESET_USER_PASSWORD=x").unwrap();
    }
    for old in [&junk, &reused] {
        crate::utils::test_files::set_modified(old, std::time::SystemTime::UNIX_EPOCH);
    }

    assert_eq!(sweep_stale_working_copies(&work), 3);

    assert!(ours.exists(), "a copy of this process is in use");
    assert!(!dead.exists(), "the process that made it is gone");
    assert!(!junk.exists());
    assert!(!reused.exists(), "too old to belong to the running process");
    assert!(in_use.exists(), "another open copy of the app is using it");
    assert!(fresh.exists(), "no owner pid and still recent");
    assert!(
        nested.exists() && outside.exists(),
        "nothing outside the dir itself"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_locked_image_gives_a_copy_that_can_be_changed_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, b"image").unwrap();
    let lock = |flag: &str| {
        let done = std::process::Command::new("/usr/bin/chflags")
            .arg(flag)
            .arg(&source)
            .status();
        assert!(done.unwrap().success());
    };
    let work = dir.path().join("work");

    lock("uchg");
    let copy = WorkingCopy::of(&source, &work);
    lock("nouchg");

    let copy = copy.unwrap();
    std::fs::write(copy.path(), b"changed").unwrap();
    drop(copy);
    assert_eq!(names_in(&work), 0);
}
