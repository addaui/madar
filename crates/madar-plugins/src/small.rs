// SPDX-License-Identifier: Apache-2.0
//! The small plugins: audit, quota, export, notify and the inbox provider. Preferences, appearance and themes
//! live in the shared plugins repository (nuah-prefs, nuah-appearance).

use crate::content::links;
use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

// ---- audit ---------------------------------------------------------------------------------------

pub const ENTRIES: &str = "audit.entries";

pub struct Audit;
impl Plugin for Audit {
    /// What it points at that the schema cannot mark.
    fn references(&self, collection: &str, body: &Value) -> Vec<Reference> {
        let mut out = vec![];
        if collection == ENTRIES {
            links::of_event(text(body, "kind"), &body["data"], &mut out);
        }
        out
    }
    fn manifest(&self) -> Manifest {
        manifest_stoppable(json!({
            "id": "@madar/audit", "version": "0.3.1", "name": "Audit", "namespaces": ["audit"],
            "description": "A history of everything that happened in a project, for its owners",
            "requires": {"plugins": ["@madar/projects"]},
            "provides": [{"extension_point": "timeline.source", "optional": true}],
            "data": {"schema": schema(include_str!("../schema/audit.json"))},
            "operations": {
                "audit.list": {"kind": "query", "description": "The history of a project (owners only)", "permission": "projects.manage", "resource": {"type":"projects.project","id":"project"},
                    "input": {"type":"object","required":["project"],"properties":{"project":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":500},"after":{"type":"integer","minimum":0}},"additionalProperties":false},
                    "output": crate::schemas::audit()}
            },
            "listeners": [{"id": "audit.record", "on": ["projects.*", "tasks.*", "comments.added", "comments.removed", "pages.*"], "handler": "audit.record"}]
        }), "audit.")
    }
    fn bind(&self, b: &mut Bindings) {
        b.op("audit.list", |tx, i| {
            let page = tx.query(ENTRIES, &Query::new().eq("project", text(&i, "project")).desc("at").limit(i.get("limit").and_then(|l| l.as_u64()).unwrap_or(100) as usize).offset(i.get("after").and_then(|l| l.as_u64()).unwrap_or(0) as usize))?;
            let rows: Vec<Value> = page.items.iter().map(|d| json!({"id": d.id, "kind": d.body["kind"], "actor": d.body["actor"], "at": d.body["at"], "data": d.body["data"]})).collect();
            Ok(json!({"entries": rows, "next": page.next}))
        });
        // History about one task or page, for the project's owners only (the timeline tells us who asks).
        b.provide("timeline.source", |tx, i| {
            if i["manage"] != true {
                return Ok(json!({"items": []}));
            }
            let (project, tt, id) = (text(&i, "project"), text(&i["target"], "type"), text(&i["target"], "id"));
            let field = match tt { "tasks.task" => "task", "pages.page" => "page", _ => return Ok(json!({"items": []})) };
            let before = i["before"].as_i64().unwrap_or(i64::MAX);
            let tie = i["tie"].as_str();
            let mut items: Vec<Value> = all(tx, ENTRIES, Query::new().eq("project", project).lte("at", before))?.iter().filter(|d| {
                let t = &d.body["data"][field];
                (t.as_str() == Some(id) || t["id"].as_str() == Some(id)) && (d.body["at"].as_i64().unwrap_or(0) < before || tie.is_some_and(|t| d.id.as_str() > t))
                    && !["discussion.", "comments."].iter().any(|n| text(&d.body, "kind").starts_with(n)) // comments are shown as themselves
            }).map(|d| json!({"at": d.body["at"], "source": "audit", "kind": d.body["kind"], "id": d.id, "actor": d.body["actor"], "data": d.body["data"]})).collect();
            items.sort_by(|a, b| b["at"].as_i64().cmp(&a["at"].as_i64()).then_with(|| text(a, "id").cmp(text(b, "id"))));
            items.truncate(i["limit"].as_u64().unwrap_or(30) as usize);
            Ok(json!({"items": items}))
        });
        // Safe to repeat: the entry's id comes from what was recorded, so a second delivery overwrites itself.
        b.listener("audit.record", |tx, d| {
            let project = text(&d.event.data, "project");
            // what goes with a deleted item is part of that item's own entry
            if project.is_empty() || d.event.data["cascade"] == true {
                return Ok(());
            }
            if d.event.kind == "projects.deleted" {
                loop {
                    let page = tx.query(ENTRIES, &Query::new().eq("project", project).limit(200))?;
                    if page.items.is_empty() {
                        return Ok(());
                    }
                    for e in page.items {
                        tx.delete(ENTRIES, &e.id)?;
                    }
                }
            }
            let digest = format!("{:x}", Sha256::digest(d.event.data.to_string().as_bytes()));
            // Autosave edits one page many times a minute: one entry per person, page and ten minutes (ADR 0025).
            if d.event.kind == "pages.updated" {
                let id = format!("{:012}-pages.updated-{}-{}", d.at / 600_000, text(&d.event.data, "page"), &format!("{:x}", Sha256::digest(d.actor.as_bytes()))[..8]);
                let mut data = d.event.data.clone();
                if let Some(old) = tx.get(ENTRIES, &id)? {
                    let mut ch = old.body["data"]["changes"].as_object().cloned().unwrap_or_default();
                    for (k, v) in data["changes"].as_object().cloned().unwrap_or_default() { ch.insert(k, v); }
                    data["changes"] = Value::Object(ch);
                }
                tx.put(ENTRIES, &id, json!({"project": project, "kind": d.event.kind, "actor": d.actor, "at": d.at, "data": data}), Expect::Any)?;
                return Ok(());
            }
            let id = format!("{:012}-{}-{}", d.seq, d.event.kind, &digest[..8]);
            tx.put(ENTRIES, &id, json!({"project": project, "kind": d.event.kind, "actor": d.actor, "at": d.at, "data": d.event.data}), Expect::Any)?;
            Ok(())
        });
    }
}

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

pub struct Export;
impl Plugin for Export {
    fn manifest(&self) -> Manifest {
        manifest_stoppable(json!({
            "id": "@madar/export", "version": "0.2.0", "name": "Export", "namespaces": ["export"],
            "description": "A whole project as one JSON document",
            "requires": {"plugins": ["@madar/projects", "@madar/tasks", "@madar/discussion"], "capabilities": ["call:@madar/projects:projects.get", "call:@madar/tasks:tasks.list", "call:@madar/tasks:tasks.labels.list", "call:@madar/discussion:discussion.list"]},
            "slots": [{"slot": "project.actions", "id": "export.project", "order": 10,
                "label": {"en": "Export", "ar": "تصدير"},
                "operation": "export.project", "args": {"project": "$project.id"},
                "result": "download", "file": "$project.name.json"}],
            "operations": {
                "export.project": {"kind": "query", "permission": "projects.read", "resource": {"type":"projects.project","id":"project"},
                    "description": "Download a project, its tasks, labels and the comments on its tasks. This is not a backup: it has no pages, files, history or members, and cannot be loaded again.",
                    "input": {"type":"object","required":["project"],"properties":{"project":{"type":"string"}},"additionalProperties":false},
                    "output": {"type":"object","required":["project","tasks","labels","comments"]}}
            }
        }), "export.")
    }
    fn bind(&self, b: &mut Bindings) {
        b.op("export.project", |tx, i| {
            let project = text(&i, "project").to_string();
            let p = tx.call("projects.get", json!({"project": project}))?;
            let mut tasks = vec![];
            for archived in [false, true] {
                let mut after = 0u64;
                loop {
                    let page = tx.call("tasks.list", json!({"project": project, "archived": archived, "limit": 500, "after": after}))?;
                    tasks.extend(page["tasks"].as_array().cloned().unwrap_or_default());
                    match page["next"].as_u64() {
                        Some(n) => after = n,
                        None => break,
                    }
                }
            }
            let labels = tx.call("tasks.labels.list", json!({"project": project}))?["labels"].clone();
            let mut comments = vec![];
            for t in &tasks {
                let mut ask = json!({"project": project, "task": t["id"], "limit": 500});
                loop {
                    let c = tx.call("discussion.list", ask.clone())?;
                    comments.extend(c["comments"].as_array().cloned().unwrap_or_default());
                    if c["next"].is_null() {
                        break;
                    }
                    ask["after"] = c["next"].clone();
                }
            }
            Ok(json!({"exported_at": tx.now(), "project": {"id": p["id"], "name": p["name"], "statuses": p["statuses"]}, "tasks": tasks, "labels": labels, "comments": comments}))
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
