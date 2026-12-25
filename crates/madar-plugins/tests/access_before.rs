// SPDX-License-Identifier: Apache-2.0
//! Who may do what with every kind of item, asked through what people really call. `fixtures/access/before.json` was written by the program
//! as it was before the keepers answered one shared question, when comments, history and sharing each asked in a way of their own, and
//! `before.db` is the data it was asked about. Both must hold: nobody gained anything, and nobody lost anything.
//!
//! Write them again with `ACCESS_RECORD=1`, and only on purpose: that makes whatever is true now the thing to compare with.

mod support;
use madar_plugins::*;
use nuah_adapters::{AuthPassword, FixedClock, TestClock, TestIds};
use nuah_kernel::*;
use serde_json::{json, Map, Value};
use std::sync::Arc;
use support::story::*;

const PEOPLE: [(&str, &str); 9] = [
    ("alice", "member"), // made all of it
    ("sam", "member"),   // a member of the Space
    ("vic", "member"),   // a viewer in the Space
    ("eddy", "member"),  // an editor of one project
    ("wim", "member"),   // a viewer of one project
    ("una", "member"),   // was let in everywhere, and shut out again
    ("carl", "member"),  // may do as much as sam and eddy, and his account was closed
    ("obs", "viewer"),   // an editor and an admin of the Space, on an instance where they may only look
    ("mallory", "member"), // a stranger
];

fn open(path: &str, fresh: bool) -> World {
    let accounts: Vec<Value> = if fresh { PEOPLE.iter().map(|(n, r)| json!({"username": n, "password_hash": AuthPassword::hash_password(PASSWORD), "roles": [r]})).chain([json!({"username": "root", "password_hash": AuthPassword::hash_password(PASSWORD), "roles": ["member", "admin"]})]).collect() } else { vec![] };
    let mut p = profile_server(path, json!(accounts));
    p.enabled.retain(|e| e != "@nuah/clock-system" && !(fresh && e == "@nuah/ids-random") && e != "@nuah/log-console");
    p.enabled.push("@nuah/clock-fixed".into());
    if fresh {
        p.enabled.push("@nuah/ids-sequential".into());
    }
    p.permissions.get_mut("sharing.import").unwrap().push("mover".into());
    let clock = FixedClock::at(if fresh { START } else { START + 1_000_000_000 });
    let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock.clone())), Arc::new(TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"));
    World { core, clock }
}

/// Everything there is to ask about, by the name it has in the table, and who the people are.
fn build(w: &World) -> Value {
    let who: Map<String, Value> = PEOPLE.iter().map(|(n, _)| (n.to_string(), serde_json::to_value(w.sign_in(n)).unwrap())).collect();
    let is = |n: &str| serde_json::from_value::<Identity>(who[n].clone()).unwrap();
    let (al, sam, carl) = (is("alice"), is("sam"), is("carl"));
    let mut items = Map::new();
    let mut put = |name: &str, kind: &str, id: &str| {
        items.insert(name.into(), json!({"type": kind, "id": id}));
    };
    let space = |name: &str| {
        let s = id(&w.ok(&al, "spaces.create", json!({"name": name})));
        for (n, r) in [("sam", "member"), ("vic", "viewer"), ("una", "member"), ("carl", "member"), ("obs", "admin")] {
            w.ok(&al, "spaces.share", json!({"space": s, "username": n, "role": r}));
        }
        w.ok(&al, "spaces.unshare", json!({"space": s, "subject": is("una").subject}));
        s
    };
    let (crew, quiet, idle) = (space("Crew"), space("Quiet"), space("Idle"));
    let project = |name: &str, space: &str| id(&w.ok(&al, "projects.create", json!({"name": name, "space": space})));
    let home = project("Home", "default");
    for (n, l) in [("eddy", "editor"), ("wim", "viewer"), ("una", "editor"), ("carl", "editor"), ("obs", "editor")] {
        w.ok(&al, "projects.share", json!({"project": home, "username": n, "level": l}));
    }
    w.ok(&al, "projects.unshare", json!({"project": home, "subject": is("una").subject}));
    let gone = project("Gone", "default");
    let of = [("home", home.clone()), ("crew", project("Crewwork", &crew)), ("quiet", project("Quietwork", &quiet)), ("idle", project("Idlework", &idle)), ("gone", gone.clone())];
    for (n, p) in &of {
        let task = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": format!("zebra task {n}")})));
        let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": format!("zebra page {n}"), "body": doc(vec![para("a", "words")])})));
        let file = id(&w.ok(&al, "files.upload", json!({"name": format!("zebra-{n}.png"), "data": picture(n), "project": p})));
        w.ok(&al, "discussion.add", json!({"project": p, "task": task, "body": "one"}));
        w.ok(&al, "discussion.add", json!({"project": p, "page": page, "body": "two"}));
        for (what, kind, id) in [("project", "projects.project", p), ("task", "tasks.task", &task), ("page", "pages.page", &page), ("file", "files.file", &file)] {
            put(&format!("{what} {n}"), kind, id);
        }
    }
    let old = id(&w.ok(&al, "tasks.create", json!({"project": home, "title": "zebra task archived"})));
    w.ok(&al, "tasks.update", json!({"project": home, "id": old, "archived": true}));
    put("task archived", "tasks.task", &old);
    put("page folder", "pages.page", &id(&w.ok(&al, "knowledge.create", json!({"project": home, "title": "zebra folder", "folder": true}))));
    let removed = id(&w.ok(&al, "knowledge.create", json!({"project": home, "title": "zebra page removed"})));
    w.ok(&al, "knowledge.delete", json!({"project": home, "id": removed}));
    put("page removed", "pages.page", &removed);
    put("file of sam in crew", "files.file", &id(&w.ok(&sam, "files.upload", json!({"name": "zebra-sam.png", "data": picture("sam"), "project": of[1].1}))));
    for (n, p) in [("alice", &al), ("carl", &carl)] {
        put(&format!("page of {n}"), "pages.page", &id(&w.ok(p, "pages.create", json!({"title": format!("zebra diary {n}")}))));
        put(&format!("file of {n}"), "files.file", &id(&w.ok(p, "files.upload", json!({"name": format!("zebra-own-{n}.png"), "data": picture(n)}))));
    }
    let lost = id(&w.ok(&al, "files.upload", json!({"name": "zebra-lost.png", "data": picture("lost")})));
    w.ok(&al, "files.remove", json!({"id": lost}));
    put("file removed", "files.file", &lost);
    for (n, s) in [("crew", crew.as_str()), ("quiet", quiet.as_str()), ("idle", idle.as_str()), ("personal", "default")] {
        put(&format!("space {n}"), "spaces.space", s);
    }
    for kind in ["projects.project", "tasks.task", "pages.page", "files.file", "spaces.space", "songs.song"] {
        put(&format!("missing {kind}"), kind, "nothing-here");
    }
    w.settle();
    // nothing but tasks, and everything but tasks and pages
    w.ok(&al, "spaces.set_features", json!({"space": quiet, "features": ["@madar/tasks"]}));
    w.ok(&al, "spaces.set_features", json!({"space": idle, "features": ["@madar/audit", "@madar/discussion", "@madar/export", "@madar/timeline"]}));
    w.ok(&al, "projects.delete", json!({"project": gone}));
    w.settle();
    // a link by everybody to every page and Space, as if each had been allowed to make one once
    let mut links = Map::new();
    for (name, on) in items.iter().filter(|(_, on)| ["pages.page", "spaces.space"].contains(&on["type"].as_str().unwrap())) {
        let p = of.iter().find(|(n, _)| *name == format!("page {n}")).map(|(_, p)| p.clone());
        let p = p.or(["page folder", "page removed"].contains(&name.as_str()).then(|| home.clone()));
        let mut ways = vec![(name.clone(), json!({"project": p}))];
        if name == "page home" || name == "page removed" {
            // made while the page was in another project
            ways.push((format!("{name}, once in crew"), json!({"project": of[1].1})));
        }
        for (way, options) in ways {
            for (n, _) in PEOPLE {
                for mode in ["live", "pinned"] {
                    links.insert(format!("{way} by {n}, {mode}"), json!({"on": on, "by": is(n).subject, "mode": mode, "options": options}));
                }
            }
        }
    }
    let mover = Identity::new("m", "m", &["mover"]);
    for (k, (name, l)) in links.iter_mut().enumerate() {
        let id = format!("link-{k}");
        let part = json!({"id": "x", "rev": 1, "about": {"title": "as it was"}, "data": {}});
        w.call(&mover, "sharing.import", json!({"links": [{"id": id, "on": l["on"], "title": name, "audience": "anyone", "people": [], "mode": l["mode"], "release": 1, "options": l["options"], "created_by": l["by"], "created_at": 5, "done": true}],
            "releases": [{"link": id, "number": 1, "at": 5, "by": l["by"], "home": "x", "shows": [], "about": {}, "parts": [part]}]})).unwrap();
        *l = json!(id);
    }
    w.settle();
    w.ok(&w.sign_in("root"), "auth.account.update", json!({"subject": carl.subject, "disabled": true}));
    w.settle();
    json!({"people": who, "items": items, "links": links})
}

fn said<T>(r: Result<T>, ok: impl Fn(T) -> String) -> String {
    match r {
        Ok(v) => ok(v),
        // the whole refusal: also its words must not tell what is hidden from what is not there
        Err(e) => format!("{:?} {} {}", e.category, e.reason.unwrap_or_default(), e.message),
    }
}
fn count(v: &Value, k: &str) -> String {
    format!("{}", v[k].as_array().unwrap().len())
}

/// Every person, every item, every question. Nothing is left behind by asking.
fn table(w: &World, about: &Value) -> Value {
    let mut out = Map::new();
    for (n, me) in about["people"].as_object().unwrap() {
        let me: Identity = serde_json::from_value(me.clone()).unwrap();
        let found = w.call(&me, "entities.find", json!({"q": "zebra", "limit": 50})).unwrap();
        for (name, on) in about["items"].as_object().unwrap() {
            let mut row = Map::new();
            let mut tell = |k: &str, v: String| {
                row.insert(k.into(), json!(v));
            };
            let list = w.call(&me, "comments.list", json!({"on": on}));
            tell("comments read", said(list, |v| {
                let all = v["comments"].as_array().unwrap();
                format!("{} of which removable {}", all.len(), all.iter().filter(|c| c["can_remove"] == true).count())
            }));
            tell("comments counted", said(w.call(&me, "comments.counts", json!({"on": on})), |_| "ok".into()));
            tell("comment written", said(w.call(&me, "comments.add", json!({"on": on, "body": "hello"})), |c| {
                w.call(&me, "comments.remove", json!({"id": c["id"]})).unwrap();
                "ok".into()
            }));
            tell("history", said(w.call(&me, "history.list", json!({"in": on, "without": ["comments.*"]})), |v| count(&v, "entries")));
            tell("timeline", said(w.call(&me, "activity.feed", json!({"on": on})), |v| format!("{}", v["items"].as_array().unwrap().iter().filter(|x| x["body"] != "hello" && !x["kind"].as_str().unwrap().starts_with("comments.")).count())));
            tell("export", said(w.call(&me, "exports.make", json!({"on": on})), |v| {
                let parts: Vec<String> = v["parts"].as_object().unwrap().iter().filter(|(k, _)| *k != "history").map(|(k, x)| format!("{k} {}", x.as_array().unwrap().len())).collect();
                format!("{} and {} left out{}", parts.join(", "), count(&v, "incomplete"), if v["parts"]["history"].is_array() { ", history" } else { "" })
            }));
            tell("found", format!("{}", found["items"].as_array().unwrap().iter().any(|x| x["id"] == on["id"] && x["type"] == on["type"])));
            tell("named", said(w.call(&me, "entities.get", json!({"kind": on["type"], "id": on["id"]})), |v| v.as_object().unwrap().keys().next().unwrap().clone()));
            tell("links known", said(w.call(&me, "sharing.list", json!({"on": on})), |v| {
                let all = v["links"].as_array().unwrap();
                format!("{} of which looked after {}", all.len(), all.iter().filter(|l| l["manage"] == true).count())
            }));
            tell("shared", said(w.call(&me, "sharing.create", json!({"on": on})), |l| {
                w.call(&me, "sharing.revoke", json!({"id": l["id"]})).unwrap();
                "ok".into()
            }));
            if on["type"] == "files.file" {
                tell("file", said(w.call(&me, "files.info", json!({"id": on["id"]})), |_| "ok".into()));
            }
            out.insert(format!("{n}: {name}"), Value::Object(row));
        }
    }
    let mut opened = Map::new();
    for (name, l) in about["links"].as_object().unwrap() {
        opened.insert(name.clone(), json!(said(w.public("sharing.open", json!({"id": l})), |v| format!("{} parts", v["parts"].as_array().unwrap().len()))));
    }
    let on = &about["items"]["task home"];
    for op in ["comments.list", "comments.add", "history.list", "sharing.list", "sharing.create", "exports.make", "entities.find"] {
        opened.insert(format!("signed out: {op}"), json!(said(w.public(op, json!({"on": on})), |_| "ok".into())));
    }
    json!({"asked": out, "opened": opened})
}

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/access").join(name)
}
fn before() -> Value {
    serde_json::from_str(&std::fs::read_to_string(fixture("before.json")).unwrap()).unwrap()
}
fn differences(was: &Value, now: &Value) -> Vec<String> {
    fn go(at: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a.as_object(), b.as_object()) {
            (Some(x), Some(y)) => x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))).for_each(|k| go(&format!("{at} / {k}"), &a[k], &b[k], out)),
            _ if a != b => out.push(format!("{at}: was {a}, is {b}")),
            _ => {}
        }
    }
    let mut out = vec![];
    go("", was, now, &mut out);
    out
}

#[test]
fn everybody_may_do_what_they_could_before_and_no_more() {
    let path = folder().join("madar.db").display().to_string();
    let w = open(&path, true);
    let about = build(&w);
    let now = table(&w, &about);
    if std::env::var("ACCESS_RECORD").is_ok() {
        drop(w);
        let again = folder().join("madar.db").display().to_string();
        let w = open(&again, true);
        let mut all = build(&w);
        drop(w);
        all["table"] = now.clone();
        let c = rusqlite::Connection::open(&again).unwrap();
        let _ = std::fs::remove_file(fixture("before.db"));
        c.execute("VACUUM INTO ?1", [fixture("before.db").display().to_string()]).unwrap();
        std::fs::write(fixture("before.json"), serde_json::to_string_pretty(&all).unwrap() + "\n").unwrap();
    }
    let was = before()["table"].clone();
    assert!(was["asked"].as_object().unwrap().len() > 250 && was["opened"].as_object().unwrap().len() > 200);
    let wrong = differences(&was, &now);
    assert!(wrong.is_empty(), "{} answers changed:\n{}", wrong.len(), wrong.join("\n"));
}

/// The very file the earlier program wrote, opened by this one.
#[test]
fn data_of_before_starts_and_gives_the_same_answers() {
    let path = folder().join("madar.db");
    std::fs::copy(fixture("before.db"), &path).unwrap();
    let w = open(&path.display().to_string(), false);
    let was = before();
    let wrong = differences(&was["table"], &table(&w, &was));
    assert!(wrong.is_empty(), "{} answers changed:\n{}", wrong.len(), wrong.join("\n"));
}
