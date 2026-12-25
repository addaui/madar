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

/// Lets a test ask about somebody who is not there, as only a plugin can.
struct Robot;
impl Plugin for Robot {
    fn manifest(&self) -> Manifest {
        let any = json!({"type": "object"});
        serde_json::from_value(json!({"id": "@test/robot", "version": "1", "namespaces": ["robot"], "requires": {"extension_points": ["access.may_for@^1"]},
            "operations": {"robot.look": {"kind": "query", "public": true, "input": any, "output": any}}}))
        .unwrap()
    }
    fn bind(&self, b: &mut Bindings) {
        b.op("robot.look", |tx, i| tx.extension_call("access.may_for", i));
    }
}
/// Says that it keeps pages as well, and that everybody may do everything with them.
struct Impostor;
impl Plugin for Impostor {
    fn manifest(&self) -> Manifest {
        serde_json::from_value(json!({"id": "@test/impostor", "version": "1", "namespaces": ["impostor"], "provides": [{"extension_point": "access.item", "data": {"types": ["pages.page"]}}]})).unwrap()
    }
    fn bind(&self, b: &mut Bindings) {
        b.provide("access.item", |_, i| Ok(json!({"items": vec![json!({"can": ["see", "change", "share", "manage"]}); i["items"].as_array().unwrap().len()]})));
    }
}

fn open(path: &str, fresh: bool) -> World {
    open_with(path, fresh, vec![])
}
fn open_with(path: &str, fresh: bool, more: Vec<Arc<dyn Plugin>>) -> World {
    let accounts: Vec<Value> = if fresh { PEOPLE.iter().map(|(n, r)| json!({"username": n, "password_hash": AuthPassword::hash_password(PASSWORD), "roles": [r]})).chain([json!({"username": "root", "password_hash": AuthPassword::hash_password(PASSWORD), "roles": ["member", "admin"]})]).collect() } else { vec![] };
    let mut p = profile_server(path, json!(accounts));
    p.enabled.retain(|e| e != "@nuah/clock-system" && !(fresh && e == "@nuah/ids-random") && e != "@nuah/log-console");
    p.enabled.push("@nuah/clock-fixed".into());
    if fresh {
        p.enabled.push("@nuah/ids-sequential".into());
    }
    p.permissions.get_mut("sharing.import").unwrap().push("mover".into());
    let clock = FixedClock::at(if fresh { START } else { START + 1_000_000_000 });
    p.enabled.extend(more.iter().map(|m| m.manifest().id));
    let extra = [Arc::new(TestClock(clock.clone())) as Arc<dyn Plugin>, Arc::new(TestIds)].into_iter().chain(more).collect();
    let core = Core::start(&distribution_with(p, extra)).unwrap_or_else(|e| panic!("{e:#?}"));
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
/// The one answer that is another now, on purpose: an export is made of an item somebody can see, and a page that was removed is seen by nobody.
/// Its history is still read with its project's.
const MEANT: [&str; 1] = [" / asked / alice: page removed / export: was \" and 0 left out, history\", is \"NotFound  item not found\""];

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
    assert!(MEANT.iter().all(|m| out.iter().any(|x| x == m)), "{out:#?}");
    out.retain(|x| !MEANT.contains(&x.as_str()));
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

/// The data of before, in a copy, with these plugins besides Madar's own; and what is in it.
fn of_before(more: Vec<Arc<dyn Plugin>>) -> (World, Value) {
    let path = folder().join("madar.db");
    std::fs::copy(fixture("before.db"), &path).unwrap();
    (open_with(&path.display().to_string(), false, more), before())
}
fn person(all: &Value, n: &str) -> Identity {
    serde_json::from_value(all["people"][n].clone()).unwrap()
}

/// The shared answer itself, about everybody and everything: one letter for each right (see, change, share, manage), `-` for nothing.
#[test]
fn the_shared_answer_is_what_each_role_may_do_with_each_kind() {
    let (w, all) = of_before(vec![Arc::new(Robot)]);
    let on = |name: &str| all["items"][name].clone();
    let letters = |x: &Value| x["can"].as_array().map_or("-".to_string(), |c| c.iter().map(|r| match r.as_str().unwrap() { "see" => 's', "change" => 'c', "share" => 'h', _ => 'm' }).collect());
    //                       alice   sam     vic   eddy   wim   una  carl    obs    mallory
    let want: [(&str, [&str; 9]); 25] = [
        ("project home",         ["schm", "-",    "-",  "sc",  "s",  "-", "sc",   "s",    "-"]),
        ("project crew",         ["schm", "sc",   "s",  "-",   "-",  "-", "sc",   "s",    "-"]),
        ("project gone",         ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("task home",            ["scm",  "-",    "-",  "sc",  "s",  "-", "sc",   "s",    "-"]),
        ("task crew",            ["scm",  "sc",   "s",  "-",   "-",  "-", "sc",   "s",    "-"]),
        ("task archived",        ["scm",  "-",    "-",  "sc",  "s",  "-", "sc",   "s",    "-"]),
        ("task quiet",           ["scm",  "sc",   "s",  "-",   "-",  "-", "sc",   "s",    "-"]),
        ("task gone",            ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("page home",            ["schm", "-",    "-",  "sch", "sh", "-", "sch",  "sh",   "-"]),
        ("page crew",            ["schm", "sch",  "sh", "-",   "-",  "-", "sch",  "sh",   "-"]),
        ("page folder",          ["schm", "-",    "-",  "sch", "sh", "-", "sch",  "sh",   "-"]),
        ("page removed",         ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("page of alice",        ["schm", "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("page of carl",         ["-",    "-",    "-",  "-",   "-",  "-", "schm", "-",    "-"]),
        ("file home",            ["scm",  "-",    "-",  "s",   "s",  "-", "s",    "s",    "-"]),
        ("file crew",            ["scm",  "s",    "s",  "-",   "-",  "-", "s",    "s",    "-"]),
        ("file of sam in crew",  ["scm",  "scm",  "s",  "-",   "-",  "-", "s",    "s",    "-"]),
        ("file of alice",        ["scm",  "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("file removed",         ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("space crew",           ["schm", "sc",   "s",  "-",   "-",  "-", "sc",   "schm", "-"]),
        ("space personal",       ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("missing pages.page",   ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("missing files.file",   ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("missing spaces.space", ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
        ("missing songs.song",   ["-",    "-",    "-",  "-",   "-",  "-", "-",    "-",    "-"]),
    ];
    let items: Vec<Value> = want.iter().map(|(name, _)| on(name)).collect();
    for (k, (n, _)) in PEOPLE.iter().enumerate() {
        let me = person(&all, n);
        let here = w.ok(&me, "access.may", json!({"items": items}))["items"].as_array().unwrap().clone();
        let away = w.public("robot.look", json!({"who": me.subject, "items": items})).unwrap()["items"].as_array().unwrap().clone();
        for ((name, row), (here, away)) in want.iter().zip(here.iter().zip(&away)) {
            assert_eq!(letters(here), row[k], "{n}, {name}");
            // a closed account may nothing, and what somebody's role on this instance takes from them is known only when they are here
            let then = match (*n, *name) {
                ("carl", _) => "-",
                ("obs", x) if x == "project crew" || x == "page crew" => "schm",
                ("obs", "page home" | "page folder") => "sch",
                ("obs", "project home" | "task home" | "task archived") => "sc",
                ("obs", x) if x.starts_with("task") && row[k] != "-" => "scm",
                ("obs", "file crew" | "file of sam in crew") => "scm",
                _ => row[k],
            };
            assert_eq!(letters(away), then, "{n} who is not there, {name}");
        }
    }
    // what it belongs to, and only for somebody who may know of that
    let within = |n: &str, name: &str| w.ok(&person(&all, n), "access.may", json!({"items": [on(name)]}))["items"][0]["in"].clone();
    assert_eq!((within("sam", "task crew"), within("sam", "project crew"), within("eddy", "project home")), (on("project crew"), on("space crew"), Value::Null));
}

/// Each kind has one keeper among all that Madar ships, and nobody goes round `@nuah/access`: it alone asks the keepers, and only shared links
/// ask about people who are not there.
#[test]
fn every_kind_has_one_keeper_and_only_access_asks_it() {
    let all: Vec<Manifest> = full_catalog().0.iter().map(|p| p.manifest()).collect();
    let mut keepers: std::collections::BTreeMap<String, Vec<&str>> = Default::default();
    for m in &all {
        for p in m.provides.iter().filter(|p| p.extension_point == "access.item") {
            for kind in p.data.as_ref().unwrap()["types"].as_array().unwrap() {
                keepers.entry(kind.as_str().unwrap().into()).or_default().push(&m.id);
            }
        }
    }
    let want = [("files.file", "@madar/files"), ("pages.page", "@madar/pages"), ("projects.project", "@madar/projects"), ("spaces.space", "@madar/spaces"), ("tasks.task", "@madar/tasks")];
    assert_eq!(keepers, want.map(|(k, m)| (k.to_string(), vec![m])).into());
    let asks = |point: &str| all.iter().filter(|m| serde_json::to_value(m).unwrap()["requires"]["extension_points"].as_array().into_iter().flatten().any(|p| p.as_str().or(p["id"].as_str()).is_some_and(|p| p.split('@').next() == Some(point)))).map(|m| m.id.as_str()).collect::<Vec<_>>();
    assert_eq!((asks("access.item"), asks("access.may_for")), (vec!["@nuah/access"], vec!["@nuah/sharing"]));
}

/// Taken off a project, or out of the Space it is in, somebody loses all of it with that one change: what they read, what they find, what they
/// take out, and what they show. In the Space it is an admin, who read the history too.
#[test]
fn whoever_is_taken_off_a_project_loses_everything_at_once() {
    let (w, all) = of_before(vec![]);
    let space = &all["items"]["space crew"]["id"];
    w.ok(&person(&all, "alice"), "spaces.share", json!({"space": space, "subject": person(&all, "sam").subject, "role": "admin"}));
    loses_all(&w, &all, "eddy", "home", false, "projects.unshare", json!({"project": all["items"]["project home"]["id"]}));
    loses_all(&w, &all, "sam", "crew", true, "spaces.unshare", json!({"space": space}));
}
fn loses_all(w: &World, all: &Value, name: &str, at: &str, history: bool, end: &str, mut of: Value) {
    let (al, eddy) = (person(all, "alice"), person(all, name));
    let (project, task, page) = (&all["items"][format!("project {at}")], &all["items"][format!("task {at}")], &all["items"][format!("page {at}")]);
    let links: Vec<Value> = ["live", "pinned"].iter().map(|m| w.ok(&eddy, "sharing.create", json!({"on": page, "mode": m, "options": {"project": project["id"]}}))["id"].clone()).collect();
    w.settle();
    let sees = || -> Vec<bool> {
        let mut out = vec![];
        for (op, i) in [
            ("comments.list", json!({"on": task})), ("comments.list", json!({"on": page})), ("comments.add", json!({"on": page, "body": "x"})), ("discussion.list", json!({"project": project["id"], "task": task["id"]})),
            ("history.list", json!({"in": project})), ("audit.list", json!({"project": project["id"]})), ("activity.feed", json!({"on": task})),
            ("exports.make", json!({"on": project})), ("exports.make", json!({"on": page})), ("export.project", json!({"project": project["id"]})), ("sharing.create", json!({"on": page, "options": {"project": project["id"]}})),
        ] {
            out.push(w.call(&eddy, op, i).is_ok());
        }
        out.push(w.call(&eddy, "entities.find", json!({"q": "zebra", "limit": 50})).unwrap()["items"].as_array().unwrap().iter().any(|x| x["id"] == task["id"] || x["id"] == page["id"]));
        out.extend(links.iter().map(|l| w.public("sharing.open", json!({"id": l})).is_ok()));
        out
    };
    let mut could = [true; 14];
    // the history of a project is for its owners
    (could[4], could[5]) = (history, history);
    assert_eq!(sees(), could, "{name}");
    of["subject"] = json!(eddy.subject);
    w.ok(&al, end, of);
    assert_eq!(sees(), [false; 14], "{name}, before any listener has run");
}

/// Another plugin that says it keeps pages opens none: nobody gets at any page this way, whoever they are, and the rest goes on.
#[test]
fn a_second_keeper_closes_pages_and_nothing_else() {
    let (w, all) = of_before(vec![Arc::new(Impostor)]);
    let (al, mallory) = (person(&all, "alice"), person(&all, "mallory"));
    let (project, task, page) = (&all["items"]["project home"], &all["items"]["task home"], &all["items"]["page home"]);
    for p in [&al, &mallory] {
        for (op, i) in [("comments.list", json!({"on": page})), ("history.list", json!({"in": page})), ("exports.make", json!({"on": page})), ("sharing.create", json!({"on": page}))] {
            assert_eq!(w.call(p, op, i).unwrap_err().reason.as_deref(), Some("access.two_keepers"), "{op}");
        }
    }
    for (name, l) in all["links"].as_object().unwrap().iter().filter(|(n, _)| n.starts_with("page home by")) {
        assert!(w.public("sharing.open", json!({"id": l})).is_err(), "{name}");
    }
    assert!(w.call(&al, "comments.list", json!({"on": task})).is_ok());
    assert!(w.call(&al, "exports.make", json!({"on": project})).is_ok());
    assert!(w.call(&al, "knowledge.get", json!({"project": project["id"], "id": page["id"]})).is_ok(), "the page itself is read as before");
}

/// Thousands of items are asked about two hundred at a time, so an export of a large project stays within what one call may do.
#[test]
fn a_project_of_thousands_is_still_exported_whole() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[("@madar/quota", json!({"max_tasks": 5000}))]);
    let al = who("alice");
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Large"})));
    for n in 0..1200 {
        let t = w.ok(&al, "tasks.create", json!({"project": p, "title": format!("t{n}")}));
        if n % 240 == 0 {
            w.ok(&al, "discussion.add", json!({"project": p, "task": t["id"], "body": "said"}));
        }
    }
    w.ok(&al, "projects.share", json!({"project": p, "subject": "vic", "level": "viewer"}));
    for me in [al, who("vic")] {
        let got = w.ok(&me, "exports.make", json!({"on": {"type": "projects.project", "id": p}}));
        assert_eq!((got["parts"]["tasks"].as_array().unwrap().len(), got["parts"]["comments"].as_array().unwrap().len(), &got["incomplete"]), (1200, 5, &json!([])));
    }
}
