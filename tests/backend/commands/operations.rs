// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::allow_system_from;
use serde_json::{json, Value};

fn setting(value: Option<Value>) -> Result<Option<Value>, String> {
    Ok(value)
}

#[test]
fn allow_system_only_on_explicit_true() {
    assert!(!allow_system_from::<String>(Err(
        "store unavailable".to_string()
    )));
    assert!(!allow_system_from(setting(None)));
    assert!(!allow_system_from(setting(Some(json!("true")))));
    assert!(!allow_system_from(setting(Some(json!(1)))));
    assert!(!allow_system_from(setting(Some(Value::Null))));
    assert!(!allow_system_from(setting(Some(json!(false)))));
    assert!(allow_system_from(setting(Some(json!(true)))));
}
