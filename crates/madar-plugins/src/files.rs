// SPDX-License-Identifier: Apache-2.0
//! `files`: uploads. The bytes live behind the Extension point `files.store` (one provider), so where they
//! are kept (the database now, a disk or a bucket later) is a deployment choice. ADR 0025.

use crate::content::links;
use crate::util::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use nuah_kernel::*;
use serde_json::{json, Value};

pub const FILES: &str = "files.files";
pub const BLOBS: &str = "files-db.blobs";
pub const USES: &str = "files.uses";
const DAY_MS: i64 = 86_400_000;
/// How many days a removed file's bytes are kept when the setting `keep_removed_days` is not set.
const KEEP_REMOVED_DAYS: i64 = 30;
/// Files purged in one go, so the work that sets it off stays short.
const PURGE_AT_ONCE: usize = 50;
/// A file as a search or a reference names it.
const KIND: &str = "files.file";
/// How many files from before the index is told of along with other work.
const TOLD_AT_ONCE: usize = 50;
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

/// What the bytes really are, by their first bytes. The declared type is never trusted.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) { Some("image/png") }
    else if b.starts_with(&[0xFF, 0xD8, 0xFF]) { Some("image/jpeg") }
    else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") { Some("image/gif") }
    else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" { Some("image/webp") }
    else if b.starts_with(b"%PDF-") { Some("application/pdf") }
    else if !b.is_empty() && !b.contains(&0) && std::str::from_utf8(b).is_ok() { Some("text/plain") }
    else { None }
}

fn clean_name(n: &str) -> String {
    let base = n.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let s: String = base.chars().filter(|c| !c.is_control()).take(100).collect();
    if s.is_empty() { "file".into() } else { s }
}

/// May the caller read (or, with `write`, change) this file?
fn allowed(tx: &mut Tx, meta: &Doc, write: bool) -> bool {
    let me = tx.who().subject.clone();
    match meta.body["project"].as_str() {
        None => text(&meta.body, "owner") == me,
        Some(p) => {
            if write && text(&meta.body, "owner") == me {
                return true;
            }
            tx.call("projects.get", json!({"project": p})).ok().is_some_and(|v| {
                let need = if write { "projects.manage" } else { "projects.read" };
                v["can"].as_array().is_some_and(|c| c.iter().any(|x| x == need))
            })
        }
    }
}

fn info(d: &Doc) -> Value {
    json!({"id": d.id, "name": d.body["name"], "type": d.body["type"], "size": d.body["size"], "project": d.body["project"],
        "owner": d.body["owner"], "created_at": d.body["created_at"], "url": format!("/files/{}", d.id)})
}

/// A file people can still see: there, and not removed.
fn shown(tx: &Tx, id: &str) -> Result<Doc> {
    tx.get(FILES, id)?.filter(|d| !is_removed(d)).ok_or_else(|| Error::not_found("file"))
}

fn is_removed(d: &Doc) -> bool {
    !d.body["removed_at"].is_null()
}

/// Nobody knows yet whether an older version or a release shows it: it was uploaded before those were recorded.
fn is_unsure(d: &Doc) -> bool {
    d.body["unsure"] == true
}

fn used(tx: &Tx, id: &str) -> Result<bool> {
    Ok(tx.count(USES, &[Cond { field: "file".into(), op: Cmp::Eq, value: json!(id) }])? > 0)
}

fn set(tx: &mut Tx, d: &Doc, key: &str, v: Value) -> Result<()> {
    let mut b = d.body.clone();
    b[key] = v;
    tx.put(FILES, &d.id, b, Expect::Rev(d.rev))?;
    Ok(())
}

/// Take a file out of sight. Its bytes stay until [`purge`], and it comes back when something shows it again.
fn retire(tx: &mut Tx, d: &Doc) -> Result<()> {
    let mut b = d.body.clone();
    b["removed_at"] = json!(tx.now());
    if d.body["announced"] == true && tell(tx, "files.removed", d, json!({"kind": KIND, "id": d.id, "removed": true})) {
        b["announced"] = Value::Null;
    }
    tx.put(FILES, &d.id, b, Expect::Rev(d.rev))?;
    Ok(())
}

/// Tells who may see a file about it, in the words of the index of entities: its name and type, never what is in it. False without the
/// permission `emit`: files are kept all the same, and nothing finds them by name.
fn tell(tx: &mut Tx, event: &str, d: &Doc, entity: Value) -> bool {
    let to = match d.body["project"].as_str() {
        Some(p) => Audience::scope("projects.members", p),
        None => Audience::subject(text(&d.body, "owner")),
    };
    match tx.emit(event, to, json!({"file": d.id, "project": d.body["project"], "entity": entity})) {
        Ok(()) => true,
        Err(e) => {
            tx.log(Level::Debug, "files.not_told", json!({"error": e.message}));
            false
        }
    }
}

/// Tells of the files the index does not know: a new one, one that came back, and those from before anybody was told.
fn announce(tx: &mut Tx) -> Result<()> {
    for d in tx.query(FILES, &Query::new().eq("announced", Value::Null).eq("removed_at", Value::Null).desc("created_at").limit(TOLD_AT_ONCE))?.items {
        if !tell(tx, "files.announced", &d, json!({"kind": KIND, "id": d.id, "title": d.body["name"], "context": {"type": d.body["type"], "project": d.body["project"]}})) {
            break;
        }
        set(tx, &d, "announced", json!(true))?;
    }
    Ok(())
}

/// Delete for good what was removed long enough ago, and nothing that is still shown somewhere or may be.
fn purge(tx: &mut Tx) -> Result<usize> {
    let settings = tx.settings();
    if settings["never_purge"] == true {
        return Ok(0);
    }
    let cutoff = tx.now() - settings["keep_removed_days"].as_i64().unwrap_or(KEEP_REMOVED_DAYS) * DAY_MS;
    let old = all(tx, FILES, Query::new().gt("removed_at", 0).lte("removed_at", cutoff).asc("removed_at"))?;
    let mut gone = 0;
    for d in old.iter().filter(|d| is_removed(d) && !is_unsure(d)) {
        if gone == PURGE_AT_ONCE {
            break;
        }
        if used(tx, &d.id)? {
            continue;
        }
        match tx.delete(FILES, &d.id) {
            // the Core knows of someone who still needs it, or was told to keep it
            Err(e) if e.category == Category::Conflict => continue,
            other => other?,
        };
        tx.extension_call("files.store", json!({"action": "delete", "id": d.id}))?;
        gone += 1;
    }
    Ok(gone)
}

/// Remember that an item shows these files. A file that was removed comes back.
fn hold(tx: &mut Tx, from_key: &str, files: &[String]) -> Result<()> {
    for f in files {
        let Some(d) = tx.get(FILES, f)? else { continue };
        tx.put(USES, &format!("{from_key}>{f}"), json!({"from_key": from_key, "file": f}), Expect::Any)?;
        if is_removed(&d) {
            set(tx, &d, "removed_at", Value::Null)?;
        }
    }
    Ok(())
}

/// Forget what an item showed; answers which files those were.
fn let_go(tx: &mut Tx, from_key: &str) -> Result<Vec<String>> {
    let rows = all(tx, USES, Query::new().eq("from_key", from_key))?;
    for r in &rows {
        tx.delete(USES, &r.id)?;
    }
    Ok(rows.iter().map(|r| text(&r.body, "file").to_string()).collect())
}

/// An item is gone: the files only it showed go with it, when they belong to one of the same `places` (a project, or null for the
/// person's own) or to a project that no longer exists.
fn retire_unused(tx: &mut Tx, files: &[String], places: &[Value], actor: &str) -> Result<()> {
    for f in files {
        let Some(d) = tx.get(FILES, f)?.filter(|d| !is_removed(d) && !is_unsure(d)) else { continue };
        let project = &d.body["project"];
        let same_place = places.contains(project) && (!project.is_null() || text(&d.body, "owner") == actor);
        if (same_place || d.body["adrift"] == true) && !used(tx, f)? {
            retire(tx, &d)?;
        }
    }
    Ok(())
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|f| f.as_str()).map(String::from).collect()
}

pub struct Files;
const FILES_FILES: &[(&str, &[u8])] = include!("../browser/files/files.rs");
const FILES_KINDS: &str = include_str!("../browser/files/kinds.json");

impl Plugin for Files {
    /// What it points at that the schema cannot mark.
    fn references(&self, collection: &str, body: &Value) -> Vec<Reference> {
        if collection == USES { links::of_key(text(body, "from_key")) } else { vec![] }
    }
    fn browser_files(&self) -> &'static [(&'static str, &'static [u8])] {
        FILES_FILES
    }
    fn manifest(&self) -> Manifest {
        manifest(json!({
            "id": "@madar/files", "version": "0.3.0", "name": "Files", "namespaces": ["files"],
            "description": "Uploaded images, PDFs and text files, kept by whichever plugin provides files.store",
            // `emit` only so that a search finds them
            "requires": {"plugins": ["@madar/projects"], "capabilities": ["emit", "call:@madar/projects:projects.get"], "optional": ["emit"], "extension_points": ["files.store"]},
            "events": {"files.announced": {}, "files.removed": {}},
            // its elements, when an editor is on (ADR 0094)
            "browser": {"editor.element": "index.js"},
            // a file a shared page shows; what is shared is the page, never the file
            "provides": [{"extension_point": "access.item", "optional": true, "data": {"types": ["files.file"]}}, {"extension_point": "entities.shown", "optional": true, "data": {"kinds": [KIND]}}, {"extension_point": "sharing.item", "optional": true, "data": {"types": []}}, {"extension_point": "editor.element", "optional": true, "data": serde_json::from_str::<Value>(FILES_KINDS).expect("kinds.json is JSON")}],
            "defines": {"extension_points": {"files.store": {"policy": "single",
                "description": "Keep and return bytes. {action: put|get|delete, id, data (base64, for put)}; get answers {data}.",
                "input": {"type":"object","required":["action","id"]}}}},
            "data": {"schema": schema(include_str!("../schema/files.json")), "reads": {"projects.projects": ["space"], "projects.members": ["access_level"], "spaces.spaces": [], "spaces.members": ["access_level"]}},
            "settings_schema": {"type": "object", "additionalProperties": false, "properties": {
                "keep_removed_days": {"type": "integer", "minimum": 0, "maximum": 3650, "default": 30, "title": "Days a removed file is kept", "x-tier": "owner", "x-apply": "live",
                    "description": "A file that nothing shows any more is out of sight at once. Its contents are deleted for good after this many days."},
                "never_purge": {"type": "boolean", "default": false, "title": "Never delete files for good", "x-tier": "owner", "x-apply": "live",
                    "description": "Keep the contents of every file, whatever is removed. Turn this on while moving or restoring this instance."}}},
            "listeners": [{"id": "files.track", "on": ["pages.*", "tasks.*", "comments.*", "discussion.removed"], "handler": "files.track"},
                           {"id": "files.releases", "on": ["sharing.released", "sharing.dropped", "shares.dropped"], "handler": "files.releases"},
                           {"id": "files.project_gone", "on": ["projects.deleted"], "handler": "files.project_gone"}],
            "operations": {
                "files.upload": {"kind": "command", "description": "Upload a file (base64, at most 4 MiB): an image, a PDF or plain text. With `project` it is shared with the project's members.",
                    "reasons": {"files.too_big": "That file is larger than 4 MiB", "files.bad_type": "Only images (PNG, JPEG, GIF, WebP), PDFs and plain text can be uploaded", "files.not_allowed": "You cannot add files to that project"},
                    "input": {"type":"object","required":["name","data"],"properties":{"name":{"type":"string","maxLength":200},"data":{"type":"string","maxLength":5900000},"project":{"type":"string"}},"additionalProperties":false},
                    "output": {"type":"object","required":["id","url"]}},
                "files.info": {"kind": "query", "description": "A file's name, type and size",
                    "input": {"type":"object","required":["id"],"properties":{"id":{"type":"string"}},"additionalProperties":false}, "output": {"type":"object","required":["id"]}},
                "files.download": {"kind": "query", "description": "A file's bytes (base64) with its type; the server turns this into GET /files/{id}",
                    "input": {"type":"object","required":["id"],"properties":{"id":{"type":"string"}},"additionalProperties":false}, "output": {"type":"object","required":["data","type"]}},
                "files.list": {"kind": "query", "description": "The pictures uploaded in one place, newest first: a project's (shared with its members), or your own",
                    "input": {"type":"object","properties":{"project":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":200}},"additionalProperties":false},
                    "output": {"type":"object","required":["files"]}},
                "files.sweep": {"kind": "command", "description": "Remove your own uploads that no page, older version, release, task or comment shows (older than `older_than_days`, default 1)",
                    "input": {"type":"object","properties":{"older_than_days":{"type":"integer","minimum":0,"maximum":365}},"additionalProperties":false},
                    "output": {"type":"object","required":["removed","purged"]}},
                "files.remove": {"kind": "command", "output": {"type":"object"}, "description": "Remove a file that nothing shows (its uploader, or a project owner)",
                    "reasons": {"files.in_use": "Something still shows this file"},
                    "input": {"type":"object","required":["id"],"properties":{"id":{"type":"string"}},"additionalProperties":false}}
            }
        }))
    }
    fn bind(&self, b: &mut Bindings) {
        b.op("files.upload", |tx, i| {
            let bytes = STANDARD.decode(text(&i, "data")).map_err(|_| Error::invalid("data", "is not valid base64"))?;
            if bytes.len() > MAX_BYTES {
                return Err(Error::reason(Category::Invalid, "files.too_big", "That file is larger than 4 MiB"));
            }
            let kind = sniff(&bytes).ok_or_else(|| Error::reason(Category::Invalid, "files.bad_type", "Only images (PNG, JPEG, GIF, WebP), PDFs and plain text can be uploaded"))?;
            let project = i.get("project").and_then(|p| p.as_str()).map(String::from);
            if let Some(p) = &project {
                let ok = tx.call("projects.get", json!({"project": p})).ok().is_some_and(|v| v["can"].as_array().is_some_and(|c| c.iter().any(|x| x == "projects.write")));
                if !ok {
                    return Err(Error::reason(Category::Denied, "files.not_allowed", "You cannot add files to that project"));
                }
            }
            let me = tx.who().subject.clone();
            let now = tx.now();
            let d = tx.create(FILES, json!({"name": clean_name(text(&i, "name")), "type": kind, "size": bytes.len(), "project": project, "owner": me, "created_at": now}))?;
            tx.extension_call("files.store", json!({"action": "put", "id": d.id, "data": i["data"]}))?;
            announce(tx)?;
            Ok(info(&d))
        });
        b.provide("entities.shown", |tx, i| {
            let (mut out, me) = (vec![], tx.who().subject.clone());
            let mut places: std::collections::BTreeMap<String, Option<Value>> = Default::default();
            for id in crate::search::asked(&i, KIND) {
                let Some(d) = tx.get(FILES, id)?.filter(|d| !is_removed(d)) else { continue };
                let place = match d.body["project"].as_str() {
                    None => (text(&d.body, "owner") == me).then(|| crate::search::space_place(crate::spaces::PERSONAL)),
                    Some(p) => match places.get(p) {
                        Some(known) => known.clone(),
                        None => {
                            let place = match tx.call("projects.get", json!({"project": p})) {
                                Ok(project) => Some(crate::search::place_of(&project)),
                                Err(e) if matches!(e.category, Category::NotFound | Category::Denied) => None,
                                Err(e) => return Err(e),
                            };
                            places.insert(p.into(), place.clone());
                            place
                        }
                    },
                };
                if let Some(place) = place {
                    out.push(json!({"type": KIND, "id": id, "label": d.body["name"], "place": place}));
                }
            }
            Ok(json!({"items": out}))
        });
        b.op("files.info", |tx, i| {
            let d = shown(tx, text(&i, "id"))?;
            if !allowed(tx, &d, false) { return Err(Error::not_found("file")); }
            Ok(info(&d))
        });
        b.op("files.list", |tx, i| {
            let me = tx.who().subject.clone();
            let limit = i.get("limit").and_then(|l| l.as_u64()).unwrap_or(60).min(200) as usize;
            let q = match i.get("project").and_then(|p| p.as_str()) {
                Some(p) => {
                    let ok = tx.call("projects.get", json!({"project": p})).ok().is_some_and(|v| v["can"].as_array().is_some_and(|c| c.iter().any(|x| x == "projects.read")));
                    if !ok { return Err(Error::not_found("project")); }
                    Query::new().eq("project", p)
                }
                None => Query::new().eq("owner", me.as_str()).eq("project", Value::Null),
            };
            let q = q.eq("removed_at", Value::Null).desc("created_at").limit(200);
            let (mut files, mut from) = (vec![], Some(0));
            while let Some(at) = from.filter(|_| files.len() <= limit) {
                let page = tx.query(FILES, &q.clone().offset(at))?;
                files.extend(page.items.iter().filter(|d| text(&d.body, "type").starts_with("image/")).map(info));
                from = page.next;
            }
            let more = files.len() > limit;
            files.truncate(limit);
            Ok(json!({"files": files, "more": more}))
        });
        b.op("files.download", |tx, i| {
            let d = shown(tx, text(&i, "id"))?;
            if !allowed(tx, &d, false) { return Err(Error::not_found("file")); }
            let got = tx.extension_call("files.store", json!({"action": "get", "id": d.id}))?;
            Ok(json!({"name": d.body["name"], "type": d.body["type"], "size": d.body["size"], "data": got["data"]}))
        });
        // Keeps `files.uses` (which item shows which file) and, when an item is deleted, removes the files only it showed (ADR 0026).
        // Safe to repeat: row ids come from both ends. A page keeps every file it ever showed, because an older version can be read and
        // brought back for as long as the page is there.
        b.listener("files.track", |tx, d| {
            announce(tx)?;
            // an event may say that several items are gone (a task with its subtasks, the tasks of a project)
            for gone in d.event.data["entities"].as_array().into_iter().flatten().filter(|e| e["removed"] == true && d.event.kind.ends_with(".removed")) {
                let files = let_go(tx, &format!("{}:{}", text(gone, "kind"), text(gone, "id")))?;
                retire_unused(tx, &files, &[d.event.data["project"].clone()], &d.actor)?;
            }
            let l = &d.event.data["refs"];
            let (kind, id) = (text(&l["from"], "type"), text(&l["from"], "id"));
            if l.is_null() || kind.is_empty() || id.is_empty() {
                return Ok(());
            }
            let from_key = format!("{kind}:{id}");
            if d.event.kind.ends_with(".removed") {
                let mut files = let_go(tx, &from_key)?;
                files.extend(strings(&d.event.data["files"]));
                files.sort();
                files.dedup();
                retire_unused(tx, &files, &[d.event.data["project"].clone()], &d.actor)?;
                purge(tx)?;
                return Ok(());
            }
            if kind != "pages.page" {
                let_go(tx, &from_key)?;
            }
            let now_used: Vec<String> = l["to"].as_array().into_iter().flatten().filter(|t| text(t, "type") == "files.file").map(|t| text(t, "id").to_string()).collect();
            hold(tx, &from_key, &now_used)?;
            announce(tx)
        });
        // Asked only for a file that a link was found to show, by the plugin that found it.
        crate::access::keep(b, KIND, |tx, person, id| {
            let Some(d) = tx.get(FILES, id)?.filter(|d| !is_removed(d)) else { return Ok(Value::Null) };
            let own = text(&d.body, "owner") == person.subject;
            let Some(project) = d.body["project"].as_str() else {
                return Ok(if own { crate::access::seen(&[("change", true), ("manage", true)], None) } else { Value::Null });
            };
            // whoever uploaded it looks after it, as long as they see the project
            let may = person.in_project(tx, project)?;
            Ok(may.map_or(Value::Null, |m| crate::access::seen(&[("change", own || m.manage), ("manage", own || m.manage)], Some(("projects.project", project)))))
        });
        b.provide("sharing.item", |tx, i| {
            if text(&i["on"], "type") != "files.file" || i["ask"] != "file" {
                return Ok(Value::Null);
            }
            let Some(d) = tx.get(FILES, text(&i["on"], "id"))? else { return Ok(Value::Null) };
            let got = tx.extension_call("files.store", json!({"action": "get", "id": d.id}))?;
            Ok(json!({"name": d.body["name"], "type": d.body["type"], "size": d.body["size"], "data": got["data"]}))
        });
        // A release shows the files its pages showed, whatever happens to the pages, until the release itself is dropped.
        b.listener("files.releases", |tx, d| {
            let e = &d.event.data;
            // until 0.6.0 releases were kept in Madar; the same one is held in its new place before it is let go of in the old
            let old = d.event.kind == "shares.dropped";
            let from_key = if old { format!("shares.release:{}:{}", text(e, "share"), e["release"]) } else { format!("sharing.release:{}:{}", text(e, "link"), e["release"]) };
            if d.event.kind == "sharing.released" {
                let files: Vec<String> = e["shows"].as_array().into_iter().flatten().filter(|x| text(x, "type") == "files.file").map(|x| text(x, "id").to_string()).collect();
                hold(tx, &from_key, &files)?;
                return announce(tx);
            }
            let places = if old { &e["places"] } else { &e["about"]["places"] };
            let files = let_go(tx, &from_key)?;
            retire_unused(tx, &files, places.as_array().map(Vec::as_slice).unwrap_or_default(), &d.actor)?;
            purge(tx)?;
            Ok(())
        });
        // A deleted project takes its uploads with it, except one that something outside it still shows: that one goes with the last of those.
        b.listener("files.project_gone", |tx, d| {
            for m in all(tx, FILES, Query::new().eq("project", text(&d.event.data, "project")))? {
                if is_removed(&m) || is_unsure(&m) {
                    continue;
                }
                if used(tx, &m.id)? {
                    set(tx, &m, "adrift", json!(true))?;
                } else {
                    retire(tx, &m)?;
                }
            }
            purge(tx)?;
            Ok(())
        });
        b.op("files.sweep", |tx, i| {
            let me = tx.who().subject.clone();
            let cutoff = tx.now() - i.get("older_than_days").and_then(|v| v.as_i64()).unwrap_or(1) * DAY_MS;
            let mut removed = 0;
            for m in all(tx, FILES, Query::new().eq("owner", me.as_str()))? {
                if is_removed(&m) || is_unsure(&m) || m.body["created_at"].as_i64().unwrap_or(0) > cutoff || used(tx, &m.id)? {
                    continue;
                }
                retire(tx, &m)?;
                removed += 1;
            }
            Ok(json!({"removed": removed, "purged": purge(tx)?}))
        });
        b.op("files.remove", |tx, i| {
            let d = shown(tx, text(&i, "id"))?;
            if !allowed(tx, &d, true) { return Err(Error::not_found("file")); }
            if used(tx, &d.id)? {
                return Err(Error::reason(Category::Conflict, "files.in_use", "A page, an older version of one, a release, a task or a comment still shows this file"));
            }
            retire(tx, &d)?;
            Ok(json!({}))
        });
    }
    /// Data version 2: what was uploaded before is marked, because which older versions and releases show it was never recorded.
    fn upgrade(&self, _to: u32, collection: &str, batch: &mut Vec<(String, Value)>, _tx: &mut Tx) -> Result<()> {
        if collection == FILES {
            for (_, b) in batch {
                b["unsure"] = json!(true);
            }
        }
        Ok(())
    }
}

/// The first provider of `files.store`: bytes kept as documents in the Data Port.
pub struct FilesDb;
impl Plugin for FilesDb {
    fn manifest(&self) -> Manifest {
        manifest(json!({
            "id": "@madar/files-db", "version": "0.3.0", "name": "Files in the database", "namespaces": ["files-db"],
            "description": "Keeps uploaded bytes in the database. Swap for a disk or bucket provider for big deployments.",
            "requires": {"extension_points": ["files.store@^1"]},
            "provides": [{"extension_point": "files.store"}],
            "data": {"schema": schema(include_str!("../schema/files-db.json"))}
        }))
    }
    fn bind(&self, b: &mut Bindings) {
        b.provide("files.store", |tx, i| {
            let id = text(&i, "id").to_string();
            match text(&i, "action") {
                "put" => { tx.put(BLOBS, &id, json!({"data": i["data"]}), Expect::Any)?; Ok(json!({})) }
                "get" => Ok(json!({"data": tx.get(BLOBS, &id)?.filter(|d| !d.deleted).map(|d| d.body["data"].clone()).ok_or_else(|| Error::not_found("file"))?})),
                "delete" => { tx.delete(BLOBS, &id)?; Ok(json!({})) }
                _ => Err(Error::invalid("action", "is not put, get or delete")),
            }
        });
    }
}
