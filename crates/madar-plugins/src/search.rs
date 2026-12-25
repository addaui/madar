// SPDX-License-Identifier: Apache-2.0
//! `search`: one box that finds tasks, knowledge, pages and files across everything the caller can see. The index of entities
//! (`@nuah/entities`, [ADR 0092]) finds them and asks each plugin about its own; this says every result in Madar's words, with its project
//! and Space, and knows none of those plugins.
//!
//! [ADR 0092]: https://docs.addaui.com/nuah/adr/0092-one-index-of-entities-plugins-announce-them-in-their-events-the-data-port-searches-text-and-permissions-follow-the-events-audience/

use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The Entity kind behind each of Madar's result kinds.
fn entity_kind(kind: &str) -> &'static str {
    match kind {
        "task" => "tasks.task",
        "file" => "files.file",
        _ => "pages.page",
    }
}

/// The items of one kind that the index asks its keeper about (the point `entities.shown`).
pub fn asked<'a>(i: &'a Value, kind: &str) -> Vec<&'a str> {
    i["items"].as_array().into_iter().flatten().filter(|x| text(x, "type") == kind).map(|x| text(x, "id")).collect()
}

/// A project as the place of what is in it, and the Space that is in.
pub fn place_of(project: &Value) -> Value {
    json!({"type": "projects.project", "id": project["id"], "label": project["name"], "in": space_place(project["space"].as_str().unwrap_or(crate::spaces::PERSONAL))})
}

pub fn space_place(space: &str) -> Value {
    json!({"type": "spaces.space", "id": space})
}

/// The caller's projects as places, without those whose Space switched `feature` off.
pub fn places(tx: &mut Tx, feature: &str) -> Result<BTreeMap<String, Value>> {
    let projects = tx.call("projects.list", json!({}))?;
    let off = crate::spaces::without(tx, feature)?;
    Ok(projects["projects"].as_array().into_iter().flatten().filter(|p| !off.contains(text(p, "space"))).map(|p| (text(p, "id").to_string(), place_of(p))).collect())
}

pub struct Search;
impl Plugin for Search {
    fn manifest(&self) -> Manifest {
        manifest(json!({
            "id": "@madar/search", "version": "0.3.0", "name": "Search", "namespaces": ["search"],
            "description": "One search over tasks, knowledge, pages and files: everything you can see, best match first",
            "requires": {"plugins": ["@nuah/entities"], "capabilities": ["call:@nuah/entities:entities.find"]},
            "operations": {
                "search.query": {"kind": "query", "description": "Find tasks, knowledge and pages by words in their title or text, or pages by #tag. Files, by their name, only when `kinds` names them",
                    "input": {"type":"object","required":["q"],"properties":{"q":{"type":"string","minLength":2,"maxLength":100},
                        "kinds":{"type":"array","items":{"enum":["task","knowledge","page","file"]},"maxItems":4},"space":{"type":"string","maxLength":60},"limit":{"type":"integer","minimum":1,"maximum":50}},"additionalProperties":false},
                    "output": crate::schemas::search_items()}
            }
        }))
    }
    fn bind(&self, b: &mut Bindings) {
        b.op("search.query", |tx, i| {
            let limit = i.get("limit").and_then(|l| l.as_u64()).unwrap_or(20) as usize;
            let kinds: Vec<String> = i.get("kinds").map(ids_of).unwrap_or_default();
            let q = text(&i, "q").trim().to_string();
            // `#name` asks for the pages that carry that tag, whole and in any case (ADR 0070)
            let mut ask = match q.strip_prefix('#').map(str::trim).filter(|t| !t.is_empty()) {
                Some(tag) => json!({"tag": tag, "kinds": ["pages.page"]}),
                None if kinds.is_empty() => json!({"q": q, "kinds": ["tasks.task", "pages.page"]}),
                None => json!({"q": q, "kinds": kinds.iter().map(|k| entity_kind(k)).collect::<Vec<_>>()}),
            };
            ask["limit"] = json!(50);
            if let Some(space) = i["space"].as_str() {
                ask["in"] = space_place(space);
            }
            let found = tx.call("entities.find", ask)?;
            let mut items = vec![];
            for x in found["items"].as_array().into_iter().flatten() {
                let place = &x["place"];
                // nobody speaks for it: the plugin that keeps it is off
                if place.is_null() {
                    continue;
                }
                let project = (text(place, "type") == "projects.project").then(|| &place["id"]);
                let kind = match (text(x, "type"), project) {
                    ("tasks.task", _) => "task",
                    ("files.file", _) => "file",
                    (_, Some(_)) => "knowledge",
                    (_, None) => "page",
                };
                if !kinds.is_empty() && !kinds.iter().any(|k| k == kind) {
                    continue;
                }
                let mut item = json!({"kind": kind, "id": x["id"], "title": x["label"], "snippet": x["snippet"], "score": x["score"], "tags": x["tags"],
                    "project": project, "project_name": project.map(|_| &place["label"]), "space": if project.is_none() { place["id"].clone() } else { Value::Null }});
                if kind == "task" {
                    item["done"] = x["context"]["done"].clone();
                }
                items.push(item);
            }
            items.truncate(limit);
            Ok(json!({"items": items}))
        });
    }
}
