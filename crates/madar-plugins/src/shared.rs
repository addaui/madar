// SPDX-License-Identifier: Apache-2.0
//! What `@madar/pages` answers when a page, or the pages of a Space, are shared by link (the point `sharing.item`): may this person
//! share it, may the one who did still read it, and what does a reader see.

use crate::content::richtext;
use crate::pages::{self, PAGES};
use crate::projects::{self, PROJECTS};
use crate::spaces::SPACES;
use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A Space's pages one by one: enough to be over what a link may show, whatever that is.
const ENOUGH: usize = 2001;

/// A page as it was kept in a release until 0.6.0, and as it is made into a part now.
pub fn item_of(d: &Doc, project_name: Value) -> Value {
    let b = &d.body;
    json!({"page": d.id, "project": b["project"], "project_name": project_name, "parent": b["parent"], "title": b["title"], "icon": b["icon"], "position": b["position"],
           "folder": b.get("folder").cloned().unwrap_or(json!(false)), "body": b["body"], "settings": b.get("settings").cloned().unwrap_or_else(|| json!({})), "rev": d.rev})
}

/// The uploaded files a page shows: those its text and background name, and any other address of one in it.
fn files_in(item: &Value) -> Vec<String> {
    let mut out = richtext::files_of(&pages::shown(item));
    for k in ["body", "settings"] {
        for rest in item[k].to_string().split("/files/").skip(1) {
            out.push(rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect());
        }
    }
    out.retain(|f| !f.is_empty());
    out
}

/// What a link shows of these pages. Projects are told apart by a number, never by their id: a reader learns nothing of the instance.
pub fn copy_of(items: &[Value], home: Value) -> Value {
    let (mut groups, mut files, mut places) = (BTreeMap::new(), BTreeSet::new(), vec![]);
    let mut parts: Vec<Value> = items.iter().map(|it| {
        let next = groups.len();
        let group = *groups.entry(text(it, "project").to_string()).or_insert(next);
        files.extend(files_in(it));
        if !places.contains(&it["project"]) {
            places.push(it["project"].clone());
        }
        json!({"id": it["page"], "rev": it["rev"].as_i64().unwrap_or(0), "data": {"body": it["body"], "settings": it["settings"]},
            "about": {"parent": it["parent"], "title": it["title"], "icon": it["icon"], "position": it["position"], "folder": it["folder"], "group": group, "group_name": it["project_name"]}})
    }).collect();
    parts.sort_by_key(|p| (p["about"]["group"].as_u64(), p["about"]["position"].as_f64().map(|p| p as i64)));
    let shows: Vec<Value> = files.into_iter().map(|f| json!({"type": "files.file", "id": f})).collect();
    json!({"parts": parts, "home": home, "shows": shows, "about": {"places": places}})
}

fn may_read(tx: &Tx, d: &Doc, by: &str) -> Result<bool> {
    match d.body["project"].as_str() {
        Some(p) => projects::reads(tx, p, by),
        None => Ok(text(&d.body, "owner") == by),
    }
}

pub fn answer(tx: &mut Tx, i: &Value) -> Result<Value> {
    let id = text(&i["on"], "id");
    match text(&i["on"], "type") {
        "pages.page" => page(tx, id, i),
        // whether there may be a site is for the Space to say; what is on it are pages
        "spaces.space" if i["ask"] == "copy" => space(tx, id),
        _ => Ok(Value::Null),
    }
}

fn page(tx: &mut Tx, id: &str, i: &Value) -> Result<Value> {
    let (by, options) = (text(i, "by"), &i["options"]);
    let Some(d) = tx.get(PAGES, id)? else {
        // it went, but the project it was shared from is there and closed to them: a right that was lost
        return Ok(match options["project"].as_str() {
            Some(p) if tx.get(PROJECTS, p)?.is_some() && !projects::reads(tx, p, by)? => Value::Null,
            _ => json!({"gone": true}),
        });
    };
    let here = options.get("project").is_none_or(|p| *p == d.body["project"]);
    match text(i, "ask") {
        "may" if here => {
            // as the person asks for it, so what a Space switched off is not shared either
            let got = match d.body["project"].as_str() {
                Some(p) => tx.call("knowledge.get", json!({"project": p, "id": id})),
                None => tx.call("pages.get", json!({"id": id})),
            };
            match got {
                Ok(p) => Ok(json!({"title": p["title"], "can": ["share"]})),
                Err(e) if crate::audit::shut(&e) => Ok(Value::Null),
                Err(e) => Err(e),
            }
        }
        "stands" if may_read(tx, &d, by)? => Ok(json!({})),
        "copy" if here && may_read(tx, &d, by)? => {
            let mut items = vec![item_of(&d, Value::Null)];
            items[0]["parent"] = Value::Null;
            let mut queue = if options["children"] == true { vec![d.id.clone()] } else { vec![] };
            while let Some(up) = queue.pop().filter(|_| items.len() < ENOUGH) {
                let same = |c: &Doc| c.body["project"] == d.body["project"] && (!c.body["project"].is_null() || c.body["owner"] == d.body["owner"]);
                for c in all(tx, PAGES, Query::new().eq("parent", up.as_str()))?.into_iter().filter(same) {
                    items.push(item_of(&c, Value::Null));
                    queue.push(c.id);
                }
            }
            Ok(copy_of(&items, json!(id)))
        }
        _ => Ok(Value::Null),
    }
}

fn space(tx: &mut Tx, id: &str) -> Result<Value> {
    if tx.get(SPACES, id)?.is_none() {
        return Ok(Value::Null);
    }
    let mut items = vec![];
    for p in all(tx, PROJECTS, Query::new().eq("space", id))? {
        for d in all(tx, PAGES, Query::new().eq("project", p.id.as_str()))? {
            items.push(item_of(&d, p.body["name"].clone()));
        }
        if items.len() >= ENOUGH {
            break;
        }
    }
    Ok(copy_of(&items, Value::Null))
}
