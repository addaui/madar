// SPDX-License-Identifier: Apache-2.0
//! Every document says which others it points at, so a backup can show that nothing is missing from it. What points at what is found here by
//! looking for ids in the file itself, not by asking the plugins.

mod support;
use nuah_kernel::Identity;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use support::{inventory::Store, story::*};

/// The index of entities, the comments and the history name items by kind and id, as events do, for plugins they know nothing about. They hold none of them.
const NAMES_ITEMS: [&str; 4] = ["entities.entries", "entities.links", "comments.comments", "history.entries"];
/// Kept under the id of something else, which is what an id found in a text means.
const SAME_ID: [&str; 6] = ["pages.counters", "tasks.counters", "files-db.blobs", "pages.bodies", "prefs.prefs", "appearance.overrides"];

fn strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

fn edges(s: &Store) -> BTreeSet<(String, String, String)> {
    let word = |v: &Value| v.as_str().unwrap().to_string();
    s.live("_refs").map(|(_, r)| (word(&r.body["from"]), word(&r.body["to"]), word(&r.body["as"]))).collect()
}

/// What is wrong with the links recorded in this file.
fn wrong(path: &str) -> Vec<String> {
    let s = Store::open(path);
    let mut out = BTreeSet::new();
    let mut named: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (c, i) in s.docs.keys() {
        if !c.starts_with('_') && !c.starts_with("auth.") && !SAME_ID.contains(&c.as_str()) {
            named.entry(i).or_default().push(c);
        }
        if !c.starts_with('_') {
            let said = s.get("_meta", &format!("refs:{c}")).map(|r| r.body.clone()).unwrap_or_default();
            if said["complete"] != true || said["stated"] != true {
                out.insert(format!("{c}: it was never stated that every link is declared"));
            }
        }
    }
    let edges: BTreeSet<(String, String)> = edges(&s).into_iter().map(|(f, t, _)| (f, t)).collect();
    for ((c, i), row) in s.docs.iter().filter(|((c, _), r)| !r.deleted && !c.starts_with('_') && !NAMES_ITEMS.contains(&c.as_str())) {
        let mut found = vec![];
        strings(&row.body, &mut found);
        for text in found {
            let words = text.split(|x: char| !x.is_ascii_alphanumeric() && x != '-' && x != '_');
            for w in words.chain([text]).filter(|w| *w != i) {
                let Some(places) = named.get(w) else { continue };
                // a release is named `share:number`
                let whole = edges.contains(&(format!("{c}/{i}"), format!("shares.releases/{}", text.trim_start_matches("shares.release:"))));
                if !whole && !places.iter().any(|p| edges.contains(&(format!("{c}/{i}"), format!("{p}/{w}")))) {
                    out.insert(format!("{c}: a document names one of {places:?} and the link is not recorded"));
                }
            }
        }
    }
    out.into_iter().collect()
}

#[test]
fn every_link_in_a_whole_workspace_is_declared() {
    let path = folder().join("madar.db").display().to_string();
    write(&path);
    let wrong = wrong(&path);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn mention(kind: &str, id: &str) -> Value {
    json!({"type": "paragraph", "attrs": {"blockId": "m1"}, "content": [{"type": "entityRef", "attrs": {"kind": kind, "id": id}}]})
}

struct Bench {
    w: World,
    path: String,
    al: Identity,
}
fn bench() -> Bench {
    let path = folder().join("madar.db").display().to_string();
    Bench { w: World::plain(&path, &[]), path, al: who("alice") }
}
impl Bench {
    fn made(&self, op: &str, i: Value) -> String {
        id(&self.w.ok(&self.al, op, i))
    }
    fn edges(&self) -> BTreeSet<(String, String, String)> {
        self.w.settle();
        edges(&Store::open(&self.path))
    }
    #[track_caller]
    fn points(&self, from: (&str, &str), to: (&str, &str), kind: &str) {
        let (from, to) = (format!("{}/{}", from.0, from.1), format!("{}/{}", to.0, to.1));
        let all = self.edges();
        assert!(all.contains(&(from.clone(), to.clone(), kind.into())), "{from} -> {to} as {kind}, among\n{:#?}", all.iter().filter(|e| e.0 == from).collect::<Vec<_>>());
    }
}

#[test]
fn mentions_and_pictures_are_links_wherever_they_are_written() {
    let b = bench();
    let p = b.made("projects.create", json!({"name": "Wiki"}));
    let t = b.made("tasks.create", json!({"project": p, "title": "Fix"}));
    let pic = |n: &str| b.made("files.upload", json!({"name": n, "data": picture(n), "project": p}));
    let (one, two) = (pic("one.png"), pic("two.png"));
    let back = b.made("files.upload", json!({"name": "back.png", "data": picture("back.png")}));
    let text = doc(vec![mention("tasks.task", &t), image("i", &one)]);
    let page = b.made("knowledge.create", json!({"project": p, "title": "Plan", "body": text}));
    let task = b.made("tasks.create", json!({"project": p, "title": "Read", "description": doc(vec![mention("pages.page", &page), image("i", &two)])}));
    let said = b.made("discussion.add", json!({"project": p, "task": t, "body": doc(vec![mention("pages.page", &page)])}));
    b.w.settle();
    let to_page = b.w.ok(&b.al, "entities.backlinks", json!({"kind": "pages.page", "id": page}));
    assert!(to_page.to_string().contains(&said), "a page knows the comment that names it: {to_page}");
    let look = b.made("pages.style_save", json!({"name": "Mine", "settings": {"bg_image": format!("/files/{back}")}}));
    let share = b.made("shares.create_page", json!({"project": p, "page": page}));

    b.points(("pages.pages", &page), ("tasks.tasks", &t), "link");
    b.points(("pages.pages", &page), ("files.files", &one), "link");
    b.points(("tasks.tasks", &task), ("pages.pages", &page), "link");
    b.points(("tasks.tasks", &task), ("files.files", &two), "link");
    b.points(("pages.styles", &look), ("files.files", &back), "link");
    let release = format!("{share}:1");
    b.points(("shares.releases", &release), ("shares.shares", &share), "part_of");
    b.points(("shares.snapshots", &format!("{release}:{page}")), ("shares.releases", &release), "part_of");
    b.points(("shares.snapshots", &format!("{release}:{page}")), ("files.files", &one), "link");
    b.points(("files.uses", &format!("shares.release:{release}>{one}")), ("shares.releases", &release), "link");
    b.points(("files.uses", &format!("shares.release:{release}>{one}")), ("files.files", &one), "retains");
    // a picture taken off the page is held by what remembers its older versions
    b.w.ok(&b.al, "knowledge.update", json!({"project": p, "id": page, "body": doc(vec![para("a", "none")])}));
    assert!(!b.edges().contains(&(format!("pages.pages/{page}"), format!("files.files/{one}"), "link".into())));
    b.points(("files.uses", &format!("pages.page:{page}>{one}")), ("files.files", &one), "retains");
    let wrong = wrong(&b.path);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_mention_of_something_nobody_here_keeps_does_not_stop_the_writing() {
    let b = bench();
    let page = b.made("pages.create", json!({"title": "Odd", "body": doc(vec![mention("shelf.book", "b1"), mention("pages.page", "gone")])}));
    b.points(("pages.pages", &page), ("pages.pages", "gone"), "link");
}

#[test]
fn what_belongs_to_a_page_a_thread_or_a_share_says_so_and_goes_with_it() {
    let b = bench();
    let p = b.made("projects.create", json!({"name": "Wiki"}));
    let page = b.made("knowledge.create", json!({"project": p, "title": "Plan", "body": doc(vec![para("a", "x")])}));
    b.w.ok(&b.al, "knowledge.update", json!({"project": p, "id": page, "body": doc(vec![para("a", "y")])}));
    let t = b.made("tasks.create", json!({"project": p, "title": "Whole"}));
    let part = b.made("tasks.create", json!({"project": p, "title": "Part", "parent": t}));
    let said = b.made("discussion.add", json!({"project": p, "task": t, "body": "one"}));
    let reply = b.made("discussion.add", json!({"project": p, "task": t, "body": "two", "parent": said}));
    b.points(("pages.bodies", &page), ("pages.pages", &page), "part_of");
    b.points(("tasks.tasks", &part), ("tasks.tasks", &t), "part_of");
    b.points(("comments.comments", &reply), ("comments.comments", &said), "part_of");
    assert!(b.edges().iter().any(|(f, to, k)| f.starts_with("pages.body_updates/") && *to == format!("pages.pages/{page}") && k == "part_of"));

    b.w.ok(&b.al, "projects.delete", json!({"project": p}));
    b.w.settle();
    let s = Store::open(&b.path);
    for c in ["pages.pages", "pages.bodies", "pages.body_updates", "pages.versions", "tasks.tasks", "comments.comments", "projects.members", "files.uses"] {
        assert_eq!(s.live(c).count(), 0, "{c}");
    }
    assert!(edges(&s).iter().all(|(f, ..)| !f.starts_with("pages.") && !f.starts_with("tasks.") && !f.starts_with("comments.")), "their links are gone too");
}

/// A plugin that forgets this makes every backup of Madar unproved again.
#[test]
fn every_plugin_that_madar_offers_states_its_links() {
    let mut out = vec![];
    for p in madar_plugins::distribution(madar_plugins::profile_test(&[])).catalog.0 {
        let m = p.manifest();
        for c in &m.data.collections {
            if !m.data.information.get(c).is_some_and(|i| i.complete) {
                out.push(format!("{}: {c}", m.id));
            }
        }
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}
