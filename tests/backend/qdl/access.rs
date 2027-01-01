// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use std::os::unix::fs::{symlink, PermissionsExt};

use super::*;

#[test]
fn the_node_of_a_board_has_three_digits_for_bus_and_address() {
    assert_eq!(node_path(3, 17), Path::new("/dev/bus/usb/003/017"));
}

#[test]
fn a_board_unplugged_meanwhile_is_not_a_missing_permission() {
    let folder = tempfile::tempdir().unwrap();
    assert!(!is_refused(&folder.path().join("gone")));
}

#[test]
fn a_node_without_write_access_is_refused() {
    // SAFETY: geteuid only reads. Root opens everything, so there is nothing to see as root.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let node = tempfile::NamedTempFile::new().unwrap();
    assert!(!is_refused(node.path()));
    std::fs::set_permissions(node.path(), std::fs::Permissions::from_mode(0o444)).unwrap();
    assert!(is_refused(node.path()));
}

#[test]
fn installing_the_rule_is_offered_only_when_it_can_help() {
    let folder = tempfile::tempdir().unwrap();
    let own = folder.path().join("own.rules");
    let packaged = folder.path().join("packaged.rules");
    let is_settled = || is_rule_settled(&own, &[packaged.as_path()]);

    assert!(!is_settled(), "no rule at all");
    std::fs::write(&own, format!("{} an older text", cfg::RULE_MARKER)).unwrap();
    assert!(!is_settled(), "an older rule of ours");
    std::fs::write(&own, RULE).unwrap();
    assert!(is_settled(), "the rule of today");
    std::fs::write(&own, "# mine").unwrap();
    assert!(is_settled(), "a file written by somebody else");
    std::fs::remove_file(&own).unwrap();
    symlink("/dev/null", &own).unwrap();
    assert!(is_settled(), "the rule switched off by an administrator");
    std::fs::remove_file(&own).unwrap();
    std::fs::write(&packaged, RULE).unwrap();
    assert!(is_settled(), "the rule of the package");
}

#[test]
fn a_refused_password_is_a_no_and_everything_else_an_error() {
    assert_eq!(read_outcome(Some(0), ""), Ok(true));
    for (code, meaning) in [(21, "wrong password"), (23, "window closed")] {
        assert_eq!(read_outcome(Some(code), ""), Ok(false), "{meaning}");
    }
    for (code, meaning) in [
        (Some(22), "no password window"),
        (Some(147), "no polkit"),
        (Some(1), "systemd refused"),
        (Some(3), "somebody else's file"),
        (None, "killed"),
    ] {
        let error = read_outcome(code, "").unwrap_err();
        assert_eq!(error.code(), ErrorCode::QdlPermissionDenied, "{meaning}");
    }
}

#[test]
fn the_script_and_the_rule_agree_with_the_names_the_app_looks_for() {
    assert!(RULE.starts_with(cfg::RULE_MARKER));
    assert!(SCRIPT.contains(&format!("marker='{}'", cfg::RULE_MARKER)));
    let (folder, name) = cfg::OWN_RULE.rsplit_once('/').unwrap();
    assert!(SCRIPT.contains(&format!("folder={folder}\nfile=$folder/{name}\n")));
    assert!(cfg::PACKAGED_RULES.iter().all(|path| path.ends_with(name)));
}

#[test]
fn systemd_hands_the_script_over_with_its_variables_untouched() {
    assert_eq!(
        for_systemd("[ \"$rule\" ] && $(x)"),
        "[ \"$$rule\" ] && $$(x)"
    );
}
