// SPDX-License-Identifier: Apache-2.0
//! Reads what is stored straight from a Madar SQLite file. It uses no Madar or Nuah code, so what it reports cannot repeat a mistake of
//! the program it checks. `facts` says what the file holds in people's words (names, not ids); `differences` compares two files document
//! by document.

use base64::{engine::general_purpose::STANDARD, Engine};
use loro::{Frontiers, LoroDoc, LoroValue};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub rev: i64,
    pub changed_at: i64,
    pub deleted: bool,
    pub owner: String,
    pub body: Value,
}

pub struct Store {
    pub docs: BTreeMap<(String, String), Row>,
    pub changes: BTreeMap<i64, Value>,
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn unb64(v: &Value) -> Vec<u8> {
    STANDARD.decode(v.as_str().expect("base64 text")).expect("base64")
}

impl Store {
    pub fn open(path: &str) -> Store {
        let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open read-only");
        let mut st = c.prepare("SELECT collection, id, rev, changed_at, deleted, owner, body FROM docs").unwrap();
        let docs = st
            .query_map([], |r| {
                let body: String = r.get(6)?;
                Ok(((r.get(0)?, r.get(1)?), Row { rev: r.get(2)?, changed_at: r.get(3)?, deleted: r.get::<_, i64>(4)? != 0, owner: r.get(5)?, body: serde_json::from_str(&body).unwrap() }))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let mut st = c.prepare("SELECT seq, record FROM changes").unwrap();
        let changes = st.query_map([], |r| Ok((r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?).unwrap()))).unwrap().map(|r| r.unwrap()).collect();
        Store { docs, changes }
    }

    pub fn all<'a>(&'a self, collection: &'a str) -> impl Iterator<Item = (&'a str, &'a Row)> {
        self.docs.iter().filter(move |((c, _), _)| c == collection).map(|((_, i), r)| (i.as_str(), r))
    }
    pub fn live<'a>(&'a self, collection: &'a str) -> impl Iterator<Item = (&'a str, &'a Row)> {
        self.all(collection).filter(|(_, r)| !r.deleted)
    }
    pub fn get(&self, collection: &str, id: &str) -> Option<&Row> {
        self.docs.get(&(collection.to_string(), id.to_string())).filter(|r| !r.deleted)
    }

    fn named(&self, collection: &str, id: &Value, field: &str) -> Value {
        let Some(id) = id.as_str() else { return Value::Null };
        self.get(collection, id).map(|r| r.body[field].clone()).unwrap_or_else(|| json!(format!("? {id}")))
    }
    fn person(&self, id: &Value) -> Value {
        self.named("auth.accounts", id, "username")
    }
    fn project(&self, id: &Value) -> Value {
        self.named("projects.projects", id, "name")
    }

    /// A page's body rebuilt from its snapshot and every update after it.
    pub fn replay(&self, page: &str) -> LoroDoc {
        let d = LoroDoc::new();
        d.import(&unb64(&self.get("pages.bodies", page).expect("a body").body["snapshot"])).expect("snapshot");
        let mut ups: Vec<&Row> = self.live("pages.body_updates").map(|(_, r)| r).filter(|r| r.body["key"] == page).collect();
        ups.sort_by_key(|r| r.body["seq"].as_i64());
        for u in ups {
            d.import(&unb64(&u.body["update"])).expect("update");
        }
        d
    }

    /// The text lines and the picture names of a document given as JSON.
    fn read_json(&self, v: &Value) -> (Vec<String>, Vec<Value>) {
        fn go(v: &Value, lines: &mut Vec<String>, pics: &mut Vec<String>) {
            let mut line = String::new();
            for c in v["content"].as_array().into_iter().flatten() {
                match c["text"].as_str() {
                    Some(t) => line += t,
                    None => go(c, lines, pics),
                }
            }
            if !line.is_empty() {
                lines.push(line);
            }
            if let Some(src) = v["attrs"]["src"].as_str() {
                pics.push(src.to_string());
            }
        }
        let (mut l, mut p) = (vec![], vec![]);
        go(v, &mut l, &mut p);
        (l, p.iter().map(|u| self.picture(u)).collect())
    }
    /// The same of a Loro document at its present point.
    fn read_live(&self, d: &LoroDoc) -> (Vec<String>, Vec<Value>) {
        fn go(v: &LoroValue, lines: &mut Vec<String>, pics: &mut Vec<String>) {
            let LoroValue::Map(m) = v else { return };
            if let Some(LoroValue::Map(a)) = m.get("attributes") {
                if let Some(LoroValue::String(u)) = a.get("src") {
                    pics.push(u.to_string());
                }
            }
            let mut line = String::new();
            if let Some(LoroValue::List(l)) = m.get("children") {
                for c in l.iter() {
                    match c {
                        LoroValue::String(t) => line += t,
                        other => go(other, lines, pics),
                    }
                }
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }
        let (mut l, mut p) = (vec![], vec![]);
        go(&d.get_map("doc").get_deep_value(), &mut l, &mut p);
        (l, p.iter().map(|u| self.picture(u)).collect())
    }
    /// A picture by the name it was uploaded with, or what is wrong with it.
    fn picture(&self, url: &str) -> Value {
        let Some(id) = url.strip_prefix("/files/") else { return json!(url) };
        match (self.get("files.files", id), self.get("files-db.blobs", id)) {
            (Some(f), Some(_)) => f.body["name"].clone(),
            (Some(f), None) => json!(format!("{} without its bytes", s(&f.body, "name"))),
            _ => json!(format!("missing file {id}")),
        }
    }

    pub fn facts(&self) -> Value {
        let mut f = Map::new();
        let by = |rows: Vec<(String, Value)>| -> Value {
            let n = rows.len();
            let m: Map<String, Value> = rows.into_iter().collect();
            assert_eq!(m.len(), n, "two things of the made-up data share a name");
            Value::Object(m)
        };
        let list = |mut v: Vec<Value>| -> Value {
            v.sort_by_key(|x| x.to_string());
            Value::Array(v)
        };
        f.insert("people".into(), by(self.live("auth.accounts").map(|(_, r)| (s(&r.body, "username").into(), r.body["roles"].clone())).collect()));
        let space_name = |id: &Value| if id == "default" { json!("personal") } else { self.named("spaces.spaces", id, "name") };
        f.insert("spaces".into(), by(self.live("spaces.spaces").map(|(id, r)| {
            let members = by(self.live("spaces.members").filter(|(_, m)| m.body["space"] == id).map(|(_, m)| (self.person(&m.body["subject"]).as_str().unwrap().into(), m.body["access_level"].clone())).collect());
            (s(&r.body, "name").into(), json!({"created_by": self.person(&r.body["created_by"]), "members": members}))
        }).collect()));
        f.insert("projects".into(), by(self.live("projects.projects").map(|(id, r)| {
            let members = by(self.live("projects.members").filter(|(_, m)| m.body["project"] == id).map(|(_, m)| (self.person(&m.body["subject"]).as_str().unwrap().into(), m.body["access_level"].clone())).collect());
            let next = |c: &str| self.get(c, id).map(|d| d.body["next"].clone()).unwrap_or(Value::Null);
            (s(&r.body, "name").into(), json!({"key": r.body["key"], "space": space_name(&r.body["space"]), "created_by": self.person(&r.body["created_by"]), "members": members,
                "columns": r.body["statuses"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect::<Vec<_>>(), "next_task": next("tasks.counters"), "next_page": next("pages.counters"),
                "labels": list(self.live("tasks.labels").filter(|(_, l)| l.body["project"] == id).map(|(_, l)| l.body["name"].clone()).collect())}))
        }).collect()));
        f.insert("tasks".into(), by(self.live("tasks.tasks").map(|(_, r)| {
            let b = &r.body;
            (format!("{} #{}", s(b, "title"), b["number"]), json!({"project": self.project(&b["project"]), "status": b["status"], "archived": b["archived"], "assignee": self.person(&b["assignee"]), "created_by": self.person(&b["created_by"]),
                "priority": b["priority"], "due": b["due"], "parent": self.named("tasks.tasks", &b["parent"], "title"), "labels": b["labels"].as_array().unwrap().iter().map(|l| self.named("tasks.labels", l, "name")).collect::<Vec<_>>(),
                "custom": b["custom"], "done": !b["completed_at"].is_null(), "repeat": b["repeat"], "description": self.read_json(&b["description"]).0}))
        }).collect()));
        // kept by Madar itself until 0.6.0, by the plugin for comments on anything since: a person sees the same either way
        let mut comments: Vec<(&str, &Row)> = self.live("discussion.comments").chain(self.live("comments.comments")).collect();
        comments.sort_by_key(|(id, r)| (r.body["at"].as_i64(), id.to_string()));
        f.insert("comments".into(), Value::Array(comments.iter().enumerate().map(|(n, (_, r))| {
            let b = &r.body;
            let (kind, on) = match b["on"].as_str().and_then(|o| o.split_once(':')) {
                Some((kind, id)) => (kind.to_string(), json!(id)),
                None if b["task"].is_string() => ("tasks.task".into(), b["task"].clone()),
                None => ("pages.page".into(), b["page"].clone()),
            };
            let answers = self.named(if b["on"].is_null() { "discussion.comments" } else { "comments.comments" }, &b["parent"], "body");
            let block = if b["on"].is_null() { &b["block"] } else { &b["place"] };
            json!({"on": if kind == "tasks.task" { self.named("tasks.tasks", &on, "title") } else { self.named("pages.pages", &on, "title") }, "text": b["body"], "author": self.person(&b["author"]), "same_moment_as_the_one_before": n > 0 && comments[n - 1].1.body["at"] == b["at"],
                "answers": answers, "replies": b["reply_count"], "block": block})
        }).collect()));
        f.insert("pages".into(), by(self.live("pages.pages").map(|(id, r)| {
            let b = &r.body;
            let d = self.replay(id);
            let (text, pictures) = self.read_live(&d);
            assert_eq!((&text, &pictures), (&self.read_json(&b["body"]).0, &self.read_json(&b["body"]).1), "the plain copy of {} differs from its live document", s(b, "title"));
            let mut vs: Vec<&Row> = self.live("pages.versions").map(|(_, v)| v).filter(|v| v.body["key"] == id).collect();
            vs.sort_by_key(|v| v.body["at"].as_i64());
            let versions: Vec<Value> = vs.iter().map(|v| {
                let at = d.fork_at(&Frontiers::decode(&unb64(&v.body["frontiers"])).unwrap()).unwrap();
                let (text, pictures) = self.read_live(&at);
                json!({"title": v.body["title"], "name": v.body["name"], "by": self.person(&v.body["by"]), "text": text, "pictures": pictures})
            }).collect();
            (s(b, "title").into(), json!({"project": self.project(&b["project"]), "owner": self.person(&b["owner"]), "number": b["number"], "parent": self.named("pages.pages", &b["parent"], "title"), "tags": b.get("tags").cloned().unwrap_or(json!([])),
                "text": text, "pictures": pictures, "background": b["settings"]["bg_image"].as_str().map(|u| self.picture(u)), "versions": versions}))
        }).collect()));
        f.insert("styles".into(), by(self.live("pages.styles").map(|(_, r)| (s(&r.body, "name").into(), json!({"owner": self.person(&r.body["owner"]), "background": r.body["settings"]["bg_image"].as_str().map(|u| self.picture(u))}))).collect()));
        f.insert("files".into(), by(self.live("files.files").map(|(id, r)| {
            let bytes = self.get("files-db.blobs", id).map(|b| unb64(&b.body["data"]));
            (s(&r.body, "name").into(), json!({"type": r.body["type"], "size": r.body["size"], "stored_size": bytes.as_ref().map(|b| b.len()), "sha256": bytes.as_ref().map(|b| sha(b)), "owner": self.person(&r.body["owner"]), "project": self.project(&r.body["project"])}))
        }).collect()));
        f.insert("bytes_without_a_file".into(), json!(self.live("files-db.blobs").filter(|(id, _)| self.get("files.files", id).is_none()).count()));
        f.insert("shares".into(), list(self.live("sharing.links").map(|(id, r)| {
            let b = &r.body;
            let (on, item) = s(b, "on").split_once(':').unwrap();
            let mut rel: Vec<(i64, Value)> = self.live("sharing.releases").filter(|(_, x)| x.body["link"] == id).map(|(_, x)| {
                let n = x.body["number"].as_i64().unwrap();
                let mut items: Vec<Value> = self.live("sharing.snapshots").filter(|(_, p)| p.body["release"] == format!("{id}:{n}")).map(|(_, p)| {
                    let (text, pictures) = self.read_json(&p.body["part"]["data"]["body"]);
                    json!({"title": p.body["part"]["about"]["title"], "text": text, "pictures": pictures})
                }).collect();
                items.sort_by_key(|x| x["title"].to_string());
                assert_eq!(x.body["count"], json!(items.len()), "a release keeps as many pages as it says");
                (n, Value::Array(items))
            }).collect();
            rel.sort_by_key(|x| x.0);
            json!({"kind": if on == "spaces.space" { "space" } else { "page" }, "of": if on == "spaces.space" { space_name(&json!(item)) } else { self.named("pages.pages", &json!(item), "title") }, "audience": b["audience"], "pin": b["pin"].as_str().map(|p| if p.starts_with("$argon2id$") { "kept as a hash" } else { "readable" }), "mode": b["mode"], "shows": b["release"],
                "subdomain": b["name"], "children": on == "spaces.space" || b["options"]["children"] == true, "by": self.person(&b["created_by"]), "people": b["people"].as_array().unwrap().iter().map(|p| self.person(&p["subject"])).collect::<Vec<_>>(),
                "releases": rel.into_iter().map(|(n, i)| (n.to_string(), i)).collect::<Map<_, _>>()})
        }).collect()));
        f.insert("notifications".into(), list(self.live("inbox.messages").map(|(_, r)| json!({"to": self.person(&r.body["to"]), "about": self.named("tasks.tasks", &r.body["link"]["task"], "title"), "read": r.body["read"]})).collect()));
        let mut audit: BTreeMap<String, u64> = BTreeMap::new();
        // kept by Madar itself until 0.6.0, by the plugin for the history of anything since
        for (_, r) in self.live("audit.entries").chain(self.live("history.entries")) {
            let project = r.body["in"].as_str().and_then(|x| x.split_once(':')).map_or(r.body["project"].clone(), |(_, id)| json!(id));
            *audit.entry(format!("{} by {} in {}", s(&r.body, "kind"), self.person(&r.body["actor"]).as_str().unwrap_or("?"), self.project(&project).as_str().unwrap_or("?"))).or_default() += 1;
        }
        f.insert("history".into(), json!(audit));
        // what was deleted stays known as deleted: how many of each kind
        let mut gone: BTreeMap<&str, u64> = BTreeMap::new();
        for ((c, id), r) in &self.docs {
            // what was handed over was not removed
            let now = match c.as_str() { "discussion.comments" => "comments.comments", "shares.shares" => "sharing.links", c => c };
            let moved = c != now && self.docs.keys().any(|(c, i)| c == now && i == id);
            let c = now;
            if r.deleted && !moved && ["projects.", "spaces.", "tasks.tasks", "pages.pages", "comments.", "files.files", "files-db.", "sharing.links"].iter().any(|p| c.starts_with(p)) {
                *gone.entry(c).or_default() += 1;
            }
        }
        f.insert("deleted".into(), json!(gone));
        Value::Object(f)
    }
}

/// Every place two JSON values differ, as `path: expected X, found Y`.
pub fn unlike(path: &str, want: &Value, got: &Value, out: &mut Vec<String>) {
    match (want, got) {
        (Value::Object(a), Value::Object(b)) => {
            for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                unlike(&format!("{path}/{k}"), a.get(k).unwrap_or(&json!("(nothing)")), b.get(k).unwrap_or(&json!("(nothing)")), out);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (n, (x, y)) in a.iter().zip(b).enumerate() {
                unlike(&format!("{path}/{n}"), x, y, out);
            }
        }
        _ if want == got => {}
        _ => out.push(format!("{path}: expected {want}, found {got}")),
    }
}

/// What a second file (a migrated or restored copy) changed. `may_change` names collections whose documents are allowed to differ, which the
/// caller must justify; everything else has to be the same, tombstones, revisions and change numbers included.
pub fn differences(before: &Store, after: &Store, may_change: &[&str]) -> Vec<String> {
    let mut out = vec![];
    let skip = |c: &str| may_change.iter().any(|m| c == *m || (m.ends_with('/') && c.starts_with(m)));
    for (k, was) in before.docs.iter().filter(|(k, _)| !skip(&k.0)) {
        match after.docs.get(k) {
            None => out.push(format!("{} {} is gone without a trace", k.0, k.1)),
            Some(now) if now != was => out.push(format!("{} {} changed", k.0, k.1)),
            _ => {}
        }
    }
    out.extend(after.docs.keys().filter(|k| !skip(&k.0) && !before.docs.contains_key(k)).map(|k| format!("{} {} is new", k.0, k.1)));
    for (n, was) in &before.changes {
        if after.changes.get(n) != Some(was) {
            out.push(format!("change {n} differs"));
        }
    }
    out
}
