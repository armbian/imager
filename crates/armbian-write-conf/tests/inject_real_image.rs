//! Opt-in tests against a regular raw image at ARMBIAN_TEST_IMAGE. Writes target temporary copies.

mod common;

use std::env;
use std::path::PathBuf;

use armbian_write_conf::{
    read_rootfs_file_capped, write_entries_into_image, write_file_into_image, Entry,
};

const DEST: &str = "/root/.not_logged_in_yet";
const CONTENT: &[u8] = b"PRESET_NET_CHANGE_DEFAULTS=\"1\"\n";

#[test]
#[ignore = "requires ARMBIAN_TEST_IMAGE pointing to an existing regular raw image"]
fn inject_into_real_image() {
    let src = input_image();
    let temp_dir = tempfile::tempdir().unwrap();
    let tmp = temp_dir.path().join("preset.img");
    std::fs::copy(src, &tmp).expect("copy raw image into temporary directory");

    let report = write_file_into_image(&tmp, DEST, CONTENT)
        .unwrap_or_else(|e| panic!("write_file_into_image failed: {e}"));

    eprintln!(
        "scheme={} offset={} len={} dest={} bytes={} validated={}",
        report.scheme,
        report.partition_offset,
        report.partition_len,
        report.dest_path,
        report.bytes_written,
        report.validated
    );

    assert_eq!(report.bytes_written, CONTENT.len(), "byte count mismatch");
    assert!(report.validated, "report.validated must be true");

    // The full file sweep the library no longer runs, kept here as a slow oracle.
    let sweep = common::full_sweep(&tmp, report.partition_offset);
    eprintln!(
        "sweep: {} regular files, {} unreadable by ext4-view",
        sweep.files, sweep.unreadable
    );
    assert!(sweep.files > 0);
    assert_eq!(
        common::read_back(&tmp, report.partition_offset, DEST),
        CONTENT
    );
    common::assert_e2fsck_clean(&tmp, report.partition_offset);
}

const KEYS: &[u8] =
    b"ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIDgv2rp6WIB7aAlusRYNNcc8UkSS4fZFJbEjajT7nI/n test\n";
const USERS_CAP: u64 = 1024 * 1024;

#[test]
#[ignore = "requires ARMBIAN_TEST_IMAGE pointing to an existing regular raw image"]
fn production_entries_into_real_image() {
    let src = input_image();
    let passwd = read_rootfs_file_capped(&src, "/etc/passwd", USERS_CAP).unwrap();
    assert!(passwd.starts_with(b"root:"));
    read_rootfs_file_capped(&src, "/etc/group", USERS_CAP).unwrap();

    let temp_dir = tempfile::tempdir().unwrap();
    let tmp = temp_dir.path().join("entries.img");
    std::fs::copy(src, &tmp).expect("copy raw image into temporary directory");
    let entries = [
        Entry::dir("/root/.ssh", 0o700, 0, 0),
        Entry::file("/root/.ssh/authorized_keys", KEYS, 0o600, 0, 0),
        Entry::file("/root/.imager-user-authorized-keys", KEYS, 0o600, 0, 0),
        Entry::file(DEST, CONTENT, 0o600, 0, 0),
    ];
    let report = write_entries_into_image(&tmp, &entries)
        .unwrap_or_else(|e| panic!("write_entries_into_image failed: {e}"));
    eprintln!(
        "scheme={} offset={} entries={} validated={}",
        report.scheme, report.partition_offset, report.entries, report.validated
    );
    assert!(report.validated);
    assert_eq!(
        common::read_back(&tmp, report.partition_offset, "/root/.ssh/authorized_keys"),
        KEYS
    );
    common::assert_e2fsck_clean(&tmp, report.partition_offset);
}

fn input_image() -> PathBuf {
    let path = PathBuf::from(env::var_os("ARMBIAN_TEST_IMAGE").expect("set ARMBIAN_TEST_IMAGE"));
    assert!(
        path.symlink_metadata().expect("input must exist").is_file(),
        "input must be a plain regular file"
    );
    path
}
