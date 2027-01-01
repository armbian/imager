// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::test_files::set_modified;
use std::time::{Duration, SystemTime};

fn write_log(dir: &Path, name: &str, body: &str, age_secs: u64) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    let mtime = SystemTime::now() - Duration::from_secs(age_secs);
    set_modified(&path, mtime);
    path
}

#[test]
fn collects_current_log_and_the_two_newest_previous_ones() {
    let dir = tempfile::tempdir().unwrap();
    let current = write_log(dir.path(), "current.log", "CURRENT\n", 0);
    write_log(dir.path(), "prev1.log", "PREV1\n", 10);
    write_log(dir.path(), "prev2.log", "PREV2\n", 20);
    write_log(dir.path(), "prev3.log", "PREV3\n", 30);
    write_log(dir.path(), "notes.txt", "NOTES\n", 5);

    let content = collect_logs_from(dir.path(), Some(current)).unwrap();

    assert!(content.contains("Armbian Imager Log Upload"));
    assert_eq!(content.matches("CURRENT").count(), 1);
    assert!(content.contains("PREV1") && content.contains("PREV2"));
    assert!(!content.contains("PREV3"));
    assert!(!content.contains("NOTES"));
}

#[test]
fn missing_log_dir_still_yields_the_header() {
    let dir = tempfile::tempdir().unwrap();
    let content = collect_logs_from(&dir.path().join("missing"), None).unwrap();
    assert!(content.contains("No current log file available."));
}

#[test]
fn a_log_folder_that_cannot_be_read_stops_the_upload_with_its_code() {
    let dir = tempfile::tempdir().unwrap();
    let not_a_dir = write_log(dir.path(), "logs", "x", 0);
    let error = collect_logs_from(&not_a_dir, None).unwrap_err();
    assert_eq!(error.code(), ErrorCode::LogsUploadFailed, "{error}");
}
