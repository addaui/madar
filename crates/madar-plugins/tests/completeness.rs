// SPDX-License-Identifier: Apache-2.0
//! What must hold in any release: a picture lives as long as something that is kept shows it; a list, a cascade or an export is complete or
//! says it is not; a limit holds on every way in. What is left behind is read from the file itself.
//!
//! The checks marked `ignore` are the ones the baseline fails; run them with `-- --include-ignored`. The mark goes when the fix comes.

mod support;
use nuah_kernel::Identity;
use serde_json::{json, Value};
use support::{inventory::Store, story::*};

const DAY: i64 = 86_400_000;

struct Bench {
    w: World,
    path: String,
}
fn bench(settings: &[(&str, Value)]) -> Bench {
    let path = folder().join("madar.db").display().to_string();
    Bench { w: World::plain(&path, settings), path }
}
impl Bench {
    fn store(&self) -> Store {
        Store::open(&self.path)
    }
    fn upload(&self, me: &Identity, name: &str, project: Option<&str>) -> String {
        let mut i = json!({"name": name, "data": picture(name)});
        if let Some(p) = project { i["project"] = json!(p); }
        id(&self.w.ok(me, "files.upload", i))
    }
    fn project(&self, me: &Identity, name: &str, space: Option<&str>) -> String {
        let mut i = json!({"name": name});
        if let Some(s) = space { i["space"] = json!(s); }
        id(&self.w.call(me, "projects.create", i).unwrap())
    }
    /// A year goes by, and everything unused is swept away.
    fn sweep(&self, me: &Identity) {
        self.w.settle();
        self.w.clock.advance(365 * DAY);
        self.w.ok(me, "files.sweep", json!({}));
        self.w.settle();
    }
    fn shared_picture(&self, share: &str, file: &str, name: &str) -> Result<(), String> {
        let page = self.w.public("shares.open", json!({"id": share})).map_err(|e| format!("the release itself is refused: {e}"))?;
        if !page["page"]["body"].to_string().contains(file) { return Err("the release no longer shows the picture".into()); }
        let got = self.w.public("shares.file", json!({"id": share, "file": file})).map_err(|e| format!("the release still shows the picture, but its file is gone: {e}"))?;
        if got["data"] == picture(name) { Ok(()) } else { Err("other bytes".into()) }
    }
}
fn with_picture(text: &str, file: &str) -> Value {
    doc(vec![para("a", text), image("i", file)])
}
fn without(text: &str) -> Value {
    doc(vec![para("a", text)])
}

#[test]
#[ignore = "Madar 0.3.0 fails this: the sweep deletes a picture that a release still shows"]
fn a_pinned_page_keeps_its_picture_after_a_live_edit_and_a_sweep() {
    let mut wrong = vec![];
    for in_project in [false, true] {
        let b = bench(&[]);
        let al = who("alice");
        let p = b.project(&al, "Site", None);
        let project = in_project.then_some(p.as_str());
        let f = b.upload(&al, "old.png", project);
        let (prefix, mut at) = if in_project { ("knowledge", json!({"project": p})) } else { ("pages", json!({})) };
        let mut new = at.clone();
        new["title"] = json!("News");
        new["body"] = with_picture("before", &f);
        let page = id(&b.w.ok(&al, &format!("{prefix}.create"), new));
        let mut s = at.clone();
        s["page"] = json!(page);
        let share = id(&b.w.ok(&al, "shares.create_page", s));
        b.shared_picture(&share, &f, "old.png").unwrap();
        at["id"] = json!(page);
        at["body"] = without("after");
        b.w.ok(&al, &format!("{prefix}.update"), at);
        b.sweep(&al);
        if let Err(e) = b.shared_picture(&share, &f, "old.png") { wrong.push(format!("in a project: {in_project}: {e}")); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
#[ignore = "Madar 0.3.0 fails this: the sweep deletes a picture that a version still shows"]
fn an_older_version_keeps_its_picture_and_can_be_restored_after_a_sweep() {
    let mut wrong = vec![];
    for named in [false, true] {
        let b = bench(&[]);
        let al = who("alice");
        let f = b.upload(&al, "old.png", None);
        let page = id(&b.w.ok(&al, "pages.create", json!({"title": "News", "body": with_picture("before", &f)})));
        b.w.clock.advance(DAY);
        b.w.ok(&al, "pages.update", json!({"id": page, "body": without("after")}));
        let v = b.w.ok(&al, "pages.versions", json!({"id": page}))["versions"][0]["id"].clone();
        if named { b.w.ok(&al, "pages.version_name", json!({"id": page, "version": v, "name": "Keep"})); }
        b.sweep(&al);
        let old = b.w.ok(&al, "pages.version", json!({"id": page, "version": v}));
        assert!(old["body"].to_string().contains(&f), "the version still shows the picture");
        let got = b.w.call(&al, "files.download", json!({"id": f})).map(|x| x["data"].clone());
        if !got.as_ref().is_ok_and(|d| *d == picture("old.png")) { wrong.push(format!("a version (named: {named}) shows a picture whose file is gone")); }
        assert!(b.w.ok(&al, "pages.restore", json!({"id": page, "version": v}))["body"].to_string().contains(&f));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
#[ignore = "Madar 0.3.0 fails this: deleting the page deletes the picture its release still shows"]
fn a_release_outlives_its_page_whole_or_not_at_all() {
    let b = bench(&[]);
    let al = who("alice");
    let f = b.upload(&al, "old.png", None);
    let page = id(&b.w.ok(&al, "pages.create", json!({"title": "News", "body": with_picture("before", &f)})));
    let share = id(&b.w.ok(&al, "shares.create_page", json!({"page": page})));
    b.w.settle();
    b.w.ok(&al, "pages.delete", json!({"id": page}));
    b.w.settle();
    if b.w.public("shares.open", json!({"id": share})).is_ok() {
        b.shared_picture(&share, &f, "old.png").unwrap();
    }
}

/// 1,001 projects in one Space: deleting it takes all of them, or refuses and takes none.
fn delete_space_with_projects(n: usize) {
    let b = bench(&[]);
    let al = who("alice");
    let space = id(&b.w.ok(&al, "spaces.create", json!({"name": "Big"})));
    for k in 0..n { b.project(&al, &format!("P{k}"), Some(&space)); }
    b.w.settle();
    let left = |s: &Store| s.live("projects.projects").filter(|(_, r)| r.body["space"] == space).count();
    assert_eq!(left(&b.store()), n);
    let done = b.w.call(&al, "spaces.delete", json!({"space": space, "cascade": true}));
    b.w.settle();
    let s = b.store();
    match done {
        Ok(_) => assert_eq!((left(&s), s.get("spaces.spaces", &space).is_some(), s.live("projects.members").count()), (0, false, 0), "projects left in a Space that is gone, the Space, members left"),
        Err(e) => assert_eq!((left(&s), s.get("spaces.spaces", &space).is_some()), (n, true), "refused ({e}), so nothing may be missing"),
    }
}
#[test]
#[ignore = "Madar 0.3.0 fails this: the 1,001st project is left in no Space"]
fn deleting_a_space_with_1001_projects_is_complete_or_refused() {
    delete_space_with_projects(1001);
}
#[test]
fn delete_space_with_projects_at_the_size_that_fits() {
    delete_space_with_projects(1000);
}

fn count_and_list_projects(n: usize) {
    let b = bench(&[]);
    let al = who("alice");
    let space = id(&b.w.ok(&al, "spaces.create", json!({"name": "Big"})));
    for k in 0..n { b.project(&al, &format!("P{k}"), Some(&space)); }
    let e = b.w.call(&al, "spaces.delete", json!({"space": space})).unwrap_err();
    assert!(e.message.contains(&n.to_string()) || e.message.contains("more than"), "{e}");
    let got = b.w.ok(&al, "projects.list", json!({}));
    assert!(got["projects"].as_array().unwrap().len() == n || says_more(&got), "{} of {n} projects listed, and nothing says so", got["projects"].as_array().unwrap().len());
}
#[test]
#[ignore = "Madar 0.3.0 fails this: counts and lists only 1,000 projects"]
fn a_space_that_is_not_empty_says_how_many_projects_it_holds() {
    count_and_list_projects(1001);
}
#[test]
fn count_and_list_projects_at_the_size_that_fits() {
    count_and_list_projects(1000);
}

/// Does an answer say it is not everything?
fn says_more(v: &Value) -> bool {
    ["next", "more", "truncated"].iter().any(|k| !v[*k].is_null() && v[*k] != false)
}

fn list_and_delete_members(n: usize) {
    let b = bench(&[]);
    let al = who("alice");
    let space = id(&b.w.ok(&al, "spaces.create", json!({"name": "Crowd"})));
    let p = b.project(&al, "Shared", Some(&space));
    for k in 1..n { b.w.call(&al, "spaces.share", json!({"space": space, "subject": format!("person{k:03}"), "role": "member"})).unwrap(); }
    b.w.settle();
    let members = |s: &Store| s.live("spaces.members").filter(|(_, r)| r.body["space"] == space).count();
    assert_eq!(members(&b.store()), n);
    let mut wrong = vec![];
    for (op, i) in [("spaces.members", json!({"space": space})), ("projects.members", json!({"project": p}))] {
        let got = b.w.ok(&al, op, i);
        let g = got["members"].as_array().unwrap().len();
        if g != n && !says_more(&got) { wrong.push(format!("{op} gives {g} of {n} and does not say so")); }
    }
    let done = b.w.call(&al, "spaces.delete", json!({"space": space, "cascade": true}));
    b.w.settle();
    let s = b.store();
    let told = s.changes.values().flat_map(|c| c["events"].as_array().cloned().unwrap_or_default()).filter(|e| e["type"] == "spaces.deleted" || e["kind"] == "spaces.deleted").count();
    match done {
        Ok(_) if members(&s) > 0 || told != n => wrong.push(format!("the Space is gone, {} memberships of it are left, {told} of {n} people were told", members(&s))),
        Err(e) if members(&s) != n => wrong.push(format!("refused ({e}), but memberships are missing")),
        _ => {}
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
#[test]
#[ignore = "Madar 0.3.0 fails this: the 501st member is not listed, not told and not removed"]
fn a_space_with_501_members_is_listed_and_deleted_whole() {
    list_and_delete_members(501);
}
#[test]
fn list_and_delete_members_at_the_size_that_fits() {
    list_and_delete_members(500);
}

fn list_own_projects(n: usize) {
    let b = bench(&[]);
    let al = who("alice");
    for k in 0..n { b.project(&al, &format!("P{k}"), None); }
    let got = b.w.ok(&al, "projects.list", json!({}));
    assert!(got["projects"].as_array().unwrap().len() == n || says_more(&got), "{} of {n} listed, and nothing says so", got["projects"].as_array().unwrap().len());
}
#[test]
#[ignore = "Madar 0.3.0 fails this: lists only 500"]
fn a_person_with_501_own_projects_sees_them_all() {
    list_own_projects(501);
}
#[test]
fn list_own_projects_at_the_size_that_fits() {
    list_own_projects(500);
}

fn publish_space(n: usize) {
    let b = bench(&[]);
    let al = who("alice");
    let space = id(&b.w.ok(&al, "spaces.create", json!({"name": "Big"})));
    for k in 0..n {
        let p = b.project(&al, &format!("P{k}"), Some(&space));
        b.w.call(&al, "knowledge.create", json!({"project": p, "title": format!("Page {k}")})).unwrap();
    }
    if let Ok(s) = b.w.call(&al, "shares.create_space", json!({"space": space, "subdomain": "big-site"})) {
        let open = b.w.public("shares.open", json!({"id": s["id"]})).unwrap();
        let g = open["tree"].as_array().unwrap().len();
        assert!(g == n || says_more(&open) || says_more(&s), "{g} of {n} pages published, and nothing says so");
    }
}
#[test]
#[ignore = "Madar 0.3.0 fails this: publishes only 200 projects"]
fn a_space_site_with_201_projects_shows_a_page_of_each() {
    publish_space(201);
}
#[test]
fn publish_space_at_the_size_that_fits() {
    publish_space(200);
}

fn export_comments(n: usize) {
    let b = bench(&[]);
    let al = who("alice");
    let p = b.project(&al, "Talk", None);
    let t = id(&b.w.ok(&al, "tasks.create", json!({"project": p, "title": "Long talk"})));
    for k in 0..n { b.w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": format!("c{k}")})); }
    let got = b.w.ok(&al, "export.project", json!({"project": p}));
    let g = got["comments"].as_array().unwrap().len();
    assert!(g == n || says_more(&got), "{g} of {n} comments exported, and nothing says so");
}
#[test]
#[ignore = "Madar 0.3.0 fails this: exports only 200 comments of a task"]
fn an_export_holds_all_201_comments_of_a_task() {
    export_comments(201);
}
#[test]
fn export_comments_at_the_size_that_fits() {
    export_comments(200);
}

/// Seven comments of one millisecond, read three at a time, the way a client pages: ask again with the cursor the answer gave.
#[test]
#[ignore = "Madar 0.3.0 fails this: the next page skips comments of the same millisecond"]
fn comments_of_the_same_moment_are_all_reached_page_by_page() {
    page_through(0);
}
#[test]
fn comments_a_second_apart_are_all_reached_page_by_page() {
    page_through(1000);
}
fn page_through(apart: i64) {
    let b = bench(&[]);
    let al = who("alice");
    let p = b.project(&al, "Talk", None);
    let t = id(&b.w.ok(&al, "tasks.create", json!({"project": p, "title": "Busy"})));
    for n in 0..7 { b.w.call(&al, "discussion.add", json!({"project": p, "task": t, "body": format!("c{n}")})).unwrap(); b.w.clock.advance(apart); }
    b.w.settle();
    let mut seen = std::collections::BTreeSet::new();
    let mut before = Value::Null;
    for _ in 0..20 {
        let mut i = json!({"project": p, "target": {"type": "tasks.task", "id": t}, "limit": 3});
        if !before.is_null() { i["before"] = before.clone(); }
        let got = b.w.ok(&al, "timeline.feed", i);
        seen.extend(got["items"].as_array().unwrap().iter().filter(|x| x["source"] != "audit").map(|x| x["id"].as_str().unwrap().to_string()));
        before = got["next"].clone();
        if before.is_null() { break; }
    }
    assert_eq!(seen.len(), 7, "comments reached by following the timeline to its end");
}

fn active(s: &Store, p: &str) -> usize {
    s.live("tasks.tasks").filter(|(_, r)| r.body["project"] == p && r.body["archived"] == false).count()
}

#[test]
#[ignore = "Madar 0.3.0 fails this: restoring, and finishing a repeating task, pass the limit"]
fn a_full_project_takes_no_task_by_any_way() {
    let b = bench(&[("@madar/quota", json!({"max_tasks": 2}))]);
    let al = who("alice");
    let p = b.project(&al, "Small", None);
    let old = id(&b.w.ok(&al, "tasks.create", json!({"project": p, "title": "Put away"})));
    b.w.ok(&al, "tasks.update", json!({"project": p, "id": old, "archived": true}));
    let again = id(&b.w.ok(&al, "tasks.create", json!({"project": p, "title": "Every week", "repeat": {"every": 1, "unit": "week"}})));
    b.w.ok(&al, "tasks.create", json!({"project": p, "title": "Second"}));
    assert_eq!(b.w.call(&al, "tasks.create", json!({"project": p, "title": "Third"})).unwrap_err().reason.as_deref(), Some("quota.exceeded"));
    let mut wrong = vec![];
    let _ = b.w.call(&al, "tasks.update", json!({"project": p, "id": old, "archived": false}));
    if active(&b.store(), &p) > 2 {
        wrong.push(format!("restoring an archived task makes {} of 2", active(&b.store(), &p)));
        b.w.ok(&al, "tasks.update", json!({"project": p, "id": old, "archived": true}));
    }
    for (op, i) in [("tasks.update", json!({"project": p, "id": again, "status": "done"}))] {
        let _ = b.w.call(&al, op, i);
        if active(&b.store(), &p) > 2 { wrong.push(format!("finishing a repeating task makes {} of 2", active(&b.store(), &p))); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// One place is left; one person creates while another restores. Twenty rounds, both starting at the same moment.
#[test]
#[ignore = "Madar 0.3.0 fails this: restoring passes the limit"]
fn creating_and_restoring_at_once_never_take_the_same_last_place() {
    let b = bench(&[("@madar/quota", json!({"max_tasks": 2}))]);
    let al = who("alice");
    let mut over = 0;
    for round in 0..20 {
        let p = b.project(&al, &format!("R{round}"), None);
        let old = id(&b.w.ok(&al, "tasks.create", json!({"project": p, "title": "Put away"})));
        b.w.ok(&al, "tasks.update", json!({"project": p, "id": old, "archived": true}));
        b.w.ok(&al, "tasks.create", json!({"project": p, "title": "First"}));
        let gate = std::sync::Barrier::new(2);
        let won = std::thread::scope(|s| {
            let a = s.spawn(|| { gate.wait(); b.w.call(&al, "tasks.create", json!({"project": p, "title": "New"})).is_ok() });
            let r = s.spawn(|| { gate.wait(); b.w.call(&al, "tasks.update", json!({"project": p, "id": old, "archived": false})).is_ok() });
            a.join().unwrap() as u8 + r.join().unwrap() as u8
        });
        let n = active(&b.store(), &p);
        assert!(won >= 1 && n >= 2, "one of them gets the place");
        if n > 2 { over += 1; }
    }
    assert_eq!(over, 0, "rounds of 20 that ended with more tasks than allowed");
}

/// Two creates for the last place: the limit as it is meant to work, so the check above fails for the right reason.
#[test]
fn two_creates_at_once_never_take_the_same_last_place() {
    let b = bench(&[("@madar/quota", json!({"max_tasks": 2}))]);
    let al = who("alice");
    for round in 0..20 {
        let p = b.project(&al, &format!("R{round}"), None);
        b.w.ok(&al, "tasks.create", json!({"project": p, "title": "First"}));
        let gate = std::sync::Barrier::new(2);
        std::thread::scope(|s| for _ in 0..2 { s.spawn(|| { gate.wait(); let _ = b.w.call(&al, "tasks.create", json!({"project": p, "title": "New"})); }); });
        assert_eq!(active(&b.store(), &p), 2);
    }
}
