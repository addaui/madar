// SPDX-License-Identifier: Apache-2.0
//! One search over what every plugin keeps. Madar's part only says it in Madar's words: tasks, pages and files answer for themselves, so it
//! needs neither projects nor Spaces.

mod support;
use madar_plugins::*;
use nuah_kernel::*;
use rusqlite::Connection;
use serde_json::{json, Value};
use support::{inventory::Store, story::*};

fn new_path() -> String {
    folder().join("madar.db").display().to_string()
}
fn titles(v: &Value) -> Vec<String> {
    let mut t: Vec<String> = v["items"].as_array().unwrap().iter().map(|x| x["title"].as_str().unwrap().to_string()).collect();
    t.sort();
    t
}
fn files(w: &World, who: &Identity, q: &str) -> Vec<String> {
    titles(&w.ok(who, "search.query", json!({"q": q, "kinds": ["file"]})))
}

#[test]
fn search_knows_the_index_and_no_other_plugin() {
    let m = full_catalog().0.iter().map(|p| p.manifest()).find(|m| m.id == "@madar/search").unwrap();
    assert_eq!(m.requires.plugins, ["@nuah/entities"]);
    assert_eq!(m.requires.capabilities, ["call:@nuah/entities:entities.find"]);
}

#[test]
fn a_file_is_found_by_its_name_by_who_may_open_it_and_not_once_it_is_removed() {
    let w = World::plain(&new_path(), &[]);
    let (al, bo, cy) = (who("alice"), who("bob"), who("cyd"));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Home"})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "viewer"}));
    let ours = id(&w.ok(&al, "files.upload", json!({"name": "zebra-crossing.png", "data": picture("a"), "project": p})));
    w.ok(&al, "files.upload", json!({"name": "zebra-secret.png", "data": picture("b")}));
    w.settle();
    assert_eq!(files(&w, &al, "zebra"), ["zebra-crossing.png", "zebra-secret.png"]);
    assert_eq!(files(&w, &bo, "zebra"), ["zebra-crossing.png"]);
    assert!(files(&w, &cy, "zebra").is_empty());
    let one = w.ok(&bo, "search.query", json!({"q": "crossing", "kinds": ["file"]}))["items"][0].clone();
    assert_eq!((&one["kind"], &one["id"], &one["project"], &one["project_name"]), (&json!("file"), &json!(ours), &json!(p), &json!("Home")));
    assert!(titles(&w.ok(&al, "search.query", json!({"q": "zebra"}))).is_empty(), "who does not ask for files gets what they always got");

    w.ok(&al, "projects.unshare", json!({"project": p, "subject": "bob"}));
    assert!(files(&w, &bo, "zebra").is_empty());
    w.ok(&al, "files.remove", json!({"id": ours}));
    assert_eq!(files(&w, &al, "zebra"), ["zebra-secret.png"], "at once, whatever the index has heard");
    w.settle();
    assert_eq!(files(&w, &al, "zebra"), ["zebra-secret.png"]);
}

#[test]
fn a_file_that_comes_back_is_found_again() {
    let path = new_path();
    let w = World::plain(&path, &[]);
    let al = who("alice");
    let f = id(&w.ok(&al, "files.upload", json!({"name": "zebra.png", "data": picture("a")})));
    let page = id(&w.ok(&al, "pages.create", json!({"title": "P", "body": doc(vec![image("i", &f)])})));
    w.settle();
    w.ok(&al, "pages.delete", json!({"id": page}));
    w.settle();
    assert!(files(&w, &al, "zebra").is_empty());
    assert_eq!(Store::open(&path).live("entities.entries").count(), 0, "the index let go of it too");
    w.ok(&al, "pages.create", json!({"title": "Q", "body": doc(vec![image("i", &f)])}));
    w.settle();
    assert_eq!(files(&w, &al, "zebra"), ["zebra.png"]);
}

/// What was uploaded before files told of themselves becomes findable with the first work that happens afterwards.
#[test]
fn files_from_before_become_findable() {
    let path = new_path();
    let (al, bo) = (who("alice"), who("bob"));
    let w = World::plain(&path, &[]);
    for n in 0..60 {
        w.ok(&al, "files.upload", json!({"name": format!("zebra-{n}.png"), "data": picture("a")}));
    }
    w.settle();
    drop(w);
    // as an older version left it
    let c = Connection::open(&path).unwrap();
    assert_eq!(c.execute("UPDATE docs SET body=json_remove(body, '$.announced') WHERE collection='files.files'", []).unwrap(), 60);
    assert_eq!(c.execute("DELETE FROM docs WHERE collection='entities.entries'", []).unwrap(), 60);
    drop(c);
    let w = World::plain(&path, &[]);
    assert!(files(&w, &al, "zebra").is_empty());
    w.ok(&bo, "pages.create", json!({"title": "Something of bob's"}));
    w.settle();
    w.ok(&bo, "pages.create", json!({"title": "And more"}));
    w.settle();
    assert_eq!(w.ok(&al, "search.query", json!({"q": "zebra", "kinds": ["file"], "limit": 50}))["items"].as_array().unwrap().len(), 50);
    assert_eq!(Store::open(&path).live("entities.entries").filter(|(_, r)| r.body["kind"] == "files.file").count(), 60);
    assert!(files(&w, &bo, "zebra").is_empty(), "whoever's work it came with, each stays its owner's");
}

/// Found while splitting: search left out what a Space had switched off, and the list of what refers to an item still named it.
#[test]
fn what_a_space_switched_off_is_not_named_by_what_refers_to_an_item() {
    let w = World::plain(&new_path(), &[]);
    let al = who("alice");
    let s = id(&w.ok(&al, "spaces.create", json!({"name": "Crew"})));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Home", "space": s})));
    let page = id(&w.ok(&al, "pages.create", json!({"title": "Target"})));
    let text = doc(vec![json!({"type": "paragraph", "attrs": {"blockId": "r"}, "content": [{"type": "entityRef", "attrs": {"kind": "pages.page", "id": page, "label": "it"}}]})]);
    w.ok(&al, "tasks.create", json!({"project": p, "title": "Zebra", "description": text}));
    w.settle();
    let back = |w: &World| w.ok(&al, "refs.mine", json!({"kind": "pages.page", "id": page}))["links"].as_array().unwrap().len();
    assert_eq!(back(&w), 1);
    w.ok(&al, "spaces.set_features", json!({"space": s, "features": ["@madar/pages"]}));
    assert_eq!(back(&w), 0);
}

/// A plugin that is off cannot say who may see its items, so none of them is shown.
#[test]
fn the_items_of_a_plugin_that_is_off_are_not_shown() {
    let path = new_path();
    let al = who("alice");
    let w = World::plain(&path, &[]);
    w.ok(&al, "files.upload", json!({"name": "zebra.png", "data": picture("a")}));
    w.ok(&al, "pages.create", json!({"title": "Zebra page"}));
    w.settle();
    drop(w);
    let mut p = profile_test(&[]);
    p.enabled.retain(|e| !["@nuah/db-memory", "@madar/files", "@madar/files-db", "@madar/shares"].contains(&e.as_str()));
    p.enabled.push("@nuah/db-sqlite".into());
    p.settings.insert("@nuah/db-sqlite".into(), json!({"path": path}));
    p.grants.remove("@madar/files");
    let c = Core::start(&distribution_with(p, vec![std::sync::Arc::new(nuah_adapters::TestClock(nuah_adapters::FixedClock::at(1_800_000_000_000))), std::sync::Arc::new(nuah_adapters::TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"));
    let ask = |kinds: Value| titles(&c.call_as(&al, "search.query", json!({"q": "zebra", "kinds": kinds}), None).unwrap().output);
    assert_eq!(ask(json!(["page"])), ["Zebra page"]);
    assert!(ask(json!(["file"])).is_empty());
}
