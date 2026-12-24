// SPDX-License-Identifier: Apache-2.0
//! `audit`: the history of a project, for its owners. The history itself is kept by `@nuah/history`, which knows no project: this plugin
//! tells it which of Madar's events count and what each is about (the point `history.event`), and who may read (the point `history.item`).
//!
//! Until 0.6.0 the history was kept here. `@madar/history-move` hands it over when Madar starts.

use crate::content::links;
use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};

/// Where the history was kept until 0.6.0. Nothing is written here any more.
pub const ENTRIES: &str = "audit.entries";
/// How many entries are handed over in one step.
const STEP: usize = 200;
const PROJECT: &str = "projects.project";

/// Each event that counts, with the item it happened to: its kind, and the field that names it.
const EVENTS: &[(&str, &str, &[&str])] = &[
    (PROJECT, "project", &["projects.created", "projects.updated", "projects.deleted", "projects.shared", "projects.unshared"]),
    ("tasks.task", "task", &["tasks.created", "tasks.recurred", "tasks.updated", "tasks.moved", "tasks.removed", "tasks.assigned", "tasks.completed"]),
    ("tasks.label", "label", &["tasks.label_created", "tasks.label_removed"]),
    ("pages.page", "page", &["pages.created", "pages.updated", "pages.moved", "pages.removed"]),
    ("pages.style", "style", &["pages.style.saved", "pages.style.removed"]),
];

/// All of it, as `@nuah/history` is told. Every event is one of a project: a page or a style of a person is not recorded.
fn told() -> Vec<Value> {
    let within = json!({"type": PROJECT, "path": "project"});
    let mut out: Vec<Value> = EVENTS.iter().flat_map(|(kind, field, events)| events.iter().map(|e| json!({"kind": e, "on": {"type": kind, "path": field}, "in": within})).collect::<Vec<_>>()).collect();
    for e in &mut out {
        match text(e, "kind") {
            // autosave edits one page many times a minute: one entry per person, page and ten minutes (ADR 0025)
            "pages.updated" => e["merge"] = json!(10),
            "projects.deleted" => e["forget"] = json!(true),
            _ => {}
        }
    }
    // a comment names what it is on by itself
    out.extend(["comments.added", "comments.removed"].map(|e| json!({"kind": e, "on": {"path": "on"}, "in": within})));
    out
}

/// What an entry kept here happened to. One that names nothing is about its project.
fn about(kind: &str, project: &str, data: &Value) -> Value {
    let id = |field: &str| data[field].as_str().or_else(|| data[field]["id"].as_str()).filter(|x| !x.is_empty()).map(String::from);
    let mut on = EVENTS.iter().filter(|(_, _, events)| events.contains(&kind)).find_map(|(k, field, _)| Some((*k, id(field)?)));
    if kind.starts_with("discussion.") {
        on = [("tasks.task", "task"), ("pages.page", "page")].iter().find_map(|(k, field)| Some((*k, id(field)?)));
    }
    let (kind, id) = on.unwrap_or((PROJECT, project.to_string()));
    json!({"type": kind, "id": id})
}

/// Not for this person, or switched off in this Space: they learn no more than that there is nothing.
fn shut(e: &Error) -> bool {
    matches!(e.category, Category::NotFound | Category::Denied | Category::Unsupported) || e.reason.as_deref() == Some("spaces.feature_off")
}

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
        let mine = json!({"type":"projects.project","id":"project"});
        manifest_stoppable(json!({
            "id": "@madar/audit", "version": "0.4.0", "name": "Audit", "namespaces": ["audit"],
            "description": "A history of everything that happened in a project, for its owners",
            "requires": {"plugins": ["@madar/projects", "@nuah/history"], "capabilities": ["call:@nuah/history:history.list", "call:@nuah/history:history.import"]},
            "provides": [{"extension_point": "history.event", "data": {"events": told()}}, {"extension_point": "history.item"}, {"extension_point": "timeline.source", "optional": true}],
            "data": {"schema": schema(include_str!("../schema/audit.json"))},
            "permissions": {"audit.move": {"description": "Hand the history kept here over to @nuah/history", "default": ["plugin:@madar/history-move"]}},
            "operations": {
                "audit.list": {"kind": "query", "description": "The history of a project (owners only)", "permission": "projects.manage", "resource": mine,
                    "input": {"type":"object","required":["project"],"properties":{"project":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":500},"after":{"type":"integer","minimum":0}},"additionalProperties":false},
                    "output": crate::schemas::audit()},
                "audit.rights": {"kind": "query", "description": "Whether you may read the history of a project (asked before any of it is read)", "permission": "projects.manage", "resource": mine,
                    "input": {"type":"object","required":["project"],"properties":{"project":{"type":"string"}},"additionalProperties":false}, "output": {"type":"object"}},
                "audit.move": {"kind": "command", "description": "Hand some of the history kept here over to @nuah/history, as it is; asked again until none is left", "permission": "audit.move",
                    "input": {"type":"object","additionalProperties":false}, "output": {"type":"object","required":["moved","left"],"properties":{"moved":{"type":"integer"},"left":{"type":"integer"}}}}
            }
        }), "audit.")
    }
    fn bind(&self, b: &mut Bindings) {
        b.provide("history.event", |_, _| Ok(json!({})));
        b.op("audit.rights", |_, _| Ok(json!({})));
        b.provide("history.item", |tx, i| {
            if text(&i["on"], "type") != PROJECT {
                return Ok(Value::Null);
            }
            match tx.call("audit.rights", json!({"project": i["on"]["id"]})) {
                Ok(_) => Ok(json!({})),
                Err(e) if shut(&e) => Ok(Value::Null),
                Err(e) => Err(e),
            }
        });
        b.op("audit.list", |tx, i| {
            let (limit, after) = (i["limit"].as_u64().unwrap_or(100), i["after"].as_u64().unwrap_or(0));
            let got = tx.call("history.list", json!({"in": {"type": PROJECT, "id": i["project"]}, "limit": limit, "skip": after}))?;
            let rows: Vec<Value> = got["entries"].as_array().into_iter().flatten().map(|e| json!({"id": e["id"], "kind": e["kind"], "actor": e["actor"], "at": e["at"], "data": e["data"]})).collect();
            Ok(json!({"entries": rows, "next": if got["next"].is_null() { Value::Null } else { json!(after + limit) }}))
        });
        // History about one task or page, for the project's owners only (the timeline tells us who asks).
        b.provide("timeline.source", |tx, i| {
            if i["manage"] != true {
                return Ok(json!({"items": []}));
            }
            // comments are shown as themselves
            let mut ask = json!({"in": {"type": PROJECT, "id": i["project"]}, "on": {"type": i["target"]["type"], "id": i["target"]["id"]}, "without": ["comments.*", "discussion.*"], "limit": i["limit"].as_u64().unwrap_or(30)});
            if let Some(at) = i["before"].as_i64() {
                ask["before"] = i["tie"].as_str().map_or(json!(at), |id| cursor(&json!(at), id));
            }
            let got = match tx.call("history.list", ask) {
                Err(e) if shut(&e) => return Ok(json!({"items": []})),
                got => got?,
            };
            Ok(json!({"items": got["entries"].as_array().into_iter().flatten().map(|e| json!({"at": e["at"], "source": "audit", "kind": e["kind"], "id": e["id"], "actor": e["actor"], "data": e["data"]})).collect::<Vec<_>>()}))
        });
        b.op("audit.move", |tx, _| {
            let going = tx.query(ENTRIES, &Query::new().limit(STEP))?.items;
            let entries: Vec<Value> = going.iter().map(|d| {
                let (b, project) = (&d.body, text(&d.body, "project"));
                json!({"id": d.id, "in": {"type": PROJECT, "id": project}, "on": about(text(b, "kind"), project, &b["data"]), "kind": b["kind"], "actor": b["actor"], "at": b["at"], "data": if b["data"].is_object() { b["data"].clone() } else { json!({}) }})
            }).collect();
            if !entries.is_empty() {
                tx.call("history.import", json!({"entries": entries}))?;
            }
            for d in &going {
                tx.delete(ENTRIES, &d.id)?;
            }
            Ok(json!({"moved": going.len(), "left": tx.count(ENTRIES, &[])?}))
        });
    }
}
