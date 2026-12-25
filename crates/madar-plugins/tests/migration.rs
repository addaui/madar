// SPDX-License-Identifier: Apache-2.0
//! Checks that stand outside Madar: a made-up workspace, what a person would expect to find in it (`fixtures/migration/expected.json`, written
//! by hand), and a reader that opens the file itself. A new release is right when both still agree.

mod support;
use serde_json::Value;
use support::{inventory::*, story};

use story::folder;
fn written() -> String {
    let p = folder().join("madar.db").display().to_string();
    story::write(&p);
    p
}
fn expected() -> Value {
    serde_json::from_str(include_str!("fixtures/migration/expected.json")).unwrap()
}
/// The expected lists in the order the reader gives them (order carries no meaning for these).
fn check(store: &Store) -> Vec<String> {
    let mut want = expected();
    for k in ["shares", "notifications"] {
        want[k].as_array_mut().unwrap().sort_by_key(|x| x.to_string());
    }
    let mut out = vec![];
    unlike("", &want, &store.facts(), &mut out);
    out
}

#[test]
fn what_is_stored_is_what_the_story_says() {
    let wrong = check(&Store::open(&written()));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn outcome(r: &nuah_kernel::Result<Value>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(e) => match e.category {
            nuah_kernel::Category::NotFound => "not_found".into(),
            nuah_kernel::Category::Denied => "denied".into(),
            nuah_kernel::Category::Unauthenticated => "signed_out".into(),
            other => format!("{other:?}: {e}"),
        },
    }
}

/// `@project:Alpha` and the like, looked up in the file itself.
fn resolve(store: &Store, v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), resolve(store, x))).collect()),
        Value::String(s) if s.starts_with('@') => {
            let (kind, name) = s[1..].split_once(':').unwrap();
            let (c, f) = match kind {
                "project" => ("projects.projects", "name"),
                "space" => ("spaces.spaces", "name"),
                "page" => ("pages.pages", "title"),
                "task" => ("tasks.tasks", "title"),
                "file" => ("files.files", "name"),
                "share" if name == "pin" || name == "people" => ("sharing.links", "audience"),
                "share" => ("sharing.links", "title"),
                _ => panic!("{s}"),
            };
            let hits: Vec<&str> = store.live(c).filter(|(_, r)| r.body[f] == name).map(|(i, _)| i).collect();
            assert_eq!(hits.len(), 1, "{s} names one thing");
            serde_json::json!(hits[0])
        }
        other => other.clone(),
    }
}

/// Every row of `access.json` on a fresh copy of the file, so nothing a row writes helps or hides the next.
fn wrong_access(path: &str) -> Vec<String> {
    let store = Store::open(path);
    let rows: Vec<Value> = serde_json::from_str(include_str!("fixtures/migration/access.json")).unwrap();
    let copy = folder().join("copy.db").display().to_string();
    std::fs::copy(path, &copy).unwrap();
    let w = story::World::open(&copy, story::START + 86_400_000, false);
    let mut people = std::collections::BTreeMap::new();
    let mut out = vec![];
    // the ones that write come last
    let writes = |r: &Value| matches!(r["op"].as_str(), Some("tasks.create" | "projects.update"));
    for r in rows.iter().filter(|r| !writes(r)).chain(rows.iter().filter(|r| writes(r))) {
        let args = resolve(&store, &r["args"]);
        let op = r["op"].as_str().unwrap();
        let got = match r["who"].as_str() {
            Some(n) => w.call(people.entry(n.to_string()).or_insert_with(|| w.sign_in(n)), op, args),
            None => w.public(op, args),
        };
        let label = format!("{} {op} {}", r["who"], r["args"]);
        if outcome(&got) != r["want"].as_str().unwrap() {
            out.push(format!("{label}: expected {}, got {}", r["want"], outcome(&got)));
        }
        let said = got.map(|v| v.to_string()).unwrap_or_default();
        for t in r["see"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()) {
            if !said.contains(t) { out.push(format!("{label}: does not show {t:?}")); }
        }
        for t in r["hide"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()) {
            if said.contains(t) { out.push(format!("{label}: shows {t:?}")); }
        }
    }
    out
}

#[test]
fn everyone_sees_what_they_should_and_no_more() {
    let wrong = wrong_access(&written());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Opening and closing changes nothing but Nuah's own notes on which plugin versions ran (`_meta`).
#[test]
fn starting_again_on_the_same_file_leaves_every_document_alone() {
    let p = written();
    let copy = folder().join("again.db").display().to_string();
    std::fs::copy(&p, &copy).unwrap();
    drop(story::World::open(&copy, story::START + 86_400_000, false));
    let d = differences(&Store::open(&p), &Store::open(&copy), &["_meta"]);
    assert!(d.is_empty(), "{}", d.join("\n"));
}

/// The checks themselves: each kind of damage a migration could do is done by hand to a copy, and must be noticed.
#[test]
fn every_kind_of_damage_is_noticed() {
    let p = written();
    let clean = Store::open(&p);
    let set = |c: &str, w: &str, f: &str, v: &str| format!("UPDATE docs SET body=json_set(body,'$.{f}',{v}) WHERE collection='{c}' AND deleted=0 AND {w}");
    let damage: Vec<(&str, String)> = vec![
        ("an owner replaced", set("projects.members", "json_extract(body,'$.access_level')='owner'", "access_level", "'editor'")),
        ("a removed person back", "UPDATE docs SET deleted=0, body=(SELECT body FROM docs WHERE collection='spaces.members' AND deleted=0 LIMIT 1) WHERE collection='spaces.members' AND deleted=1".into()),
        ("a tombstone lost", "DELETE FROM docs WHERE collection='tasks.tasks' AND deleted=1".into()),
        ("a live edit dropped", "DELETE FROM docs WHERE collection='pages.body_updates' AND id=(SELECT id FROM docs WHERE collection='pages.body_updates' AND deleted=0 ORDER BY json_extract(body,'$.seq') DESC LIMIT 1)".into()),
        ("a version lost", "DELETE FROM docs WHERE collection='pages.versions' AND id=(SELECT id FROM docs WHERE collection='pages.versions' LIMIT 1)".into()),
        ("a file's bytes changed", set("files-db.blobs", "1", "data", "'AAAA'")),
        ("a file's bytes gone", "DELETE FROM docs WHERE collection='files-db.blobs'".into()),
        ("a release page gone", "DELETE FROM docs WHERE collection='sharing.snapshots' AND id=(SELECT id FROM docs WHERE collection='sharing.snapshots' LIMIT 1)".into()),
        ("a share opened to all", set("sharing.links", "json_extract(body,'$.audience')='pin'", "audience", "'anyone'")),
        ("a comment's author changed", set("comments.comments", "1", "author", "'x'")),
        ("a counter set back", set("tasks.counters", "json_extract(body,'$.next')=8", "next", "1")),
        ("a message read again", set("inbox.messages", "1", "read", "0")),
        ("history lost", "DELETE FROM docs WHERE collection='history.entries'".into()),
        ("a task's column changed", set("tasks.tasks", "json_extract(body,'$.status')='done'", "status", "'todo'")),
    ];
    for (what, sql) in damage {
        let copy = folder().join("damaged.db").display().to_string();
        std::fs::copy(&p, &copy).unwrap();
        let c = rusqlite::Connection::open(&copy).unwrap();
        assert!(c.execute(&sql, []).unwrap() > 0, "{what}: the damage touched something");
        drop(c);
        let bad = Store::open(&copy);
        assert!(!differences(&clean, &bad, &[]).is_empty(), "{what}: the comparison noticed nothing");
        let by_facts = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| !check(&bad).is_empty())).unwrap_or(true);
        assert!(by_facts, "{what}: the expected results noticed nothing");
    }
}

/// For a file another program made (a migrated or a restored copy): set `MADAR_BEFORE` and `MADAR_AFTER`, and `MADAR_MAY_CHANGE` to the
/// collections a release is meant to rewrite. `MADAR_WRITE` instead writes the made-up workspace to that place.
#[test]
#[ignore = "needs MADAR_BEFORE and MADAR_AFTER, or MADAR_WRITE"]
fn a_copy_made_elsewhere_holds_the_same() {
    let env = |k: &str| std::env::var(k).ok();
    if let Some(to) = env("MADAR_WRITE") {
        assert!(!std::path::Path::new(&to).exists(), "{to} is already there");
        return story::write(&to);
    }
    let (before, after) = (env("MADAR_BEFORE").expect("MADAR_BEFORE"), env("MADAR_AFTER").expect("MADAR_AFTER"));
    let may = env("MADAR_MAY_CHANGE").unwrap_or_default();
    let after_store = Store::open(&after);
    let mut wrong = differences(&Store::open(&before), &after_store, &may.split(',').filter(|s| !s.is_empty()).collect::<Vec<_>>());
    wrong.extend(check(&after_store));
    wrong.extend(wrong_access(&after));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
