// SPDX-License-Identifier: Apache-2.0
//! The look options that only a task board has, those the web app draws. Appearance lists them with its own and keeps a person's choices; what they are is said here.
//! Both change colours, so they are in the group `colour`: the owner's lock on the colours holds them.

use serde_json::{json, Value};

const OPTIONS: &[(&str, &str, &str)] = &[
    ("r_harmony", "Status colours matched to the accent", "ألوان الحالة متناسقة مع التمييز"), ("r_tint", "Neutrals tinted toward the accent", "محايدات بصبغة التمييز"),
];

pub fn options() -> Value {
    let items: Vec<Value> = OPTIONS.iter().map(|(k, en, ar)| json!({"key": format!("sig.{k}"), "group": "colour", "type": "bool", "basic": false, "label": {"en": en, "ar": ar}})).collect();
    json!({"items": items})
}
