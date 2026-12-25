// SPDX-License-Identifier: Apache-2.0
//! Until 0.6.0 Madar kept its shared links itself. The first start of a later version hands them over to `@nuah/sharing`: every link that was
//! given out opens the same thing for the same people, and a second start finds nothing to do. And what a link may never do: outlive the
//! right of whoever made it, or open by the side door what Madar keeps shut.

mod support;
use madar_plugins::*;
use nuah_kernel::*;
use nuah_shell::Product;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use support::{inventory::Store, story::*};

/// Puts the shared links of a file back to where 0.6.0 kept them, as it wrote them. A PIN could be read then.
fn as_0_6_0(path: &str, pin: &str) {
    let s = Store::open(path);
    let c = Connection::open(path).unwrap();
    let put = |to: &str, id: &str, body: Value| {
        c.execute("INSERT INTO docs (collection,id,rev,changed_at,deleted,owner,body) VALUES (?1,?2,1,?3,0,'@madar/shares',?4)", params![to, id, START, body.to_string()]).unwrap();
    };
    let links: std::collections::BTreeMap<&str, &Value> = s.live("sharing.links").map(|(i, r)| (i, &r.body)).collect();
    for (id, b) in &links {
        let (kind, item) = b["on"].as_str().unwrap().split_once(':').unwrap();
        let mut old = json!({"kind": if kind == "spaces.space" { "space" } else { "page" }, "title": b["title"], "subdomain": b["name"], "audience": b["audience"], "pin": b["pin"].as_str().map(|_| pin),
            "people": b["people"], "mode": b["mode"], "release": b["release"], "include_children": kind == "spaces.space" || b["options"]["children"] == true, "created_by": b["created_by"], "created_at": b["created_at"]});
        if kind == "spaces.space" {
            old["space"] = json!(item);
        } else {
            (old["page"], old["project"]) = (json!(item), b["options"]["project"].clone());
        }
        put("shares.shares", id, old);
    }
    for (id, r) in s.live("sharing.releases") {
        put("shares.releases", id, json!({"share": r.body["link"], "number": r.body["number"], "at": r.body["at"], "by": r.body["by"], "count": r.body["count"], "sig": "s"}));
    }
    for (_, r) in s.live("sharing.snapshots") {
        let rel = r.body["release"].as_str().unwrap();
        let (share, n) = rel.split_once(':').unwrap();
        let (p, a) = (&r.body["part"], &r.body["part"]["about"]);
        let project = s.get("pages.pages", p["id"].as_str().unwrap()).unwrap().body["project"].clone();
        put("shares.snapshots", &format!("{rel}:{}", p["id"].as_str().unwrap()), json!({"share": share, "rel": rel, "release": n.parse::<i64>().unwrap(),
            "item": {"page": p["id"], "project": project, "project_name": a["group_name"], "parent": a["parent"], "title": a["title"], "icon": a["icon"], "position": a["position"], "folder": a["folder"], "body": p["data"]["body"], "settings": p["data"]["settings"], "rev": p["rev"]}}));
    }
    for (_, r) in s.live("sharing.config") {
        put("shares.config", "exposure", json!({"by": r.body["by"], "at": r.body["at"]}));
    }
    c.execute_batch("DELETE FROM docs WHERE collection LIKE 'sharing.%';
        DELETE FROM docs WHERE collection='_refs' AND json_extract(body,'$.from') LIKE 'sharing.%';
        DELETE FROM docs WHERE collection='_meta' AND id LIKE 'refs:sharing.%';
        UPDATE docs SET id=replace(id,'sharing.release:','shares.release:'), body=replace(body,'sharing.release:','shares.release:') WHERE collection='files.uses';").unwrap();
}

#[test]
fn every_link_of_0_6_0_opens_the_same_thing_for_the_same_people_and_moves_once() {
    let path = folder().join("madar.db").display().to_string();
    let (al, bo, eve) = (who("alice"), who("bob"), who("eve"));
    let w = World::plain(&path, &[]);
    let space = id(&w.ok(&al, "spaces.create", json!({"name": "Office"})));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Wiki", "space": space})));
    let pic = |n: &str| id(&w.ok(&al, "files.upload", json!({"name": n, "data": picture(n), "project": p})));
    let (one, two) = (pic("one.png"), pic("two.png"));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": doc(vec![para("a", "first"), image("i", &one)])})));
    let kid = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Kid", "parent": page, "body": doc(vec![para("a", "small")])})));
    let diary = id(&w.ok(&al, "pages.create", json!({"title": "Diary", "body": doc(vec![para("a", "mine")])})));
    let share = |i: Value| id(&w.ok(&al, "shares.create_page", i));
    let pinned = share(json!({"project": p, "page": page, "include_children": true}));
    w.ok(&al, "knowledge.update", json!({"project": p, "id": page, "body": doc(vec![para("a", "second"), image("i", &two)])}));
    w.ok(&al, "shares.publish", json!({"id": pinned}));
    w.ok(&al, "shares.publish", json!({"id": pinned, "release": 1}));
    let live = share(json!({"project": p, "page": page, "mode": "live"}));
    let secret = share(json!({"page": diary, "audience": "pin", "pin": "made-up-pin"}));
    w.ok(&al, "shares.create_space", json!({"space": space, "subdomain": "office"}));
    w.settle();

    let asks = [json!({"id": pinned}), json!({"id": pinned, "page": kid}), json!({"id": live}), json!({"id": secret}), json!({"id": secret, "pin": "wrong-pin"}), json!({"id": secret, "pin": "made-up-pin"}),
        json!({"subdomain": "office"}), json!({"subdomain": "office", "page": kid}), json!({"id": "none"})];
    let seen = |w: &World| -> Vec<Value> {
        // a pass comes from the stored hash, which the move makes anew
        let said = |r: Result<Value>| r.map(|mut v| { if let Some(s) = v["share"].as_object_mut() { s.remove("pass"); } v }).unwrap_or_else(|e| json!([format!("{:?}", e.category), e.reason, e.message]));
        let mut all: Vec<Value> = asks.iter().map(|a| said(w.public("shares.open", a.clone()))).collect();
        for f in [&one, &two] {
            all.extend([&pinned, &live].map(|s| said(w.public("shares.file", json!({"id": s, "file": f})))));
        }
        for person in [&al, &bo, &eve] {
            all.extend([json!({"page": page}), json!({"page": diary}), json!({"space": space})].map(|i| said(w.call(person, "shares.list", i))));
            all.push(said(w.call(person, "shares.releases", json!({"id": pinned}))));
            all.push(said(w.call(person, "shares.space", json!({"space": space}))));
        }
        all.push(w.ok(&al, "shares.options", json!({})));
        all
    };
    let before = seen(&w);
    assert!(before[0].to_string().contains("first") && before[2].to_string().contains("second") && before[5].to_string().contains("mine") && before[6].to_string().contains("Kid"), "{before:#?}");
    assert!(!before[3].to_string().contains("Diary") && !before[4].to_string().contains("Diary"));
    let uses = |s: &Store| s.live("files.uses").map(|(_, r)| (r.body["from_key"].as_str().unwrap().replace("shares.release:", "sharing.release:"), r.body["file"].clone())).map(|x| format!("{x:?}")).collect::<std::collections::BTreeSet<_>>();
    let held = uses(&Store::open(&path));
    drop(w);
    as_0_6_0(&path, "made-up-pin");
    let s = Store::open(&path);
    assert_eq!((s.live("shares.shares").count(), s.live("shares.releases").count(), s.live("sharing.links").count()), (4, 4, 0));
    assert!(s.live("shares.shares").any(|(_, r)| r.body["pin"] == "made-up-pin") && !held.is_empty());
    assert!(in_the_files(&path, "made-up-pin"));

    for start in ["first", "second"] {
        let w = World::plain(&path, &[]);
        let services = w.core.start_services().unwrap();
        w.settle();
        let s = Store::open(&path);
        for c in ["shares.shares", "shares.releases", "shares.snapshots", "shares.config"] {
            assert_eq!(s.live(c).count(), 0, "{start}: {c}");
        }
        assert_eq!((s.live("sharing.links").count(), s.live("sharing.releases").count()), (4, 4), "{start}");
        for (was, is) in before.iter().zip(seen(&w)) {
            assert_eq!(*was, is, "{start}");
        }
        assert_eq!(uses(&s), held, "{start}: each release holds its files, and nothing else does");
        assert!(!s.docs.values().any(|r| r.body.to_string().contains("made-up-pin")), "{start}: no PIN can be read in the file any more");
        services.stop();
        drop(w);
        assert!(!in_the_files(&path, "made-up-pin"), "{start}: the PIN is still in the database file");
    }
}

/// Also what the rows of before leave behind: freed pages and the write-ahead log.
fn in_the_files(path: &str, word: &str) -> bool {
    ["", "-wal", "-shm"].iter().any(|end| std::fs::read(format!("{path}{end}")).is_ok_and(|b| b.windows(word.len()).any(|w| w == word.as_bytes())))
}

/// The rule: a link shows nothing its maker may not read now. It comes back with the right, and the maker can always end it.
#[test]
fn a_link_does_not_outlive_the_right_of_whoever_made_it() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let (al, bo) = (who("alice"), who("bob"));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Wiki"})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "viewer"}));
    let pic = id(&w.ok(&al, "files.upload", json!({"name": "one.png", "data": picture("one.png"), "project": p})));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": doc(vec![para("a", "hello"), image("i", &pic)])})));
    let links = ["live", "pinned"].map(|m| id(&w.ok(&bo, "shares.create_page", json!({"project": p, "page": page, "mode": m}))));
    let hers = id(&w.ok(&al, "shares.create_page", json!({"project": p, "page": page})));
    let opens = |l: &str| w.public("shares.open", json!({"id": l})).is_ok();
    assert!(links.iter().all(|l| opens(l)));

    w.ok(&al, "projects.unshare", json!({"project": p, "subject": "bob"}));
    for l in &links {
        for (op, i) in [("shares.open", json!({"id": l})), ("shares.file", json!({"id": l, "file": pic})), ("sharing.open", json!({"id": l}))] {
            let e = w.public(op, i).unwrap_err();
            assert!(e.category == Category::NotFound && !e.to_string().contains("Plan"), "{op}: {e}");
        }
        assert!(w.call(&bo, "shares.publish", json!({"id": l})).is_err() && w.call(&bo, "shares.update", json!({"id": l, "mode": "live"})).is_err());
    }
    assert!(opens(&hers), "alice's own link is not touched");

    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "viewer"}));
    assert!(links.iter().all(|l| opens(l)), "nothing was thrown away");
    w.ok(&al, "projects.unshare", json!({"project": p, "subject": "bob"}));
    w.ok(&bo, "shares.revoke", json!({"id": links[1]}));
    w.settle();
    w.ok(&al, "projects.delete", json!({"project": p}));
    w.settle();
    assert!(!opens(&links[0]), "a live link has nothing left to show");
}

/// The plugin that keeps the links has Operations of its own. They open no more than Madar's do.
#[test]
fn asking_for_links_directly_opens_nothing_madar_keeps_shut() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let (al, bo, eve) = (who("alice"), who("bob"), who("eve"));
    let space = id(&w.ok(&al, "spaces.create", json!({"name": "Office"})));
    w.ok(&al, "spaces.share", json!({"space": space, "subject": "bob", "role": "member"}));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Zebra", "space": space})));
    let shut = id(&w.ok(&al, "projects.create", json!({"name": "Shut"})));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": shut, "title": "Quiet", "body": doc(vec![para("a", "x")])})));
    let diary = id(&w.ok(&al, "pages.create", json!({"title": "Diary"})));
    let pic = id(&w.ok(&al, "files.upload", json!({"name": "one.png", "data": picture("one.png"), "project": shut})));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "x"})));
    let refused = |who: &Identity, op: &str, i: Value| {
        let e = w.call(who, op, i).unwrap_err();
        assert!(!e.to_string().contains("Quiet") && !e.to_string().contains("Diary"), "{e}");
        e.category
    };
    let on = |kind: &str, id: &str| json!({"type": kind, "id": id});
    for person in [&bo, &eve] {
        for i in [json!({"on": on("pages.page", &page)}), json!({"on": on("pages.page", &page), "options": {"project": shut, "children": true}}), json!({"on": on("pages.page", &page), "options": {"project": null}}), json!({"on": on("pages.page", &diary)}), json!({"on": on("spaces.space", &space)})] {
            assert_eq!(refused(person, "sharing.create", i.clone()), Category::NotFound, "{} {i}", person.subject);
        }
    }
    // a file is shown by a page and never by itself, and nobody here shares a task
    for i in [on("files.file", &pic), on("tasks.task", &t)] {
        assert_eq!(refused(&al, "sharing.create", json!({"on": i})), Category::NotFound);
    }
    let link = id(&w.ok(&al, "sharing.create", json!({"on": on("pages.page", &page), "options": {"project": shut}})));
    let site = id(&w.ok(&al, "shares.create_space", json!({"space": space, "subdomain": "office"})));
    for l in [&link, &site] {
        for op in ["sharing.publish", "sharing.releases", "sharing.revoke", "shares.revoke"] {
            assert_eq!(refused(&eve, op, json!({"id": l})), Category::NotFound, "{op}");
        }
        assert_eq!(w.ok(&eve, "sharing.list", json!({"id": l}))["links"], json!([]));
    }
    assert_eq!(refused(&bo, "sharing.revoke", json!({"id": site})), Category::NotFound, "a member sees the site and does not manage it");
    for (op, i) in [("sharing.import", json!({"links": []})), ("shares.move", json!({}))] {
        assert_eq!(refused(&al, op, i), Category::Denied, "{op}");
    }
    let e = w.public("sharing.file", json!({"id": link, "item": on("files.file", &pic)})).unwrap_err();
    assert_eq!(e.category, Category::NotFound, "the shared page does not show it");
}

/// Who may share was decided for `@madar/shares`; the plugin that keeps the links now is not a way around it.
#[test]
fn what_an_operator_decided_about_sharing_holds_for_the_plugin_that_does_it_now() {
    let v: Value = serde_json::from_str(include_str!("fixtures/upgrade/nuah-0.6.0.json")).unwrap();
    let mut p = setup::profile_from_json(&v).unwrap();
    p.permissions.insert("shares.create".into(), vec!["admin".into()]);
    Madar.upgrade_profile(&mut p);
    assert_eq!(p.permissions.get("sharing.create"), Some(&vec!["admin".to_string()]));
    assert_eq!(p.permissions.get("sharing.import"), Some(&vec![format!("plugin:{}", grants::SHARES_MOVE)]));
    let wrong: Vec<String> = Core::check_for_setup(&Distribution { name: "madar".into(), catalog: full_catalog(), profile: p }).into_iter().map(|x| x.message).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Madar's own operations have the PIN in their answers too, and an answer is kept a day for a retry.
#[test]
fn a_pin_told_by_madar_is_in_no_retry_record_or_file() {
    let path = folder().join("madar.db").display().to_string();
    let w = World::plain(&path, &[]);
    let al = who("alice");
    let diary = id(&w.ok(&al, "pages.create", json!({"title": "Diary"})));
    let call = |op: &str, i: Value, key: &str| w.core.call_as(&al, op, i, Some(key)).unwrap();
    let make = || call("shares.create_page", json!({"page": diary, "audience": "pin", "pin": "seen-nowhere-77"}), "k1");
    let l = make().output;
    assert_eq!(l["pin"], "seen-nowhere-77");
    let again = make();
    assert!(again.replayed && again.output["pin"].is_null() && again.left_out == ["pin"], "{again:?}");
    let change = || call("shares.update", json!({"id": l["id"], "audience": "pin", "pin": "fresh-nowhere-88"}), "k2");
    assert_eq!(change().output["pin"], "fresh-nowhere-88");
    assert!(change().output["pin"].is_null());
    let seen = w.public("shares.open", json!({"id": l["id"], "pin": "fresh-nowhere-88"})).unwrap();
    assert!(!seen.to_string().contains("fresh-nowhere-88"));
    for (op, i) in [("shares.list", json!({"page": diary})), ("shares.releases", json!({"id": l["id"]}))] {
        assert!(!w.ok(&al, op, i).to_string().contains("nowhere"), "{op}");
    }
    w.settle();
    drop(w);
    for pin in ["seen-nowhere-77", "fresh-nowhere-88"] {
        assert!(!in_the_files(&path, pin), "{pin} can be read in the database file");
    }
}
