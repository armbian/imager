// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::web_address;

#[test]
fn web_pages_are_opened() {
    for url in [
        "https://www.armbian.com/donate",
        "http://tomato.cat/",
        "HTTPS://docs.armbian.com/",
        "https://github.com/armbian/imager/releases?q=1&expanded=true",
    ] {
        assert!(web_address(url).is_ok(), "{url}");
    }
}

#[test]
fn anything_else_is_refused() {
    for url in [
        "",
        "about:blank",
        "superkali.me",
        "calc.exe",
        "C:\\Windows\\System32\\calc.exe",
        "\\\\server\\share\\setup.exe",
        "file:///Applications/Calculator.app",
        "ms-settings:",
        "javascript:alert(1)",
        "-a Calculator",
        "https://",
    ] {
        assert!(web_address(url).is_err(), "{url}");
    }
}

#[test]
fn quotes_and_line_breaks_do_not_reach_the_system() {
    let opened = web_address("https://armbian.com/\"\n x").unwrap();
    assert_eq!(opened, "https://armbian.com/%22%20x");
}
