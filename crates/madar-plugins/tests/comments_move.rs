// SPDX-License-Identifier: Apache-2.0
//! Until 0.6.0 Madar kept its comments itself. The first start of a later version hands them over to `@nuah/comments`: every comment, answer,
//! writer, time and picture is there afterwards, nothing is told twice, and a second start finds nothing to do.

mod support;
use madar_plugins::*;
use nuah_kernel::*;
use nuah_shell::Product;
use serde_json::{json, Value};
use support::{inventory::Store, story::*};

/// Puts the comments of a file back to where 0.6.0 kept them, as it wrote them.
fn as_0_6_0(path: &str) {
    let c = rusqlite::Connection::open(path).unwrap();
    let sql = "
        UPDATE docs SET collection='discussion.comments', body=json_remove(json_set(body,
            '$.project', json_extract(body,'$.about.project'), '$.task', json_extract(body,'$.about.task'), '$.page', json_extract(body,'$.about.page'), '$.block', json_extract(body,'$.place')),
            '$.on', '$.about', '$.audience', '$.place') WHERE collection='comments.comments' AND deleted=0;
        DELETE FROM docs WHERE collection='comments.comments';
        DELETE FROM docs WHERE collection='_refs' AND json_extract(body,'$.from') LIKE 'comments.comments/%';
        DELETE FROM docs WHERE collection='_meta' AND id='refs:comments.comments';
        UPDATE docs SET id=replace(id,'comments.comment:','discussion.comment:'), body=replace(body,'comments.comment:','discussion.comment:') WHERE collection='files.uses';";
    c.execute_batch(sql).unwrap();
}

#[test]
fn every_comment_of_0_6_0_is_still_there_and_moves_once() {
    let path = folder().join("madar.db").display().to_string();
    let (al, bo) = (who("alice"), who("bob"));
    let w = World::plain(&path, &[]);
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Wiki"})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "Fix"})));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": doc(vec![para("a", "x")])})));
    let pic = id(&w.ok(&bo, "files.upload", json!({"name": "one.png", "data": picture("one.png"), "project": p})));
    // more than one step holds
    for n in 0..120 {
        w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": format!("c{n}")}));
    }
    let root = id(&w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": "Is it you?", "kind": "update"})));
    w.ok(&bo, "discussion.add", json!({"project": p, "task": t, "parent": root, "body": doc(vec![para("a", "Look"), image("i", &pic)])}));
    w.ok(&bo, "discussion.add", json!({"project": p, "page": page, "block": "a", "body": "Here"}));
    w.settle();
    let lists = |w: &World| -> Vec<Value> {
        let mut all = vec![];
        for mut ask in [json!({"project": p, "task": t}), json!({"project": p, "page": page}), json!({"project": p, "task": t, "parent": root})] {
            ask["limit"] = json!(500);
            // its place in the file is new, so how often it was written is not the same
            all.extend(w.ok(&al, "discussion.list", ask)["comments"].as_array().unwrap().iter().cloned().map(|mut c| { c["rev"].take(); c }));
        }
        all
    };
    let (before, history) = (lists(&w), Store::open(&path).live("history.entries").count());
    assert_eq!(before.len(), 124);
    drop(w);
    as_0_6_0(&path);
    assert_eq!((Store::open(&path).live("discussion.comments").count(), Store::open(&path).live("files.uses").count()), (123, 1));

    for start in ["first", "second"] {
        let w = World::plain(&path, &[]);
        let services = w.core.start_services().unwrap();
        w.settle();
        let s = Store::open(&path);
        assert_eq!((s.live("discussion.comments").count(), s.live("comments.comments").count()), (0, 123), "{start}");
        assert_eq!(lists(&w), before, "{start}");
        assert_eq!(s.live("history.entries").count(), history, "{start}: a comment that moves is no news");
        let uses: Vec<String> = s.live("files.uses").map(|(_, r)| format!("{} {}", r.body["from_key"], r.body["file"])).collect();
        assert!(uses.len() == 1 && uses[0].contains("comments.comment:") && !uses[0].contains("discussion") && uses[0].contains(&pic), "{start}: {uses:?}");
        services.stop();
        drop(w);
    }
}

/// An instance of 0.6.0 (`fixtures/upgrade/nuah-0.6.0.json`, as its setup wrote it) gets the plugins that keep comments and history, once.
#[test]
fn a_configuration_of_0_6_0_gets_the_plugins_that_keep_comments_and_history_and_says_so_once() {
    let v: Value = serde_json::from_str(include_str!("fixtures/upgrade/nuah-0.6.0.json")).unwrap();
    let old = setup::profile_from_json(&v).unwrap();
    let wrong = |p: &Profile| Core::check_for_setup(&Distribution { name: "madar".into(), catalog: full_catalog(), profile: p.clone() }).into_iter().map(|x| x.message).collect::<Vec<_>>();
    assert!(!wrong(&old).is_empty(), "as it is, this version refuses it");
    let mut p = old.clone();
    let notes = Madar.upgrade_profile(&mut p);
    assert_eq!(wrong(&p), Vec::<String>::new());
    assert!(["@nuah/access", "@nuah/comments", "@nuah/history", "@nuah/activity", "@nuah/sharing", "@nuah/export"].iter().all(|x| notes.iter().any(|n| n.contains(x))) && notes.len() == 8, "{notes:?}");
    for who in [grants::SEARCH, grants::FILES, grants::ENTITIES] {
        assert!(grants::grants()[who].iter().all(|g| p.grants[who].contains(g)), "{who}: {:?}", p.grants[who]);
    }
    for who in p.enabled.iter().filter(|e| grants::grants().contains_key(*e)) {
        let missing: Vec<String> = grants::grants()[who].iter().filter(|g| ["comments", "discussion", "history", "audit", "activity", "timeline", "sharing", "shares", "export"].iter().any(|x| g.contains(x)) && !p.grants[who].contains(g)).cloned().collect();
        assert!(missing.is_empty(), "{who}: {missing:?}");
    }
    for (name, was) in &old.protections {
        let now = &p.protections[name];
        assert!(now == was || now.revision > was.revision, "{name} is not what an older instance remembers, and does not say it is newer");
    }
    let once = p.clone();
    assert!(Madar.upgrade_profile(&mut p).is_empty());
    assert_eq!(serde_json::to_value(&p).unwrap(), serde_json::to_value(&once).unwrap());
    // switched off later, it stays off
    p.enabled.retain(|e| ![grants::COMMENTS, grants::COMMENTS_MOVE, "@madar/discussion", grants::HISTORY, grants::HISTORY_MOVE, "@madar/audit", grants::ACTIVITY, "@madar/timeline", grants::EXPORTS, "@madar/export"].contains(&e.as_str()));
    let off = p.enabled.clone();
    assert!(Madar.upgrade_profile(&mut p).is_empty());
    assert_eq!(p.enabled, off);
}

/// Comments and history were off in 0.6.0: they stay off, and switched on later they may do what they need.
#[test]
fn what_was_off_in_0_6_0_stays_off_and_works_when_it_is_switched_on() {
    let v: Value = serde_json::from_str(include_str!("fixtures/upgrade/nuah-0.6.0.json")).unwrap();
    let mut p = setup::profile_from_json(&v).unwrap();
    for (was, now, by) in [("@madar/export", grants::EXPORTS, None), ("@madar/timeline", grants::ACTIVITY, None), ("@madar/audit", grants::HISTORY, Some(grants::HISTORY_MOVE)), ("@madar/discussion", grants::COMMENTS, Some(grants::COMMENTS_MOVE)), ("@madar/shares", grants::SHARING, Some(grants::SHARES_MOVE))] {
        let all: Vec<&str> = [was, now].into_iter().chain(by).collect();
        p.enabled.retain(|e| e != was && e != "@madar/export"); // which needs comments
        let mut q = p.clone();
        let wrong = |q: &Profile| -> Vec<String> { Core::check_for_setup(&Distribution { name: "madar".into(), catalog: full_catalog(), profile: q.clone() }).into_iter().map(|x| x.message).collect() };
        Madar.upgrade_profile(&mut q);
        assert!(!all.iter().any(|x| q.enabled.iter().any(|e| e == x)), "{was} stays off");
        assert_eq!(wrong(&q), Vec::<String>::new(), "without {was}");
        q.enabled.extend(all.iter().map(|x| x.to_string()));
        Madar.upgrade_profile(&mut q);
        assert_eq!(wrong(&q), Vec::<String>::new(), "with {was}");
        let import = format!("{}.import", now.trim_start_matches("@nuah/"));
        assert_eq!(q.permissions.get(&import).cloned(), by.map(|by| vec![format!("plugin:{by}")]), "what was written before can be moved");
        if was == "@madar/export" {
            assert_eq!(q.permissions["exports.read"], ["admin", "member", "viewer"], "a viewer exports what they see, as before");
        }
        for who in all {
            assert!(grants::grants().get(who).into_iter().flatten().all(|g| q.grants[who].contains(g)), "{who}");
        }
    }
}
