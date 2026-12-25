// SPDX-License-Identifier: Apache-2.0
//! The small plugins: quota, export, notify and the inbox provider. Preferences, appearance and themes
//! live in the shared plugins repository (nuah-prefs, nuah-appearance).

use crate::content::links;
use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

// ---- quota ---------------------------------------------------------------------------------------

pub struct Quota;
impl Plugin for Quota {
    fn manifest(&self) -> Manifest {
        manifest(json!({
            "id": "@madar/quota", "version": "0.3.0", "name": "Quota", "namespaces": ["quota"],
            "description": "Limits how many active tasks a project holds",
            "requires": {"extension_points": ["tasks.limit@^1"]},
            "provides": [{"extension_point": "tasks.limit"}],
            "settings_schema": {"type":"object","properties":{"max_tasks":{"type":"integer","minimum":1,"maximum":1000000}},"additionalProperties":false}
        }))
    }
    fn bind(&self, b: &mut Bindings) {
        b.provide("tasks.limit", |tx, _| Ok(json!({"max": tx.settings()["max_tasks"].as_u64().unwrap_or(1000)})));
    }
}

// ---- export --------------------------------------------------------------------------------------

/// The parts `export.project` promises, by the names they have in an export of `@nuah/export`.
const PARTS: [&str; 4] = ["projects", "tasks", "tasks.labels", "comments"];
const SHUT: &str = "The tasks or the comments of this project are switched off or not for you, and an export has both";

/// What a keeper of a project's items answers at `exports.allow`. It asks `export.rights`, an Operation of a project, so a Space that does
/// not use exports refuses here too. Who may not see the item is told so by the parts.
pub fn may_export(rights: Result<Value>) -> Result<Value> {
    match rights {
        Err(e) if e.reason.as_deref() == Some("spaces.feature_off") => Ok(json!({"reject": "spaces.feature_off", "message": e.message})),
        Err(e) if !shut(&e) => Err(e),
        _ => Ok(json!({"pass": true})),
    }
}

pub struct Export;
impl Plugin for Export {
    fn manifest(&self) -> Manifest {
        manifest_switchable(json!({
            "id": "@madar/export", "version": "0.3.0", "name": "Export", "namespaces": ["export"],
            "description": "A whole project as one JSON document",
            "requires": {"plugins": ["@madar/projects", "@madar/tasks", "@madar/discussion", "@nuah/export"], "capabilities": ["call:@madar/projects:projects.get", "call:@nuah/export:exports.make"]},
            "provides": [{"extension_point": "exports.allow"}],
            "data": {"reads": {"tasks.tasks": ["project"]}},
            "slots": [{"slot": "project.actions", "id": "export.project", "order": 10,
                "label": {"en": "Export", "ar": "تصدير"},
                "operation": "export.project", "args": {"project": "$project.id"},
                "result": "download", "file": "$project.name.json"}],
            "operations": {
                "export.rights": {"kind": "query", "permission": "projects.read", "resource": {"type":"projects.project","id":"project"},
                    "description": "Whether you may export from a project (asked before anything of it is exported)",
                    "input": {"type":"object","required":["project"],"properties":{"project":{"type":"string"}},"additionalProperties":false}, "output": {"type":"object"}},
                "export.project": {"kind": "query", "permission": "projects.read", "resource": {"type":"projects.project","id":"project"},
                    "description": "Download a project, its tasks, labels and the comments on its tasks. This is not a backup: it has no pages, files, history or members, and cannot be loaded again.",
                    "reasons": {"export.part_shut": SHUT},
                    "input": {"type":"object","required":["project"],"properties":{"project":{"type":"string"}},"additionalProperties":false},
                    "output": {"type":"object","required":["project","tasks","labels","comments"]}}
            }
        }), "export.", "Export", 20)
    }
    fn bind(&self, b: &mut Bindings) {
        bind_switchable(b);
        b.op("export.rights", |_, _| Ok(json!({})));
        // For a project and a task; pages answer for themselves.
        b.provide("exports.allow", |tx, i| {
            let (kind, id) = (text(&i["on"], "type"), text(&i["on"], "id"));
            let project = match kind {
                "projects.project" => json!(id),
                "tasks.task" => tx.get("tasks.tasks", id)?.map_or(Value::Null, |d| d.body["project"].clone()),
                _ => Value::Null,
            };
            if project.is_null() {
                return Ok(json!({"pass": true}));
            }
            may_export(tx.call("export.rights", json!({"project": project})))
        });
        // It has no word for a part that is missing, so an export that would lack one is refused.
        b.op("export.project", |tx, i| {
            let can = tx.call("projects.get", json!({"project": i["project"]}))?["can"].clone();
            let may = |p: &str| can.as_array().is_some_and(|c| c.iter().any(|x| x == p));
            let me = tx.who().subject.clone();
            let made = tx.call("exports.make", json!({"on": {"type": "projects.project", "id": i["project"]}}))?;
            if let Some(lost) = PARTS.iter().find(|p| made["incomplete"].as_array().is_some_and(|l| l.iter().any(|x| x == *p))) {
                return Err(Error::internal(format!("the export is not whole: {lost}")));
            }
            let part = |name: &str| made["parts"][name].as_array().cloned();
            let shut = || Error::reason(Category::Denied, "export.part_shut", SHUT);
            let (Some(p), Some(tasks)) = (part("projects").and_then(|p| p.first().cloned()), part("tasks")) else { return Err(shut()) };
            let comments = match part("comments") {
                None if !tasks.is_empty() => return Err(shut()),
                some => some.unwrap_or_default(),
            };
            let comments: Vec<Value> = comments.iter().map(|c| {
                let mut c = crate::discussion::view(&i["project"], c);
                c["can_remove"] = json!(may("projects.write") && (may("projects.manage") || text(&c, "author") == me));
                c
            }).collect();
            Ok(json!({"exported_at": made["exported_at"], "project": {"id": p["id"], "name": p["name"], "statuses": p["statuses"]}, "tasks": tasks, "labels": part("tasks.labels").unwrap_or_default(), "comments": comments}))
        });
    }
}

// ---- notify and the inbox provider -----------------------------------------------------------------

pub struct Notify;
impl Plugin for Notify {
    fn manifest(&self) -> Manifest {
        manifest(json!({
            "id": "@madar/notify", "version": "0.3.0", "name": "Notifications", "namespaces": ["notify"],
            "description": "Tells people when something is assigned to them or finished, through whatever fills notify.channel",
            "requires": {"extension_points": ["notify.channel"]},
            "defines": {"extension_points": {"notify.channel": {"policy": "many", "description": "A way to reach a person",
                "input": {"type":"object","required":["to","text"],"properties":{"to":{"type":"string"},"text":{"type":"string"},"link":{"type":"object"},"key":{"type":"string","description":"The same key is the same message: deliver it once"}}}}}},
            "provides": [{"extension_point": "actions.action", "optional": true, "operations": ["notify.me"], "data": {"actions": [{"id": "notify.me", "operation": "notify.me", "title": "Send me a message", "icon": "bell",
                "fields": [{"name": "text", "title": "Words", "type": "text", "required": true}]}]}}],
            "operations": {"notify.me": {"kind": "command", "description": "Send yourself a message", "input": {"type":"object","required":["text"],"properties":{"text":{"type":"string","minLength":1,"maxLength":1000}},"additionalProperties":false}, "output": {"type":"object"}}},
            "listeners": [{"id": "notify.on_event", "on": ["tasks.assigned", "tasks.completed"], "handler": "notify.on_event"}]
        }))
    }
    fn bind(&self, b: &mut Bindings) {
        b.provide("actions.action", |_, _| Ok(json!({})));
        b.op("notify.me", |tx, i| {
            let me = tx.who().subject.clone();
            tx.extension_call("notify.channel", json!({"to": me, "text": i["text"], "link": {}}))?;
            Ok(json!({"sent": true}))
        });
        b.listener("notify.on_event", |tx, d| {
            let e = &d.event.data;
            let (to, text_) = match d.event.kind.as_str() {
                "tasks.assigned" if text(e, "assignee") != text(e, "by") => (text(e, "assignee").to_string(), format!("{} assigned you: {}", text(e, "by"), text(e, "title"))),
                "tasks.completed" if text(e, "created_by") != text(e, "by") => (text(e, "created_by").to_string(), format!("{} finished: {}", text(e, "by"), text(e, "title"))),
                _ => return Ok(()),
            };
            tx.extension_call("notify.channel", json!({"to": to, "text": text_, "link": {"project": e["project"], "task": e["task"]}, "key": format!("{:012}-{}-{}", d.seq, d.event.kind, text(e, "task"))}))?;
            Ok(())
        });
    }
}

pub const MESSAGES: &str = "inbox.messages";

pub struct NotifyInbox;
impl Plugin for NotifyInbox {
    /// What it points at that the schema cannot mark.
    fn references(&self, collection: &str, body: &Value) -> Vec<Reference> {
        let mut out = vec![];
        if collection == MESSAGES {
            links::of_event("", &body["link"], &mut out);
        }
        out
    }
    fn manifest(&self) -> Manifest {
        manifest(json!({
            "id": "@madar/notify-inbox", "version": "0.4.1", "name": "Inbox", "namespaces": ["inbox"],
            "description": "Keeps messages for each person to read in the app",
            "requires": {"extension_points": ["notify.channel@^1"], "capabilities": ["emit"]},
            "provides": [{"extension_point": "notify.channel"}],
            "data": {"schema": schema(include_str!("../schema/notify-inbox.json"))},
            "events": {"inbox.received": {}},
            "operations": {
                "inbox.list": {"kind": "query", "description": "Your notifications", "input": {"type":"object","properties":{"unread":{"type":"boolean"},"limit":{"type":"integer","minimum":1,"maximum":200}},"additionalProperties":false},
                    "output": crate::schemas::inbox()},
                "inbox.read": {"kind": "command", "output": {"type":"object"}, "description": "Mark notifications as read", "input": {"type":"object","properties":{"id":{"type":"string"}},"additionalProperties":false}}
            }
        }))
    }
    fn bind(&self, b: &mut Bindings) {
        b.provide("notify.channel", |tx, i| {
            let to = text(&i, "to").to_string();
            let now = tx.now();
            let id = i["key"].as_str().map(|k| format!("{k}-{:x}", Sha256::digest(to.as_bytes()))).unwrap_or_else(|| tx.new_id());
            // told before: the message is there, read or not
            if tx.get(MESSAGES, &id)?.is_some() {
                return Ok(json!({"delivered": id}));
            }
            let d = tx.put(MESSAGES, &id, json!({"to": to, "text": i["text"], "link": i["link"], "read": false, "at": now}), Expect::Any)?;
            tx.emit("inbox.received", Audience::subject(&to), json!({"id": d.id, "text": i["text"], "link": i["link"]}))?;
            Ok(json!({"delivered": d.id}))
        });
        b.op("inbox.list", |tx, i| {
            let me = tx.who().subject.clone();
            let mut q = Query::new().eq("to", me.as_str());
            if i["unread"] == true {
                q = q.eq("read", false);
            }
            let page = tx.query(MESSAGES, &q.desc("at").limit(i.get("limit").and_then(|l| l.as_u64()).unwrap_or(50) as usize))?;
            let unread = tx.count(MESSAGES, &[Cond { field: "to".into(), op: Cmp::Eq, value: json!(me) }, Cond { field: "read".into(), op: Cmp::Eq, value: json!(false) }])?;
            let rows: Vec<Value> = page.items.iter().map(|d| json!({"id": d.id, "text": d.body["text"], "link": d.body["link"], "read": d.body["read"], "at": d.body["at"]})).collect();
            Ok(json!({"messages": rows, "unread": unread, "more": page.next.is_some()}))
        });
        b.op("inbox.read", |tx, i| {
            let me = tx.who().subject.clone();
            let page = match i.get("id").and_then(|x| x.as_str()) {
                Some(id) => tx.get(MESSAGES, id)?.into_iter().filter(|d| text(&d.body, "to") == me && d.body["read"] == false).collect(),
                None => all(tx, MESSAGES, Query::new().eq("to", me.as_str()).eq("read", false))?,
            };
            for d in page {
                let mut body = d.body.clone();
                body["read"] = json!(true);
                tx.put(MESSAGES, &d.id, body, Expect::Rev(d.rev))?;
            }
            Ok(json!({}))
        });
    }
}
