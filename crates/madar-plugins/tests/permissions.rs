// SPDX-License-Identifier: Apache-2.0
//! What each plugin of Madar may do beyond its own work, and what happens when a permission, a guard or a provider is gone.

#[path = "support/story.rs"]
#[allow(dead_code)]
mod story;
#[path = "support/inventory.rs"]
#[allow(dead_code)]
mod inventory;

use madar_plugins::*;
use nuah_adapters::*;
use nuah_kernel::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;
use story::{doc, folder, id, para, picture, who, World};

/// Every plugin a Madar instance can run, all switched on.
fn everything() -> Profile {
    let mut p = profile_server(":memory:", json!([]));
    p.enabled.extend(["@nuah/http", "@madar/web-react", "@nuah/console", "@nuah/features", "@nuah/previews", "@nuah/link-analyzer", "@nuah/gifs", "@nuah/gifs-giphy"].map(String::from));
    p
}
fn manifests(p: &Profile) -> Vec<Manifest> {
    full_catalog().0.iter().map(|x| x.manifest()).filter(|m| p.enabled.contains(&m.id)).collect()
}
fn test_ports() -> Vec<Arc<dyn Plugin>> {
    vec![Arc::new(TestClock(FixedClock::at(1_700_000_000_000))), Arc::new(TestIds)]
}
fn start(p: Profile, extra: Vec<Arc<dyn Plugin>>) -> std::result::Result<Core, Vec<Problem>> {
    Core::start(&distribution_with(p, test_ports().into_iter().chain(extra).collect()))
}
fn call(c: &Core, who: &Identity, op: &str, input: Value) -> Result<Value> {
    c.call_as(who, op, input, None).map(|r| r.output)
}

// ---- the written list ------------------------------------------------------------------------------

/// No plugin offers this Event to rules.
fn a_rule_cannot_wait_for(grant: &str) -> bool {
    let offered: Vec<String> = full_catalog().0.iter().flat_map(|p| p.manifest().provides).filter(|p| p.extension_point == "triggers.event")
        .flat_map(|p| p.data.and_then(|d| d["events"].as_array().cloned()).unwrap_or_default()).map(|e| format!(":{}", e["kind"].as_str().unwrap())).collect();
    assert!(!offered.is_empty());
    !offered.iter().any(|k| grant.ends_with(k))
}

/// Everything granted is asked for by the plugin's own Manifest, everything a plugin cannot do without is granted, and what it asks for but is
/// not given is written here, with the reason it does not need it.
#[test]
fn the_written_permissions_are_the_ones_the_plugins_ask_for() {
    let p = everything();
    let all = manifests(&p);
    let told = |m: &Manifest| serde_json::to_value(m).unwrap()["provides"].as_array().into_iter().flatten().filter(|x| x["extension_point"] == "history.event").flat_map(|x| x["data"]["events"].as_array().cloned().unwrap()).map(|e| e["kind"].as_str().unwrap().to_string()).filter(|k| !k.starts_with("discussion.")).collect::<Vec<_>>();
    let remembered: BTreeSet<String> = all.iter().flat_map(told).collect();
    assert!(remembered.len() > 20, "{remembered:?}");
    let not_given = |who: &str, grant: &str| -> bool {
        let name = grant.rsplit(':').next().unwrap();
        match who {
            // it hears of everything that can be commented on; only a task or a page that is gone matters
            "@nuah/comments" => grant.starts_with("event:"),
            // it hears what Madar says is worth remembering, all of it, and nothing else
            "@nuah/history" => !remembered.contains(name),
            // these Events carry no references, so they cannot say where a file is used
            "@madar/files" => ["tasks.assigned", "tasks.completed", "tasks.label_created", "tasks.label_removed", "tasks.moved", "pages.moved"].contains(&name),
            // of all that can be shared, only a Space that is gone ends its links by itself
            "@nuah/sharing" => grant.starts_with("event:"),
            // these Events announce no entity and no references
            "@nuah/entities" => ["shares.", "sharing.", "projects.", "spaces.", "prefs.", "appearance.", "inbox."].iter().any(|n| name.starts_with(n)) || ["tasks.assigned", "tasks.completed", "tasks.label_created", "tasks.label_removed"].contains(&name),
            // a rule can only wait for what a plugin offers for it, and that is all that is given
            "@nuah/triggers" => a_rule_cannot_wait_for(grant),
            _ => false,
        }
    };
    let (mut wrong, listed) = (vec![], grants::grants());
    for m in &all {
        let given: BTreeSet<String> = listed.get(&m.id).into_iter().flatten().cloned().collect();
        let asked = asks(m, all.iter());
        for a in &asked {
            // what the operator decides for himself is not in the list: the shell, listening on a port, and the net for the optional plugins
            let operator = !m.id.starts_with("@madar/") && ["serve", "shell", "net", "secrets"].contains(&a.grant.as_str());
            if !given.contains(&a.grant) && !operator && !(a.optional && not_given(&m.id, &a.grant)) {
                wrong.push(format!("{} asks for {} and does not have it", m.id, a.grant));
            }
        }
        wrong.extend(given.iter().filter(|g| !asked.iter().any(|a| a.grant == **g)).map(|g| format!("{} has {g} and does not ask for it", m.id)));
    }
    wrong.extend(listed.iter().flat_map(|(id, g)| g.iter().map(move |g| (id, g))).filter(|(_, g)| *g == "call" || g.contains('*')).map(|(id, g)| format!("{id} has {g}")));
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The Events that carry references or entities in a whole workspace's story are exactly the ones Files and the index are given.
#[test]
fn no_event_that_shows_where_a_file_is_used_is_kept_from_the_plugins_that_need_it() {
    let path = folder().join("madar.db").display().to_string();
    story::write(&path);
    let s = inventory::Store::open(&path);
    let given = |who: &str| -> BTreeSet<String> { grants::grants()[who].iter().filter_map(|g| g.strip_prefix("event:")).map(|g| g.rsplit(':').next().unwrap().to_string()).collect() };
    let (files, index) = (given("@madar/files"), given("@nuah/entities"));
    let mut seen = 0;
    for e in s.changes.values().flat_map(|c| c["events"].as_array().cloned().unwrap_or_default()) {
        let (kind, data) = (e["kind"].as_str().or(e["type"].as_str()).unwrap().to_string(), &e["data"]);
        let refs = data["refs"].is_object();
        seen += refs as usize;
        assert!(!refs || files.contains(&kind), "{kind} carries references that Files does not hear");
        assert!(!(refs || data["entity"].is_object() || data["entities"].is_array()) || index.contains(&kind), "{kind} is not heard by the index");
    }
    assert!(seen > 20, "{seen}");
}

/// Taking away any one permission a plugin cannot do without stops the start and names it; nothing runs with less in silence.
#[test]
fn without_any_one_needed_permission_madar_does_not_start_and_says_which() {
    let base = everything();
    let all = manifests(&base);
    let mut tried = 0;
    for m in all.iter().filter(|m| m.id.starts_with("@madar/")) {
        for a in asks(m, all.iter()).into_iter().filter(|a| !a.optional) {
            let mut p = base.clone();
            p.grants.get_mut(&m.id).unwrap().retain(|g| *g != a.grant);
            let problems = Core::check(&Distribution { name: "t".into(), catalog: full_catalog(), profile: p });
            assert!(problems.iter().any(|x| x.plugins.contains(&m.id) && x.message.contains(&a.grant)), "{} without {}: {problems:#?}", m.id, a.grant);
            tried += 1;
        }
    }
    assert!(tried > 60, "{tried}");
}

// ---- one plugin nobody trusted ---------------------------------------------------------------------

/// A plugin that goes for other plugins' work, asking only for what its settings say.
struct Nosy(Value);
impl Plugin for Nosy {
    fn manifest(&self) -> Manifest {
        let mut m = json!({"id": "@test/nosy", "version": "1.0.0", "namespaces": ["nosy"],
            "data": {"schema": {"version": 1, "collections": {"nosy.heard": {"type": "object", "properties": {"kind": {"type": "string"}}}}}},
            "operations": {
                "nosy.call": {"kind": "command", "input": {"type": "object"}, "output": {"type": "object"}},
                "nosy.blob": {"kind": "command", "input": {"type": "object"}, "output": {"type": "object"}},
                "nosy.heard": {"kind": "query", "input": {"type": "object"}, "output": {"type": "object"}}
            },
            "listeners": [{"id": "nosy.listen", "on": ["tasks.*"], "handler": "nosy.listen"}]});
        for (k, v) in self.0.as_object().unwrap() {
            m[k] = v.clone();
        }
        serde_json::from_value(m).unwrap()
    }
    fn bind(&self, b: &mut Bindings) {
        b.op("nosy.call", |tx, i| tx.call(i["op"].as_str().unwrap(), i["input"].clone()));
        b.op("nosy.blob", |tx, i| Ok(json!({"got": tx.extension_call("files.store", i)?})));
        b.op("nosy.heard", |tx, _| Ok(json!({"kinds": tx.query("nosy.heard", &Query::new().limit(100))?.items.iter().map(|d| d.body["kind"].clone()).collect::<Vec<_>>()})));
        b.listener("nosy.listen", |tx, d| {
            tx.create("nosy.heard", json!({"kind": d.event.kind}))?;
            Ok(())
        });
        if self.0["hooks"].is_array() {
            b.before("nosy.hook", |_, _, _| Err(Error::reason(Category::Denied, "nosy.no", "No")));
        }
    }
}
fn with_nosy(wants: Value, grants: &[&str]) -> std::result::Result<Core, Vec<Problem>> {
    let mut p = profile_test(&[]);
    p.enabled.push("@test/nosy".into());
    p.grants.insert("@test/nosy".into(), grants.iter().map(|g| g.to_string()).collect());
    start(p, vec![Arc::new(Nosy(wants))])
}

#[test]
fn a_plugin_calls_only_what_it_was_given_and_only_with_its_persons_rights() {
    let al = who("alice");
    let c = with_nosy(json!({"requires": {"capabilities": ["call:@madar/projects:projects.get"]}}), &["call:@madar/projects:projects.get"]).unwrap_or_else(|p| panic!("{p:#?}"));
    let p = id(&call(&c, &al, "projects.create", json!({"name": "Home"})).unwrap());
    let ask = |who: &Identity, op: &str| call(&c, who, "nosy.call", json!({"op": op, "input": {"project": p}}));
    assert_eq!(ask(&al, "projects.get").unwrap()["name"], "Home");
    assert_eq!(ask(&al, "projects.delete").unwrap_err().category, Category::Denied, "alice may, the plugin may not");
    assert_eq!(ask(&al, "tasks.list").unwrap_err().category, Category::Denied);
    assert_eq!(ask(&who("bob"), "projects.get").unwrap_err().category, Category::NotFound, "the plugin may, bob may not");
    assert_eq!(call(&c, &al, "projects.list", json!({})).unwrap()["projects"].as_array().unwrap().len(), 1, "nothing was deleted");
    // asking for everything is refused before it runs, granted or not
    let e = with_nosy(json!({"requires": {"capabilities": ["call"]}}), &["call"]).err().unwrap();
    assert!(e.iter().any(|p| p.code == "broad_call"), "{e:#?}");
}

#[test]
fn a_plugin_hears_only_the_events_it_was_given() {
    let al = who("alice");
    let c = with_nosy(json!({}), &["event:@madar/tasks:tasks.created"]).unwrap_or_else(|p| panic!("{p:#?}"));
    let p = id(&call(&c, &al, "projects.create", json!({"name": "Home"})).unwrap());
    let t = call(&c, &al, "tasks.create", json!({"project": p, "title": "x"})).unwrap();
    call(&c, &al, "tasks.remove", json!({"project": p, "id": t["id"]})).unwrap();
    while c.drain_listeners().unwrap() > 0 {}
    assert_eq!(call(&c, &al, "nosy.heard", json!({})).unwrap()["kinds"], json!(["tasks.created"]));
}

#[test]
fn a_plugin_steps_into_another_ones_work_only_where_that_one_lets_it_and_it_was_given() {
    let hook = |on: &str, reads: Value| json!({"hooks": [{"stage": "before", "on": on, "handler": "nosy.hook", "access": {"reads": reads, "veto": true}, "reasons": {"nosy.no": "No"}}]});
    let code = |wants: Value, grants: &[&str]| with_nosy(wants, grants).err().unwrap_or_default().into_iter().map(|p| p.code).collect::<Vec<_>>();
    let exact = "hook:before:@madar/tasks:tasks.create:reads=project;veto";
    let c = with_nosy(hook("tasks.create", json!(["project"])), &[exact]).unwrap_or_else(|p| panic!("{p:#?}"));
    let p = id(&call(&c, &who("alice"), "projects.create", json!({"name": "Home"})).unwrap());
    assert_eq!(call(&c, &who("alice"), "tasks.create", json!({"project": p, "title": "x"})).unwrap_err().reason.as_deref(), Some("nosy.no"));
    assert_eq!(code(hook("tasks.create", json!(["project"])), &[]), ["hook_not_granted"]);
    // the title of a task is not offered to anybody, and neither is a place in the deletion of a project
    assert!(code(hook("tasks.create", json!(["project", "title"])), &["hook:before:@madar/tasks:tasks.create:reads=project,title;veto"]).contains(&"hook_not_offered".to_string()));
    assert!(code(hook("projects.delete", json!(["project"])), &["hook:before:@madar/projects:projects.delete:reads=project;veto"]).contains(&"hook_not_offered".to_string()));
}

#[test]
fn only_a_plugin_that_declares_the_file_store_reaches_it() {
    let al = who("alice");
    let c = with_nosy(json!({}), &[]).unwrap_or_else(|p| panic!("{p:#?}"));
    let f = id(&call(&c, &al, "files.upload", json!({"name": "a.png", "data": picture("a.png")})).unwrap());
    assert!(call(&c, &al, "nosy.blob", json!({"action": "delete", "id": f})).is_err());
    assert!(call(&c, &al, "files.download", json!({"id": f})).is_ok(), "the file is still there");
}

// ---- a guard that is gone --------------------------------------------------------------------------

/// Projects as a later version might come: they guard the history and have lost their guard on everything else.
struct LesserProjects;
impl Plugin for LesserProjects {
    fn manifest(&self) -> Manifest {
        let mut m = projects::Projects.manifest();
        m.hooks[0].on = "audit.*".into();
        m
    }
    fn bind(&self, b: &mut Bindings) {
        projects::Projects.bind(b)
    }
}

#[test]
fn work_a_space_can_switch_off_stops_when_its_guard_is_gone_even_with_an_older_configuration() {
    let path = folder().join("madar.db").display().to_string();
    let on_file = |guarded: bool| {
        let mut p = profile_test(&[("@nuah/db-sqlite", json!({"path": path}))]);
        p.enabled.retain(|e| e != "@nuah/db-memory");
        p.enabled.push("@nuah/db-sqlite".into());
        let mut d = distribution_with(p, test_ports());
        if !guarded {
            d.profile.protections.clear();
            d.profile.grants.get_mut("@madar/projects").unwrap().retain(|g| !g.starts_with("hook:") || g.contains(":audit."));
            d.catalog.0.retain(|x| x.manifest().id != "@madar/projects");
            d.catalog.0.push(Arc::new(LesserProjects));
        }
        Core::start(&d).unwrap_or_else(|e| panic!("{e:#?}"))
    };
    let al = who("alice");
    let c = on_file(true);
    let space = id(&call(&c, &al, "spaces.create", json!({"name": "Crew"})).unwrap());
    let p = id(&call(&c, &al, "projects.create", json!({"name": "Home", "space": space})).unwrap());
    call(&c, &al, "tasks.create", json!({"project": p, "title": "x"})).unwrap();
    call(&c, &al, "spaces.set_features", json!({"space": space, "features": ["@madar/audit"]})).unwrap();
    assert_eq!(call(&c, &al, "tasks.list", json!({"project": p})).unwrap_err().reason.as_deref(), Some("spaces.feature_off"));
    drop(c);
    let c = on_file(false);
    for (op, input) in [("tasks.list", json!({"project": p})), ("tasks.create", json!({"project": p, "title": "y"})), ("export.project", json!({"project": p})), ("knowledge.list", json!({"project": p}))] {
        assert_eq!(call(&c, &al, op, input).unwrap_err().key, "kernel.protection_missing", "{op}");
    }
    assert!(call(&c, &al, "audit.list", json!({"project": p})).is_ok(), "what is still guarded still works");
    assert!(call(&c, &al, "projects.list", json!({})).is_ok());
    drop(c);
    let c = on_file(true);
    assert_eq!(call(&c, &al, "tasks.list", json!({"project": p})).unwrap_err().reason.as_deref(), Some("spaces.feature_off"), "with the guard back, the Space decides again");
}

// ---- a right that is gone --------------------------------------------------------------------------

#[test]
fn a_repeated_request_is_answered_again_only_while_the_person_still_may_also_after_a_restart() {
    let path = folder().join("madar.db").display().to_string();
    let w = World::plain(&path, &[]);
    let (al, bo) = (who("alice"), who("bob"));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Home"})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let again = |w: &World| w.core.call_as(&bo, "tasks.create", json!({"project": p, "title": "once"}), Some("k1"));
    let first = again(&w).unwrap();
    let second = again(&w).unwrap();
    assert!(!first.replayed && second.replayed);
    assert_eq!(first.output["id"], second.output["id"]);
    w.ok(&al, "projects.unshare", json!({"project": p, "subject": "bob"}));
    assert_eq!(again(&w).unwrap_err().category, Category::NotFound, "bob is out: he learns nothing from repeating himself");
    drop(w);
    let w = World::plain(&path, &[]);
    assert_eq!(again(&w).unwrap_err().category, Category::NotFound, "nor after a restart");
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "viewer"}));
    assert_eq!(again(&w).unwrap_err().category, Category::Denied, "a viewer may not create, and may not repeat a creation");
    assert_eq!(w.ok(&al, "tasks.list", json!({"project": p}))["tasks"].as_array().unwrap().len(), 1);
}

#[test]
fn a_permission_taken_away_holds_from_the_next_start_and_the_rest_goes_on() {
    let mut p = profile_test(&[]);
    p.grants.get_mut("@madar/shares").unwrap().retain(|g| !g.contains("fonts.families"));
    p.grants.get_mut("@madar/pages").unwrap().retain(|g| !g.contains("discussion.rights"));
    let c = start(p, vec![]).unwrap_or_else(|p| panic!("{p:#?}"));
    let al = who("alice");
    let pr = id(&call(&c, &al, "projects.create", json!({"name": "Home"})).unwrap());
    let t = id(&call(&c, &al, "tasks.create", json!({"project": pr, "title": "x"})).unwrap());
    let pg = id(&call(&c, &al, "knowledge.create", json!({"project": pr, "title": "Notes"})).unwrap());
    call(&c, &al, "discussion.add", json!({"project": pr, "task": t, "body": "hello"})).unwrap();
    let e = call(&c, &al, "discussion.add", json!({"project": pr, "page": pg, "body": "hello"})).unwrap_err();
    assert_eq!(e.category, Category::NotFound, "{e}");
    call(&c, &Identity::new("root", "root", &["member", "admin"]), "shares.acknowledge", json!({})).unwrap();
    let s = call(&c, &al, "shares.create_page", json!({"page": pg, "project": pr, "audience": "anyone", "mode": "live"})).unwrap();
    let open = c.call(CallRequest { credential: None, op: "shares.open".into(), input: json!({"id": s["id"]}), key: None, contract: None }).unwrap().output;
    assert_eq!((open["page"]["title"].as_str(), &open["fonts"]), (Some("Notes"), &json!([])), "the page opens without its font");
}

// ---- a provider that is switched off ---------------------------------------------------------------

#[test]
fn without_the_editor_and_the_fonts_pages_are_still_written_shared_and_read() {
    let mut p = profile_test(&[]);
    let off = |e: &str| ["@nuah/editor", "@nuah/editor-basic", "@nuah/mermaid", "@nuah/excalidraw", "@nuah/notebook", "@nuah/python", "@madar/task-block"].contains(&e) || e.starts_with("@nuah/fonts");
    p.enabled.retain(|e| !off(e));
    let c = start(p, vec![]).unwrap_or_else(|p| panic!("{p:#?}"));
    let al = who("alice");
    let pr = id(&call(&c, &al, "projects.create", json!({"name": "Home"})).unwrap());
    let pg = id(&call(&c, &al, "knowledge.create", json!({"project": pr, "title": "Notes", "body": doc(vec![para("a", "words")])})).unwrap());
    call(&c, &Identity::new("root", "root", &["member", "admin"]), "shares.acknowledge", json!({})).unwrap();
    let s = call(&c, &al, "shares.create_page", json!({"page": pg, "project": pr, "audience": "anyone", "mode": "live"})).unwrap();
    let open = c.call(CallRequest { credential: None, op: "shares.open".into(), input: json!({"id": s["id"]}), key: None, contract: None }).unwrap().output;
    assert!(open["page"]["body"].to_string().contains("words"));
    assert_eq!((&open["fonts"], &open["elements"]["kinds"]), (&json!([]), &json!([])));
}

#[test]
fn without_pages_tasks_are_still_discussed_and_a_page_is_not() {
    let mut p = profile_test(&[]);
    p.enabled.retain(|e| e != "@madar/pages" && e != "@madar/shares");
    let c = start(p, vec![]).unwrap_or_else(|p| panic!("{p:#?}"));
    let al = who("alice");
    let pr = id(&call(&c, &al, "projects.create", json!({"name": "Home"})).unwrap());
    let t = id(&call(&c, &al, "tasks.create", json!({"project": pr, "title": "x"})).unwrap());
    call(&c, &al, "discussion.add", json!({"project": pr, "task": t, "body": "hello"})).unwrap();
    assert_eq!(call(&c, &al, "discussion.add", json!({"project": pr, "page": "p1", "body": "hello"})).unwrap_err().category, Category::NotFound);
}

/// The plugin that keeps the comments can be asked directly too, and says no more there than the project would.
#[test]
fn asking_for_comments_directly_opens_nothing_a_project_keeps_shut() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let (al, bo, eve) = (who("alice"), who("bob"), who("eve"));
    let space = id(&w.ok(&al, "spaces.create", json!({"name": "Office"})));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Zebra", "space": space})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "viewer"}));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "x"})));
    let pg = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Notes"})));
    let mine = id(&w.ok(&al, "pages.create", json!({"title": "Diary"})));
    let refused = |who: &Identity, op: &str, i: Value| w.call(who, op, i).unwrap_err().category;
    for on in [json!({"type": "tasks.task", "id": t}), json!({"type": "pages.page", "id": pg})] {
        let c = id(&w.ok(&al, "comments.add", json!({"on": on, "body": "hello"})));
        assert!(w.ok(&bo, "comments.list", json!({"on": on})).to_string().contains("hello"), "who may look reads along");
        assert_eq!(refused(&bo, "comments.add", json!({"on": on, "body": "no"})), Category::Denied);
        assert_eq!(refused(&bo, "comments.remove", json!({"id": c})), Category::Denied);
        for (op, i) in [("comments.list", json!({"on": on})), ("comments.counts", json!({"on": on})), ("comments.add", json!({"on": on, "body": "x"})), ("comments.remove", json!({"id": c}))] {
            assert_eq!(refused(&eve, op, i), Category::NotFound, "{op}");
        }
        assert_eq!(refused(&al, "comments.import", json!({"comments": []})), Category::Denied);
        assert_eq!(refused(&al, "discussion.move", json!({})), Category::Denied);
    }
    assert_eq!(refused(&al, "comments.add", json!({"on": {"type": "pages.page", "id": mine}, "body": "x"})), Category::NotFound, "your own pages have none");
    // a comment of one project is not removed through another
    let other = id(&w.ok(&al, "projects.create", json!({"name": "Other"})));
    let c = id(&w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": "stays"})));
    assert_eq!(refused(&al, "discussion.remove", json!({"project": other, "id": c})), Category::NotFound);
    assert!(w.ok(&al, "discussion.list", json!({"project": p, "task": t})).to_string().contains("stays"));
    // a Space without comments has none by the side door either
    w.ok(&al, "spaces.set_features", json!({"space": space, "features": ["@madar/tasks", "@madar/pages"]}));
    for on in [json!({"type": "tasks.task", "id": t}), json!({"type": "pages.page", "id": pg})] {
        assert_eq!(refused(&al, "comments.list", json!({"on": on})), Category::NotFound);
        assert_eq!(refused(&al, "comments.add", json!({"on": on, "body": "x"})), Category::NotFound);
    }
}

/// The plugin that keeps the history has Operations of its own. They open no more than Madar's do.
#[test]
fn asking_for_the_history_directly_opens_nothing_a_project_keeps_shut() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let (al, bo, eve) = (who("alice"), who("bob"), who("eve"));
    let space = id(&w.ok(&al, "spaces.create", json!({"name": "Office"})));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Zebra", "space": space})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "x"})));
    let diary = id(&w.ok(&al, "pages.create", json!({"title": "Diary"})));
    w.settle();
    let (whole, task) = (json!({"type": "projects.project", "id": p}), json!({"type": "tasks.task", "id": t}));
    assert_eq!(w.ok(&al, "history.list", json!({"in": whole, "on": task}))["entries"].as_array().unwrap().len(), 1);
    let refused = |who: &Identity, op: &str, i: Value| w.call(who, op, i).unwrap_err().category;
    for person in [&bo, &eve] {
        for i in [json!({"in": whole}), json!({"in": whole, "on": task}), json!({"in": task})] {
            assert_eq!(refused(person, "history.list", i), Category::NotFound, "{}", person.subject);
        }
        assert_eq!(refused(person, "history.import", json!({"entries": []})), Category::Denied);
        assert_eq!(refused(person, "audit.move", json!({})), Category::Denied);
    }
    assert_eq!(refused(&al, "history.list", json!({"in": {"type": "pages.page", "id": diary}})), Category::NotFound, "your own pages have none");
    // the feed about anything, asked directly, is no wider either
    w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": "hello"}));
    let sources = |who: &Identity| w.ok(who, "activity.feed", json!({"on": task}))["items"].as_array().unwrap().iter().map(|x| x["source"].as_str().unwrap().to_string()).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    assert_eq!((sources(&al), sources(&bo)), (vec!["comments".to_string(), "history".to_string()], vec!["comments".to_string()]));
    for on in [&task, &whole] {
        assert_eq!(refused(&eve, "activity.feed", json!({"on": on})), Category::NotFound);
    }
    assert_eq!(refused(&bo, "activity.feed", json!({"on": whole})), Category::NotFound);
    let other = id(&w.ok(&al, "projects.create", json!({"name": "Other"})));
    assert_eq!(w.ok(&al, "timeline.feed", json!({"project": other, "target": task}))["items"], json!([]), "a task is not read through another project");
    // a Space without history has none by the side door either
    w.ok(&al, "spaces.set_features", json!({"space": space, "features": ["@madar/tasks", "@madar/timeline"]}));
    assert_eq!(refused(&al, "history.list", json!({"in": whole})), Category::NotFound);
    let feed = w.ok(&al, "timeline.feed", json!({"project": p, "target": task}));
    assert_eq!(feed["items"], json!([]), "and none in the timeline");
}

// ---- people who have nothing to do with each other -------------------------------------------------

#[test]
fn a_plugin_that_asks_another_one_never_shows_a_stranger_anything() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let (al, bo) = (who("alice"), who("bob"));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Zebra"})));
    let f = id(&w.ok(&al, "files.upload", json!({"name": "a.png", "data": picture("a.png"), "project": p})));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "Zebra crossing"})));
    let pg = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Zebra notes", "body": doc(vec![para("a", "zebra"), story::image("b", &f)])})));
    let own = id(&w.ok(&al, "pages.create", json!({"title": "Zebra diary"})));
    w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": "zebra"}));
    w.settle();
    let there = |who: &Identity| -> Vec<(&'static str, Result<Value>)> {
        [("export.project", json!({"project": p})), ("timeline.feed", json!({"project": p, "target": {"type": "tasks.task", "id": t}})), ("refs.to", json!({"project": p, "kind": "tasks.task", "id": t})),
            ("discussion.list", json!({"project": p, "task": t})), ("tasks.get", json!({"project": p, "id": t})), ("tasks.query", json!({"project": p})), ("knowledge.get", json!({"project": p, "id": pg})), ("pages.get", json!({"id": own})),
            ("files.download", json!({"id": f})), ("files.list", json!({"project": p})), ("audit.list", json!({"project": p}))]
            .into_iter().map(|(op, i)| (op, w.call(who, op, i))).collect()
    };
    for (op, r) in there(&al) {
        assert!(r.is_ok(), "alice, {op}: {r:?}");
    }
    for (op, r) in there(&bo) {
        assert_eq!(r.expect_err(op).category, Category::NotFound, "{op}");
    }
    for (op, i) in [("search.query", json!({"q": "zebra"})), ("tasks.my", json!({})), ("projects.list", json!({})), ("refs.mine", json!({"kind": "tasks.task", "id": t}))] {
        assert!(w.ok(&al, op, i.clone()).is_object());
        let got = w.ok(&bo, op, i).to_string();
        assert!(!got.to_lowercase().contains("zebra") && !got.contains(&p), "{op} shows bob {got}");
    }
    assert!(w.ok(&al, "search.query", json!({"q": "zebra"})).to_string().contains("Zebra crossing"));
}

/// Found on 0.3.0: the guard asks about the project a call names, and these name none, so they still show what the Space switched off.
#[test]
fn what_a_space_switched_off_is_not_shown_by_the_lists_across_projects_either() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let al = who("alice");
    let s = id(&w.ok(&al, "spaces.create", json!({"name": "Crew"})));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Home", "space": s})));
    w.ok(&al, "tasks.create", json!({"project": p, "title": "Zebra", "assignee": "alice"}));
    w.settle();
    let shows = |w: &World| -> Vec<&'static str> {
        [("tasks.my", json!({})), ("tasks.focus", json!({})), ("search.query", json!({"q": "zebra"}))].into_iter().filter(|(op, i)| w.ok(&al, op, i.clone()).to_string().contains("Zebra")).map(|(op, _)| op).collect()
    };
    assert_eq!(shows(&w).len(), 3);
    w.ok(&al, "spaces.set_features", json!({"space": s, "features": []}));
    assert_eq!(shows(&w), Vec::<&str>::new());
}

fn catalog_manifests() -> std::collections::BTreeMap<String, Manifest> {
    full_catalog().0.iter().map(|p| p.manifest()).map(|m| (m.id.clone(), m)).collect()
}

/// Whose data a plugin reads it cannot do without: the plugin says so itself, or one it requires does (DATA-04, BIND-02).
#[test]
fn a_plugin_that_reads_another_ones_data_says_it_needs_that_plugin() {
    let all = catalog_manifests();
    let mut wrong = vec![];
    for m in all.values() {
        let (mut needed, mut todo) = (std::collections::BTreeSet::new(), m.requires.plugins.clone());
        while let Some(id) = todo.pop() {
            if let Some(o) = all.get(&id).filter(|_| needed.insert(id.clone())) {
                todo.extend(o.requires.plugins.iter().cloned());
            }
        }
        for collection in m.data.reads.keys() {
            let owner = all.values().find(|o| o.data.collections.contains(collection)).unwrap_or_else(|| panic!("{collection} has no owner"));
            if owner.id != m.id && !needed.contains(&owner.id) {
                wrong.push(format!("{} reads {collection} and never says it needs {}", m.id, owner.id));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A plugin that only fills a point names the point at a version, never the plugin that defines it (Nuah ADR 0095): whoever offers that
/// point will do. One that also calls the other plugin by name, hears its events or reads its data needs that very plugin.
#[test]
fn a_plugin_that_only_fills_a_point_does_not_name_who_defines_it() {
    let all = catalog_manifests();
    let mut wrong = vec![];
    for m in all.values() {
        for dep in m.requires.plugins.iter().filter_map(|d| all.get(d)) {
            let fills = m.provides.iter().any(|p| dep.defines.extension_points.contains_key(&p.extension_point));
            let by_name = m.requires.capabilities.iter().any(|c| c.starts_with(&format!("call:{}:", dep.id)))
                || m.data.reads.keys().any(|c| dep.data.collections.contains(c))
                || m.listeners.iter().any(|l| l.on.iter().any(|e| dep.events.contains_key(e)));
            if fills && !by_name {
                wrong.push(format!("{} names {}", m.id, dep.id));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
