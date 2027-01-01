// SPDX-License-Identifier: MIT
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;

#[test]
fn paths_must_be_absolute_and_plain() {
    assert_eq!(components("/root/.ssh").unwrap(), vec!["root", ".ssh"]);
    for bad in [
        "",
        "/",
        "root",
        "/root/",
        "//root",
        "/root/../etc",
        "/./root",
        "/a\0b",
    ] {
        assert!(components(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_list_refuses_duplicates_and_type_bits() {
    let dup = [Entry::dir("/a", 0o700, 0, 0), Entry::dir("/a", 0o700, 0, 0)];
    assert!(check_list(&dup).is_err());
    let typed = [Entry::file("/a", b"x", 0o100600, 0, 0)];
    assert!(check_list(&typed).is_err());
    assert!(check_list(&[Entry::file("/a", b"x", 0o600, 0, 0)]).is_ok());
}

#[test]
fn debug_never_shows_content() {
    let shown = format!("{:?}", Entry::file("/p", b"SECRET", 0o600, 0, 0));
    assert!(!shown.contains("SECRET"), "{shown}");
    assert!(shown.contains("file_len: 6"), "{shown}");
}
