// SPDX-License-Identifier: Apache-2.0
//! Spaces know people and roles. Whatever is kept in a Space, and whatever can be switched off there, tells them so itself: here a
//! made-up plugin does, that Madar never heard of.

use madar_plugins::*;
use nuah_adapters::{AdapterMemory, AuthLocal, FixedClock, PolicyRoles, TestClock, TestIds};
use nuah_kernel::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn who(n: &str) -> Identity {
    Identity::new(n, n, &["member"])
}
fn id(v: &Value) -> String {
    v["id"].as_str().expect("an id").to_string()
}

struct App(Core);
impl App {
    fn call(&self, who: &Identity, op: &str, input: Value) -> Result<Value> {
        self.0.call_as(who, op, input, None).map(|r| r.output)
    }
    fn ok(&self, who: &Identity, op: &str, input: Value) -> Value {
        self.call(who, op, input.clone()).unwrap_or_else(|e| panic!("{op} {input} failed: {e}"))
    }
    fn err(&self, who: &Identity, op: &str, input: Value) -> Error {
        self.call(who, op, input.clone()).err().unwrap_or_else(|| panic!("{op} {input} was not refused"))
    }
    fn team(&self, admin: &Identity, others: &[(&str, &str)]) -> String {
        let s = id(&self.ok(admin, "spaces.create", json!({"name": "Team"})));
        for (subject, role) in others {
            self.ok(admin, "spaces.share", json!({"space": s, "subject": subject, "role": role}));
        }
        s
    }
}

const SHELVES: &str = "shelves.shelves";

/// Keeps shelves in Spaces, and guards its own work there.
#[derive(Default)]
struct Shelves {
    /// Its shelves cannot be counted.
    lost: Arc<AtomicBool>,
    /// It says it removed them and did not.
    lazy: Arc<AtomicBool>,
}
impl Plugin for Shelves {
    fn manifest(&self) -> Manifest {
        let input = json!({"type": "object", "required": ["space"], "properties": {"space": {"type": "string"}}, "additionalProperties": false});
        serde_json::from_value(json!({
            "id": "@test/shelves", "version": "1.0.0", "namespaces": ["shelves"],
            "requires": {"capabilities": ["call:@madar/spaces:spaces.check"]},
            "provides": [{"extension_point": "spaces.holding"},
                {"extension_point": "spaces.feature", "data": {"id": "@test/shelves", "name": "Shelves", "operations": ["shelves.add", "shelves.list"]}}],
            "data": {"schema": {"version": 1, "collections": {"shelves.shelves": {"type": "object", "x-refs": "complete", "required": ["space"],
                "properties": {"space": {"type": "string", "index": true, "x-ref": {"to": "spaces.spaces", "as": "link"}}}}}}},
            "hooks": [{"stage": "before", "on": "shelves.*", "handler": "shelves.guard"}],
            "operations": {
                "shelves.add": {"kind": "command", "input": input, "output": {"type": "object"}, "permission": "spaces.write", "resource": {"type": "spaces.space", "id": "space"}},
                "shelves.list": {"kind": "query", "input": input, "output": {"type": "object"}, "permission": "spaces.read", "resource": {"type": "spaces.space", "id": "space"}},
                "shelves.count": {"kind": "query", "output": {"type": "object"}}
            }
        })).unwrap()
    }
    fn bind(&self, b: &mut Bindings) {
        let of = |tx: &Tx, space: &Value| Ok::<_, Error>(tx.query(SHELVES, &Query::new().eq("space", space.clone()).limit(100))?.items);
        b.op("shelves.add", |tx, i| Ok(json!({"id": tx.create(SHELVES, json!({"space": i["space"]}))?.id})));
        b.op("shelves.list", move |tx, i| Ok(json!({"n": of(tx, &i["space"])?.len()})));
        b.op("shelves.count", |tx, _| Ok(json!({"n": tx.count(SHELVES, &[])?})));
        b.before("shelves.guard", |tx, op, i| {
            if i["space"].is_string() {
                tx.call("spaces.check", json!({"space": i["space"], "operation": op}))?;
            }
            Ok(())
        });
        b.provide("spaces.feature", |_, _| Ok(json!({})));
        let (lost, lazy) = (self.lost.clone(), self.lazy.clone());
        b.provide("spaces.holding", move |tx, i| {
            if lost.load(Ordering::Relaxed) {
                return Err(Error::internal("the shelves are lost"));
            }
            let mine = of(tx, &i["space"])?;
            if i["do"] == "clear" && !lazy.load(Ordering::Relaxed) {
                for d in &mine {
                    tx.delete(SHELVES, &d.id)?;
                }
                return Ok(json!({"count": 0}));
            }
            Ok(json!({"count": mine.len(), "what": if mine.len() == 1 { "shelf" } else { "shelves" }}))
        });
    }
}

/// Spaces with nothing of Madar beside them.
fn alone(extra: Vec<Arc<dyn Plugin>>, settings: Value) -> App {
    let mut p = Profile { name: "alone".into(), ..Default::default() };
    p.grants.insert("@madar/spaces".into(), vec!["emit".into()]);
    p.grants.insert("@test/shelves".into(), vec!["call:@madar/spaces:spaces.check".into()]);
    p.settings.insert("@madar/spaces".into(), settings);
    let mut list: Vec<Arc<dyn Plugin>> = vec![Arc::new(AdapterMemory), Arc::new(AuthLocal), Arc::new(PolicyRoles), Arc::new(TestClock(FixedClock::at(1_700_000_000_000))), Arc::new(TestIds), Arc::new(spaces::Spaces)];
    list.extend(extra);
    p.enabled = list.iter().map(|x| x.manifest().id).collect();
    App(Core::start(&Distribution { name: "alone".into(), catalog: Catalog(list), profile: p }).unwrap_or_else(|e| panic!("{e:#?}")))
}

// ---- people and roles, and nothing else ------------------------------------------------------------

/// Someone starts a Space and lets others in; only its admin changes it, and a stranger does not learn that it exists.
#[test]
fn a_space_is_people_with_roles_and_only_its_admin_changes_it() {
    let a = alone(vec![], json!({}));
    let (al, bo, eve) = (who("alice"), who("bob"), who("eve"));
    let s = a.team(&al, &[("bob", "member")]);
    assert_eq!(a.ok(&bo, "spaces.members", json!({"space": s}))["members"].as_array().unwrap().len(), 2);
    assert_eq!(a.ok(&bo, "spaces.features", json!({"space": s})), json!({"features": []}), "nobody said anything can be switched off");
    for (op, i) in [("spaces.rename", json!({"space": s, "name": "Mine"})), ("spaces.delete", json!({"space": s})), ("spaces.delete", json!({"space": s, "cascade": true})), ("spaces.share", json!({"space": s, "subject": "eve", "role": "admin"})),
        ("spaces.unshare", json!({"space": s, "subject": "alice"})), ("spaces.set_features", json!({"space": s, "features": []}))] {
        assert_eq!(a.err(&bo, op, i.clone()).category, Category::Denied, "{op}");
        assert_eq!(a.err(&eve, op, i).category, Category::NotFound, "{op}");
    }
    for (op, i) in [("spaces.members", json!({"space": s})), ("spaces.features", json!({"space": s})), ("spaces.leave", json!({"space": s})), ("spaces.check", json!({"space": s, "operation": "shelves.add"}))] {
        assert_eq!(a.err(&eve, op, i).category, Category::NotFound, "{op}");
    }
    assert_eq!(a.ok(&al, "spaces.list", json!({}))["spaces"][1]["name"], "Team");
    a.ok(&al, "spaces.delete", json!({"space": s}));
    assert_eq!(a.ok(&bo, "spaces.list", json!({}))["spaces"].as_array().unwrap().len(), 1);
}

#[test]
fn spaces_name_no_plugin_that_leans_on_them() {
    let said = serde_json::to_string(&spaces::Spaces.manifest()).unwrap().to_lowercase();
    for word in ["project", "@madar/tasks", "@madar/pages", "knowledge", "discussion", "audit", "timeline", "export"] {
        assert!(!said.contains(word), "{word}");
    }
}

// ---- what a Space holds ----------------------------------------------------------------------------

#[test]
fn whatever_holds_things_in_a_space_stops_its_deletion_or_is_cleared_with_it() {
    let a = alone(vec![Arc::new(Shelves::default())], json!({}));
    let (al, bo) = (who("alice"), who("bob"));
    let (s, other) = (a.team(&al, &[("bob", "member")]), a.team(&al, &[]));
    for space in [&s, &s, &other] {
        a.ok(&al, "shelves.add", json!({"space": space}));
    }
    let e = a.err(&al, "spaces.delete", json!({"space": s}));
    assert_eq!((e.category, e.reason.as_deref()), (Category::Conflict, Some("spaces.not_empty")));
    assert_eq!(e.message, "It holds 2 shelves. Move them elsewhere, or delete the Space together with them.");
    assert_eq!(a.err(&bo, "spaces.delete", json!({"space": s, "cascade": true})).category, Category::Denied);
    assert_eq!(a.ok(&al, "shelves.count", json!({}))["n"], 3, "nothing went");
    a.ok(&al, "spaces.delete", json!({"space": s, "cascade": true}));
    assert_eq!(a.ok(&al, "shelves.count", json!({}))["n"], 1, "only what was in it went");
    assert_eq!(a.err(&al, "spaces.members", json!({"space": s})).category, Category::NotFound);
}

#[test]
fn a_space_stays_whole_when_one_that_holds_things_does_not_answer_or_does_not_clear() {
    let (lost, lazy) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let a = alone(vec![Arc::new(Shelves { lost: lost.clone(), lazy: lazy.clone() })], json!({}));
    let al = who("alice");
    let s = a.team(&al, &[("bob", "member")]);
    let whole = |why: &str| {
        for cascade in [false, true] {
            assert!(a.call(&al, "spaces.delete", json!({"space": s, "cascade": cascade})).is_err(), "{why}");
            assert_eq!(a.ok(&al, "spaces.members", json!({"space": s}))["members"].as_array().unwrap().len(), 2, "{why}");
        }
    };
    lost.store(true, Ordering::Relaxed);
    whole("nobody knows whether it is empty");
    lost.store(false, Ordering::Relaxed);
    a.ok(&al, "shelves.add", json!({"space": s}));
    lazy.store(true, Ordering::Relaxed);
    whole("what it holds is still there");
    lazy.store(false, Ordering::Relaxed);
    a.ok(&al, "spaces.delete", json!({"space": s, "cascade": true}));
    assert_eq!(a.ok(&al, "shelves.count", json!({}))["n"], 0);
}

// ---- what can be switched off ----------------------------------------------------------------------

#[test]
fn a_plugin_nobody_heard_of_can_be_switched_off_in_a_space() {
    let a = alone(vec![Arc::new(Shelves::default())], json!({}));
    let (al, bo, eve) = (who("alice"), who("bob"), who("eve"));
    let (s, other) = (a.team(&al, &[("bob", "member")]), a.team(&al, &[]));
    assert_eq!(a.ok(&bo, "spaces.features", json!({"space": s})), json!({"features": [{"id": "@test/shelves", "name": "Shelves", "allowed": true, "enabled": true}]}));
    a.ok(&bo, "shelves.add", json!({"space": s}));
    a.ok(&al, "spaces.set_features", json!({"space": s, "features": []}));
    for op in ["shelves.add", "shelves.list"] {
        let e = a.err(&bo, op, json!({"space": s}));
        assert_eq!((e.category, e.reason.as_deref(), e.message.as_str()), (Category::Denied, Some("spaces.feature_off"), "Shelves is switched off in this Space"));
        assert_eq!(a.err(&eve, op, json!({"space": s})).category, Category::NotFound);
    }
    assert_eq!(a.ok(&bo, "spaces.list", json!({}))["spaces"][1]["off"], json!(["@test/shelves"]));
    a.ok(&al, "shelves.add", json!({"space": other}));
    // what is switched off is still held: a Space is not thought empty because nobody may look
    assert!(a.err(&al, "spaces.delete", json!({"space": s})).message.contains("1 shelf"));
    a.ok(&al, "spaces.set_features", json!({"space": s, "features": ["@test/shelves"]}));
    assert_eq!(a.ok(&bo, "shelves.list", json!({"space": s}))["n"], 1);
}

#[test]
fn what_the_instance_does_not_allow_is_off_everywhere() {
    let a = alone(vec![Arc::new(Shelves::default())], json!({"allowed_features": ["@test/books"]}));
    let al = who("alice");
    let s = a.team(&al, &[]);
    assert_eq!(a.err(&al, "shelves.add", json!({"space": s})).reason.as_deref(), Some("spaces.feature_off"));
    assert_eq!(a.err(&al, "spaces.set_features", json!({"space": s, "features": ["@test/shelves"]})).category, Category::Invalid);
}

// ---- in Madar --------------------------------------------------------------------------------------

fn madar(change: impl Fn(&mut Profile), extra: Vec<Arc<dyn Plugin>>) -> std::result::Result<App, Vec<Problem>> {
    let mut p = profile_test(&[]);
    change(&mut p);
    let mut all: Vec<Arc<dyn Plugin>> = vec![Arc::new(TestClock(FixedClock::at(1_700_000_000_000))), Arc::new(TestIds)];
    all.extend(extra);
    Core::start(&distribution_with(p, all)).map(App)
}

/// The least a schema accepts.
fn least(s: &Value) -> Value {
    if let Some(first) = s["enum"].as_array().and_then(|e| e.first()) {
        return first.clone();
    }
    match s["type"].as_str().or_else(|| s["type"][0].as_str()) {
        Some("object") => s["required"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|k| (k.to_string(), least(&s["properties"][k]))).collect::<serde_json::Map<_, _>>().into(),
        Some("array") => Value::Array((0..s["minItems"].as_u64().unwrap_or(0)).map(|_| least(&s["items"])).collect()),
        Some("integer" | "number") => s["minimum"].as_i64().unwrap_or(0).into(),
        Some("boolean") => false.into(),
        _ => "x".repeat(s["minLength"].as_u64().unwrap_or(1).max(1) as usize).into(),
    }
}

/// Every plugin that says it can be switched off, with its Operations, as the program declares them.
fn declared() -> Vec<(String, Vec<String>)> {
    let list = |m: Manifest| m.provides.into_iter().filter(|p| p.extension_point == "spaces.feature").filter_map(|p| p.data).collect::<Vec<_>>();
    full_catalog().0.iter().flat_map(|p| list(p.manifest())).map(|d| (d["id"].as_str().unwrap().to_string(), d["operations"].as_array().unwrap().iter().map(|o| o.as_str().unwrap().to_string()).collect())).collect()
}

#[test]
fn every_operation_of_a_feature_that_is_off_is_refused_also_in_lists_across_projects() {
    let a = madar(|_| {}, vec![]).unwrap_or_else(|e| panic!("{e:#?}"));
    let (al, eve) = (who("alice"), who("eve"));
    let s = a.team(&al, &[]);
    let p = id(&a.ok(&al, "projects.create", json!({"name": "Launch", "space": s})));
    a.ok(&al, "tasks.create", json!({"project": p, "title": "Zebra", "assignee": "alice", "due": "2023-11-14"}));
    a.ok(&al, "knowledge.create", json!({"project": p, "title": "Zebra notes"}));
    while a.0.drain_listeners().unwrap() > 0 {}
    let found = || a.ok(&al, "search.query", json!({"q": "zebra"})).to_string() + &a.ok(&al, "tasks.my", json!({})).to_string();
    assert!(found().contains("Zebra notes"), "{}", found());
    a.ok(&al, "spaces.set_features", json!({"space": s, "features": []}));
    let ops = a.0.describe(&al)["operations"].clone();
    let all = declared();
    assert_eq!(all.iter().map(|(f, _)| f.as_str()).collect::<BTreeSet<_>>(), BTreeSet::from(["@madar/audit", "@madar/discussion", "@madar/export", "@madar/pages", "@madar/tasks", "@madar/timeline"]));
    let mut tried = 0;
    for op in all.iter().flat_map(|(_, ops)| ops) {
        let mut input = least(&ops[op]["input"]);
        input["project"] = json!(p);
        let e = a.err(&al, op, input.clone());
        assert_eq!(e.reason.as_deref(), Some("spaces.feature_off"), "{op}: {e}");
        assert_eq!(a.err(&eve, op, input).category, Category::NotFound, "{op}");
        tried += 1;
    }
    assert!(tried > 40, "{tried}");
    assert!(!found().to_lowercase().contains("zebra"), "{}", found());
}

/// The operator's list of what must not run unguarded is written by hand; it may not fall behind what the plugins declare.
#[test]
fn everything_a_plugin_says_can_be_switched_off_is_guarded_and_nothing_else() {
    let said: BTreeSet<String> = declared().into_iter().flat_map(|(_, ops)| ops).collect();
    let guarded: BTreeSet<String> = grants::protections()["space-features"].operations.iter().cloned().collect();
    assert_eq!(said, guarded);
}

#[test]
fn madar_shows_the_features_in_the_order_it_always_did() {
    let a = madar(|_| {}, vec![]).unwrap_or_else(|e| panic!("{e:#?}"));
    let al = who("alice");
    let s = a.team(&al, &[]);
    let got = a.ok(&al, "spaces.features", json!({"space": s}));
    let got: Vec<&str> = got["features"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(got, ["Tasks", "Comments", "Pages of a project", "History", "Export", "Timeline"]);
}

/// Switched off, a plugin cannot be asked what a Space should do with it: what was chosen for it waits.
#[test]
fn the_choice_for_a_plugin_that_is_away_is_kept() {
    let path = std::env::temp_dir().join(format!("madar-spaces-{}.db", std::process::id())).display().to_string();
    let _ = std::fs::remove_file(&path);
    let open = |timeline: bool| {
        madar(|p| {
            p.enabled.retain(|e| e != "@nuah/db-memory" && (timeline || e != "@madar/timeline"));
            p.enabled.push("@nuah/db-sqlite".into());
            p.settings.insert("@nuah/db-sqlite".into(), json!({"path": path}));
        }, vec![]).unwrap_or_else(|e| panic!("{e:#?}"))
    };
    let on = |a: &App, s: &str| a.ok(&who("alice"), "spaces.features", json!({"space": s}))["features"].as_array().unwrap().iter().filter(|f| f["enabled"] == true).map(|f| f["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let a = open(true);
    let s = a.team(&who("alice"), &[]);
    a.ok(&who("alice"), "spaces.set_features", json!({"space": s, "features": ["@madar/tasks", "@madar/pages", "@madar/timeline"]}));
    drop(a);
    let a = open(false);
    a.ok(&who("alice"), "spaces.set_features", json!({"space": s, "features": ["@madar/tasks"]}));
    assert_eq!(on(&a, &s), ["@madar/tasks"]);
    drop(a);
    assert_eq!(on(&open(true), &s), ["@madar/tasks", "@madar/timeline"]);
}

/// Of Madar's own plugins only Spaces.
fn without_projects(p: &mut Profile) {
    p.enabled.retain(|e| !e.starts_with("@madar/") || e == "@madar/spaces");
}

#[test]
fn spaces_work_with_projects_switched_off_and_none_is_deleted_blindly() {
    let a = madar(without_projects, vec![]).unwrap_or_else(|e| panic!("{e:#?}"));
    let (al, bo, eve) = (who("alice"), who("bob"), who("eve"));
    let s = a.team(&al, &[("bob", "viewer")]);
    a.ok(&al, "spaces.rename", json!({"space": s, "name": "Crew"}));
    assert_eq!(a.ok(&bo, "spaces.list", json!({}))["spaces"][1]["name"], "Crew");
    assert_eq!(a.err(&eve, "spaces.members", json!({"space": s})).category, Category::NotFound);
    // it may hold projects nobody can count now
    let e = a.err(&al, "spaces.delete", json!({"space": s, "cascade": true}));
    assert_eq!(e.key, "kernel.protection_missing", "{e}");
    assert_eq!(a.ok(&al, "spaces.members", json!({"space": s}))["members"].as_array().unwrap().len(), 2);
    // an instance that never had any says so in its configuration
    let a = madar(|p| { without_projects(p); p.points.clear(); }, vec![]).unwrap_or_else(|e| panic!("{e:#?}"));
    let s = a.team(&al, &[]);
    a.ok(&al, "spaces.delete", json!({"space": s}));
}

#[test]
fn a_space_goes_with_all_it_holds_or_not_at_all() {
    let lazy = Arc::new(AtomicBool::new(true));
    let a = madar(|p| {
        p.enabled.push("@test/shelves".into());
        p.grants.insert("@test/shelves".into(), vec!["call:@madar/spaces:spaces.check".into()]);
    }, vec![Arc::new(Shelves { lost: Default::default(), lazy: lazy.clone() })]).unwrap_or_else(|e| panic!("{e:#?}"));
    let al = who("alice");
    let s = a.team(&al, &[]);
    let p = id(&a.ok(&al, "projects.create", json!({"name": "Launch", "space": s})));
    a.ok(&al, "tasks.create", json!({"project": p, "title": "x"}));
    a.ok(&al, "shelves.add", json!({"space": s}));
    let e = a.err(&al, "spaces.delete", json!({"space": s}));
    assert!(e.message.starts_with("It holds 1 project and 1 shelf."), "{e}");
    // the project was deleted by then, and is back
    assert_eq!(a.err(&al, "spaces.delete", json!({"space": s, "cascade": true})).message, "It holds 1 shelf. Move them elsewhere, or delete the Space together with them.");
    while a.0.drain_listeners().unwrap() > 0 {}
    assert_eq!(a.ok(&al, "tasks.list", json!({"project": p}))["tasks"].as_array().unwrap().len(), 1);
    lazy.store(false, Ordering::Relaxed);
    a.ok(&al, "spaces.delete", json!({"space": s, "cascade": true}));
    assert_eq!(a.err(&al, "projects.get", json!({"project": p})).category, Category::NotFound);
}

/// A plugin added later, that works on projects and can be switched off.
struct Votes;
impl Plugin for Votes {
    fn manifest(&self) -> Manifest {
        serde_json::from_value(json!({
            "id": "@test/votes", "version": "1.0.0", "namespaces": ["votes"], "requires": {"plugins": ["@madar/projects"]},
            "provides": [{"extension_point": "spaces.feature", "data": {"id": "@test/votes", "name": "Votes", "operations": ["votes.list"]}}],
            "operations": {"votes.list": {"kind": "query", "permission": "projects.read", "resource": {"type": "projects.project", "id": "project"}, "output": {"type": "object"},
                "hooks": {"before": {"reads": ["project"], "veto": true}},
                "input": {"type": "object", "required": ["project"], "properties": {"project": {"type": "string"}}}}}
        })).unwrap()
    }
    fn bind(&self, b: &mut Bindings) {
        b.op("votes.list", |_, _| Ok(json!({})));
        b.provide("spaces.feature", |_, _| Ok(json!({})));
    }
}

#[test]
fn a_plugin_added_later_is_guarded_without_a_change_in_spaces_or_projects() {
    let grant = "hook:before:@test/votes:votes.list:reads=project;veto";
    let start = |granted: bool| madar(|p| {
        p.enabled.push("@test/votes".into());
        if granted {
            p.grants.get_mut("@madar/projects").unwrap().push(grant.into());
        }
    }, vec![Arc::new(Votes)]);
    let e = start(false).err().expect("a guard nobody agreed to is not left out in silence");
    assert!(e.iter().any(|p| p.code == "hook_not_granted" && p.message.contains(grant)), "{e:#?}");
    let a = start(true).unwrap_or_else(|e| panic!("{e:#?}"));
    let al = who("alice");
    let s = a.team(&al, &[]);
    let p = id(&a.ok(&al, "projects.create", json!({"name": "Launch", "space": s})));
    let mine = id(&a.ok(&al, "projects.create", json!({"name": "Mine"})));
    a.ok(&al, "votes.list", json!({"project": p}));
    a.ok(&al, "spaces.set_features", json!({"space": s, "features": ["@madar/tasks"]}));
    assert_eq!(a.err(&al, "votes.list", json!({"project": p})).message, "Votes is switched off in this Space");
    a.ok(&al, "votes.list", json!({"project": mine}));
    assert_eq!(a.err(&who("eve"), "votes.list", json!({"project": p})).category, Category::NotFound);
}

// ---- an instance that is already there -------------------------------------------------------------

/// What Spaces were given to look after projects goes to Projects, once; what a person took away does not come back.
#[test]
fn an_older_configuration_hands_the_guard_from_spaces_to_projects() {
    use nuah_shell::Product;
    let old = || setup::profile_from_json(&serde_json::from_str(include_str!("fixtures/upgrade/nuah-0.6.0.json")).unwrap()).unwrap();
    let mut p = old();
    let notes = Madar.upgrade_profile(&mut p);
    assert!(notes.iter().any(|n| n.contains("@madar/projects") && n.contains("Space")), "{notes:?}");
    for who in ["@madar/spaces", "@madar/projects"] {
        let (got, want): (BTreeSet<_>, BTreeSet<_>) = (p.grants[who].iter().cloned().collect(), grants::grants()[who].iter().cloned().collect());
        assert_eq!(got, want, "{who}");
    }
    assert_eq!((&p.protections, &p.points), (&grants::protections(), &grants::points()));
    assert!(Core::check_for_setup(&Distribution { name: "madar".into(), catalog: full_catalog(), profile: p.clone() }).is_empty());
    p.points.clear();
    assert!(Madar.upgrade_profile(&mut p).is_empty());
    assert!(p.points.is_empty());

    let mut p = old();
    p.protections.clear();
    Madar.upgrade_profile(&mut p);
    assert!(p.protections.is_empty(), "a guard that was taken away stays away");
}
