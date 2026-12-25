// SPDX-License-Identifier: Apache-2.0
//! What people must be able to count on when plugins work together: a deleted project leaves nothing behind; what is derived can be made
//! again and says the same; a changed role changes what is shown at once; a plugin that is off takes nothing with it.

mod support;
use madar_plugins::*;
use nuah_kernel::*;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use support::{inventory::Store, story::*};

const DAY: i64 = 86_400_000;

fn new_path() -> String {
    folder().join("madar.db").display().to_string()
}
fn reference(kind: &str, to: &str) -> Value {
    doc(vec![json!({"type": "paragraph", "attrs": {"blockId": "r"}, "content": [{"type": "text", "text": "see "}, {"type": "entityRef", "attrs": {"kind": kind, "id": to, "label": "it"}}]})])
}
/// Rows that still name the project, by collection. `_` collections are Nuah's own.
fn left_of(s: &Store, project: &str) -> Vec<String> {
    s.docs.iter().filter(|((c, _), r)| !c.starts_with('_') && !r.deleted && r.body.to_string().contains(project)).map(|((c, i), _)| format!("{c} {i}")).collect()
}

#[test]
fn a_deleted_project_leaves_nothing_behind() {
    let path = new_path();
    let w = World::plain(&path, &[]);
    let (al, bo) = (who("alice"), who("bob"));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Attic"})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let files: Vec<String> = ["page.png", "task.png", "sub.png", "comment.png", "reply.png"].iter().map(|n| id(&w.ok(&al, "files.upload", json!({"name": n, "data": picture(n), "project": p})))).collect();
    let pic = |n: usize| doc(vec![para("a", "words"), image("i", &files[n])]);
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Old", "body": pic(0)})));
    w.clock.advance(DAY);
    w.ok(&al, "knowledge.update", json!({"project": p, "id": page, "body": doc(vec![para("a", "later")])}));
    w.ok(&al, "knowledge.create", json!({"project": p, "title": "Below", "parent": page, "body": doc(vec![para("a", "more")])}));
    let task = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "Big", "description": pic(1), "assignee": "bob"})));
    w.ok(&al, "tasks.create", json!({"project": p, "title": "Small", "parent": task, "description": pic(2)}));
    w.ok(&al, "tasks.labels.create", json!({"project": p, "name": "red", "color": "#ff0000"}));
    let c = id(&w.ok(&bo, "discussion.add", json!({"project": p, "task": task, "body": pic(3)})));
    w.ok(&al, "discussion.add", json!({"project": p, "task": task, "parent": c, "body": pic(4)}));
    let live = id(&w.ok(&al, "shares.create_page", json!({"project": p, "page": page, "mode": "live"})));
    w.settle();
    assert!(w.public("shares.open", json!({"id": live})).is_ok());
    assert_eq!(w.ok(&al, "search.query", json!({"q": "words"}))["items"].as_array().unwrap().len(), 2, "the two tasks");

    w.ok(&al, "projects.delete", json!({"project": p}));
    assert!(w.public("shares.open", json!({"id": live})).is_err(), "not even for a moment");
    w.settle();
    let s = Store::open(&path);
    for c in ["pages.pages", "pages.bodies", "pages.body_updates", "pages.versions", "pages.counters", "tasks.tasks", "tasks.labels", "tasks.counters", "comments.comments", "history.entries", "projects.members", "entities.entries", "entities.links", "files.uses"] {
        assert_eq!(s.live(c).map(|(i, r)| format!("{i} {}", r.body)).collect::<Vec<_>>(), Vec::<String>::new(), "{c}");
    }
    assert!(w.ok(&al, "search.query", json!({"q": "words"}))["items"].as_array().unwrap().is_empty());
    for f in &files {
        assert!(w.call(&al, "files.info", json!({"id": f})).is_err(), "out of sight");
    }
    w.clock.advance(31 * DAY);
    let other = id(&w.ok(&al, "pages.create", json!({"title": "Other"})));
    w.ok(&al, "pages.delete", json!({"id": other}));
    w.settle();
    let s = Store::open(&path);
    assert_eq!((s.live("files.files").count(), s.live("files-db.blobs").count()), (0, 0));
    // the share itself and bob's message are their people's own
    let left = left_of(&s, &p);
    assert!(left.iter().all(|l| l.starts_with("sharing.links ") || l.starts_with("inbox.messages ")), "{left:?}");
}

/// Up to 0.3.0 the pages of a deleted project stayed in the file, and a live share kept showing them.
#[test]
fn a_page_left_over_from_a_deleted_project_is_not_shown_by_its_share() {
    let path = new_path();
    let al = who("alice");
    let w = World::plain(&path, &[]);
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Gone"})));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Secret", "body": doc(vec![para("a", "words")])})));
    let live = id(&w.ok(&al, "shares.create_page", json!({"project": p, "page": page, "mode": "live"})));
    w.settle();
    drop(w);
    let c = Connection::open(&path).unwrap();
    assert_eq!(c.execute("UPDATE docs SET deleted=1 WHERE collection='projects.projects' AND id=?1", [&p]).unwrap(), 1);
    drop(c);
    let w = World::plain(&path, &[]);
    assert!(Store::open(&path).get("pages.pages", &page).is_some(), "left over");
    let got = w.public("shares.open", json!({"id": live}));
    assert!(got.is_err(), "{got:?}");
}

type Derived = BTreeMap<(String, String), Value>;
fn derived(path: &str) -> Derived {
    let of = ["entities.entries", "entities.links", "history.entries", "inbox.messages", "files.uses"];
    Store::open(path).docs.into_iter().filter(|((c, _), r)| of.contains(&c.as_str()) && !r.deleted).map(|(k, r)| (k, r.body)).collect()
}

/// Every event is delivered at least once, so perhaps twice; and what is derived can be thrown away and made again.
#[test]
fn hearing_everything_again_changes_nothing_and_a_lost_index_comes_back_the_same() {
    let path = new_path();
    let (al, bo) = (who("alice"), who("bob"));
    let w = World::plain(&path, &[]);
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Home"})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "Fix the tap", "assignee": "bob"})));
    let u = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "Paint", "assignee": "bob"})));
    let f = id(&w.ok(&al, "files.upload", json!({"name": "a.png", "data": picture("a"), "project": p})));
    let pg = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": reference("tasks.task", &t)})));
    w.ok(&al, "knowledge.create", json!({"project": p, "title": "Photo", "body": doc(vec![image("i", &f)])}));
    w.ok(&bo, "tasks.update", json!({"project": p, "id": t, "status": "done"}));
    w.ok(&bo, "discussion.add", json!({"project": p, "page": pg, "body": "Nice"}));
    w.settle();
    w.ok(&bo, "inbox.read", json!({}));
    w.ok(&al, "tasks.update", json!({"project": p, "id": u, "assignee": "alice"}));
    w.settle();
    let backlinks = |w: &World| w.ok(&al, "refs.to", json!({"project": p, "kind": "tasks.task", "id": t}))["links"].clone();
    assert_eq!(backlinks(&w).as_array().unwrap().len(), 1);
    drop(w);
    let before = derived(&path);
    for c in ["entities.entries", "entities.links", "history.entries", "inbox.messages", "files.uses"] {
        assert!(before.keys().any(|(k, _)| k == c), "{c} holds something to compare");
    }

    // heard again, with everything in place
    let sql = |q: &str| Connection::open(&path).unwrap().execute(q, []).unwrap();
    assert!(sql("UPDATE docs SET body='{\"seq\":0}' WHERE collection='_cursors'") >= 9);
    let w = World::plain(&path, &[]);
    w.settle();
    assert_eq!(w.ok(&bo, "inbox.list", json!({}))["unread"], 0, "what was read stays read");
    drop(w);
    assert_eq!(derived(&path), before);

    // the index thrown away and made again from what happened
    assert!(sql("DELETE FROM docs WHERE collection IN ('entities.entries','entities.links')") > 0);
    sql("UPDATE docs SET body='{\"seq\":0}' WHERE collection='_cursors' AND id LIKE '@nuah/entities:%'");
    let w = World::plain(&path, &[]);
    w.settle();
    assert_eq!(backlinks(&w).as_array().unwrap().len(), 1);
    assert_eq!(w.ok(&bo, "search.query", json!({"q": "Paint"}))["items"].as_array().unwrap().len(), 1);
    drop(w);
    assert_eq!(derived(&path), before);
}

#[test]
fn who_is_let_out_or_gets_another_role_sees_the_change_at_once() {
    let w = World::plain(&new_path(), &[]);
    let (al, bo) = (who("alice"), who("bob"));
    let sp = id(&w.ok(&al, "spaces.create", json!({"name": "Crew"})));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Home", "space": sp})));
    let share = |role: &str| w.ok(&al, "spaces.share", json!({"space": sp, "subject": "bob", "role": role}));
    share("member");
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "Zebra", "assignee": "bob"})));
    let pg = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Zebra notes", "body": reference("tasks.task", &t)})));
    w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": "hello"}));
    w.settle();
    let sources = || {
        let f = w.ok(&bo, "timeline.feed", json!({"project": p, "target": {"type": "tasks.task", "id": t}}));
        let mut s: Vec<String> = f["items"].as_array().unwrap().iter().map(|x| x["source"].as_str().unwrap().into()).collect();
        s.sort();
        s.dedup();
        s
    };
    assert_eq!(sources(), ["discussion"]);
    share("admin");
    assert_eq!(sources(), ["audit", "discussion"]);
    share("viewer");
    assert_eq!(sources(), ["discussion"]);
    assert!(w.call(&bo, "audit.list", json!({"project": p})).is_err());
    assert_eq!(w.ok(&bo, "search.query", json!({"q": "zebra"}))["items"].as_array().unwrap().len(), 2);

    w.ok(&al, "spaces.unshare", json!({"space": sp, "subject": "bob"}));
    let found = w.ok(&bo, "search.query", json!({"q": "zebra"}));
    assert!(!found.to_string().contains("Zebra") && found["items"].as_array().unwrap().is_empty(), "{found}");
    for (op, i) in [("tasks.my", json!({})), ("tasks.focus", json!({})), ("pages.tasks", json!({})), ("projects.list", json!({}))] {
        let got = w.ok(&bo, op, i).to_string();
        assert!(!got.contains("Zebra") && !got.contains(&p), "{op}: {got}");
    }
    for (op, i) in [("refs.to", json!({"project": p, "kind": "tasks.task", "id": t})), ("timeline.feed", json!({"project": p, "target": {"type": "pages.page", "id": pg}})), ("knowledge.get", json!({"project": p, "id": pg})), ("export.project", json!({"project": p}))] {
        assert_eq!(w.call(&bo, op, i).unwrap_err().category, Category::NotFound, "{op}");
    }
}

fn world_without(path: &str, off: &[&str]) -> Core {
    let mut p = profile_test(&[("@madar/quota", json!({"max_tasks": 1}))]);
    p.enabled.retain(|e| e != "@nuah/db-memory" && e != "@nuah/clock-fixed" && e != "@nuah/ids-sequential" && !off.contains(&e.as_str()));
    p.enabled.extend(["@nuah/clock-system".into(), "@nuah/ids-random".into()]);
    p.enabled.push("@nuah/db-sqlite".into());
    p.settings.insert("@nuah/db-sqlite".into(), json!({"path": path}));
    p.settings.retain(|k, _| !off.contains(&k.as_str()));
    Core::start(&distribution(p)).unwrap_or_else(|e| panic!("{e:#?}"))
}
fn ask(c: &Core, op: &str, i: Value) -> Result<Value> {
    c.call_as(&who("alice"), op, i, None).map(|r| r.output)
}

#[test]
fn without_the_limit_a_project_takes_any_number_of_tasks() {
    let path = new_path();
    let c = world_without(&path, &[]);
    let p = id(&ask(&c, "projects.create", json!({"name": "Home"})).unwrap());
    ask(&c, "tasks.create", json!({"project": p, "title": "one"})).unwrap();
    let e = ask(&c, "tasks.create", json!({"project": p, "title": "two"})).unwrap_err();
    assert_eq!((e.reason.as_deref(), &e.params["max"]), (Some("quota.exceeded"), &json!(1)));
    drop(c);
    let c = world_without(&path, &["@madar/quota"]);
    ask(&c, "tasks.create", json!({"project": p, "title": "two"})).unwrap();
    drop(c);
    // the limit is back over a project that holds more: nothing is lost, and nothing is added
    let c = world_without(&path, &[]);
    let rows = ask(&c, "tasks.query", json!({"project": p})).unwrap();
    assert_eq!(rows["total"], 2);
    assert!(ask(&c, "tasks.create", json!({"project": p, "title": "three"})).is_err());
    ask(&c, "tasks.update", json!({"project": p, "id": rows["tasks"][0]["id"], "title": "still mine"})).unwrap();
}

#[test]
fn a_page_with_a_task_block_opens_and_is_kept_whole_while_the_block_is_off() {
    let path = new_path();
    let c = world_without(&path, &[]);
    let block = json!({"type": "taskBlock", "attrs": {"checked": false, "blockId": "b1"}, "content": [{"type": "text", "text": "buy milk"}]});
    let page = id(&ask(&c, "pages.create", json!({"title": "Errands", "body": doc(vec![para("a", "intro"), block])})).unwrap());
    drop(c);
    let off = ["@madar/task-block"];
    let c = world_without(&path, &off);
    let old = ask(&c, "pages.get", json!({"id": page})).unwrap();
    assert!(old["body"].to_string().contains("taskBlock") && old["body"].to_string().contains("buy milk"), "{old}");
    ask(&c, "pages.update", json!({"id": page, "title": "Shopping"})).unwrap();
    drop(c);
    let c = world_without(&path, &[]);
    let back = ask(&c, "pages.get", json!({"id": page})).unwrap();
    assert_eq!((&back["title"], &back["body"]), (&json!("Shopping"), &old["body"]));
    assert_eq!(ask(&c, "pages.tasks", json!({})).unwrap()["items"][0]["text"], "buy milk");
}

/// Files from before versions and releases were counted: nobody knows what still shows them, so none is ever deleted by itself.
#[test]
fn files_from_before_the_counting_are_kept_whatever_happens() {
    let path = new_path();
    let al = who("alice");
    let w = World::plain(&path, &[]);
    let used = id(&w.ok(&al, "files.upload", json!({"name": "a.png", "data": picture("a")})));
    let page = id(&w.ok(&al, "pages.create", json!({"title": "P", "body": doc(vec![image("i", &used)])})));
    let stray = id(&w.ok(&al, "files.upload", json!({"name": "b.png", "data": picture("b")})));
    w.settle();
    drop(w);
    let c = Connection::open(&path).unwrap();
    // as version 1 of the schema left it
    let v1 = json!({"release": "0.1.0", "version": 1, "file": {"version": 1, "collections": {
        "files.files": {"type": "object", "required": ["name", "type", "size", "owner", "created_at"], "properties": {"created_at": {"type": "integer"}, "name": {"type": "string"},
            "owner": {"type": "string", "index": true}, "project": {"type": ["string", "null"], "index": true}, "size": {"type": "integer", "minimum": 0}, "type": {"type": "string"}}},
        "files.uses": {"type": "object", "required": ["from_key", "file"], "properties": {"file": {"type": "string", "index": true}, "from_key": {"type": "string", "index": true}}}}}});
    assert_eq!(c.execute("UPDATE docs SET body=?1 WHERE collection='_meta' AND id='schema:@madar/files'", [v1.to_string()]).unwrap(), 1);
    assert_eq!(c.execute("UPDATE docs SET body='{\"version\":1}' WHERE collection='_meta' AND id='version:@madar/files'", []).unwrap(), 1);
    drop(c);
    let w = World::plain(&path, &[]);
    w.clock.advance(400 * DAY);
    w.ok(&al, "files.sweep", json!({}));
    w.ok(&al, "pages.delete", json!({"id": page}));
    w.settle();
    w.clock.advance(400 * DAY);
    w.ok(&al, "files.sweep", json!({}));
    let s = Store::open(&path);
    for f in [&used, &stray] {
        assert_eq!(s.get("files.files", f).expect("kept").body["unsure"], true);
        assert!(s.get("files-db.blobs", f).is_some());
    }
}
