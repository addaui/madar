// SPDX-License-Identifier: Apache-2.0
//! The look options that only a task board has. Appearance lists them with its own and keeps a person's choices; what they are is said here.

use serde_json::{json, Value};

const OPTIONS: &[(&str, &str, &str)] = &[
    ("orbit", "Orbit ring: subtask progress on avatars", "حلقة المدار: تقدم المهام الفرعية"), ("glyph", "Shape glyphs for status and priority", "رموز الحالة والأولوية"),
    ("ids", "Mono IDs like MDR-012", "معرّفات أحادية المسافة"), ("crop", "Crop marks on the selected card", "علامات القص على البطاقة المحددة"),
    ("ruler", "Ruler ticks on column heads", "علامات المسطرة"), ("keys", "Key caps for shortcuts", "أزرار الاختصارات"), ("prompt", "Prompt mark before titles", "علامة الأمر قبل العناوين"),
    ("r_tier", "Three glass tiers", "ثلاث طبقات زجاجية"), ("r_rail", "Accent rail on the selected card", "شريط التمييز على البطاقة المحددة"),
    ("r_due", "Relative due dates", "مواعيد نسبية"), ("r_mono", "Mono numerals", "أرقام أحادية المسافة"), ("r_hier", "Stronger type hierarchy", "تسلسل خطوط أقوى"),
    ("r_harmony", "Status colours matched to the accent", "ألوان الحالة متناسقة مع التمييز"), ("r_fill", "Full-height columns and add slot", "أعمدة كاملة الارتفاع"),
    ("r_hover", "Quick actions on hover", "إجراءات سريعة عند التمرير"), ("r_tint", "Neutrals tinted toward the accent", "محايدات بصبغة التمييز"),
    ("r_icons", "Icon-rail sidebar", "شريط جانبي بالأيقونات"), ("r_tabs", "Tabbed task pane", "لوحة مهمة بتبويبات"),
];

pub fn options() -> Value {
    let items: Vec<Value> = OPTIONS.iter().map(|(k, en, ar)| json!({"key": format!("sig.{k}"), "group": "signature", "type": "bool", "basic": false, "label": {"en": en, "ar": ar}})).collect();
    json!({"groups": [{"id": "signature", "label": {"en": "Signature elements and ideas", "ar": "العناصر المميزة"}}], "items": items})
}
