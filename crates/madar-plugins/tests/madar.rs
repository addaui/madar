// SPDX-License-Identifier: Apache-2.0
use nuah_adapters::*;
use nuah_kernel::*;
use madar_plugins::*;
use serde_json::{json, Value};
use std::sync::Arc;

struct App {
    core: Core,
    clock: Arc<FixedClock>,
}

fn app_on(db: &str) -> App {
    let clock = FixedClock::at(1_700_000_000_000); // 2023-11-14
    let mut p = profile_test(&[("@madar/quota", json!({"max_tasks": 50}))]);
    if db == "sqlite" {
        p.enabled.retain(|e| e != "@nuah/db-memory");
        p.enabled.push("@nuah/db-sqlite".into());
        p.settings.insert("@nuah/db-sqlite".into(), json!({"path": ":memory:"}));
    }
    let dist = distribution_with(p, vec![Arc::new(TestClock(clock.clone())), Arc::new(TestIds)]);
    let core = Core::start(&dist).unwrap_or_else(|p| panic!("{p:#?}"));
    App { core, clock }
}
fn app() -> App {
    app_on("memory")
}

fn who(name: &str) -> Identity {
    Identity::new(name, name, &["member"])
}
fn viewer(name: &str) -> Identity {
    Identity::new(name, name, &["viewer"])
}

impl App {
    fn call(&self, who: &Identity, op: &str, input: Value) -> Result<Value> {
        self.core.call_as(who, op, input, None).map(|r| r.output)
    }
    fn ok(&self, who: &Identity, op: &str, input: Value) -> Value {
        self.call(who, op, input.clone()).unwrap_or_else(|e| panic!("{op} {input} failed: {e}"))
    }
    fn err(&self, who: &Identity, op: &str, input: Value) -> Error {
        self.call(who, op, input).expect_err("expected a failure")
    }
    fn project(&self, who: &Identity, name: &str) -> String {
        self.ok(who, "projects.create", json!({"name": name}))["id"].as_str().unwrap().to_string()
    }
    fn task(&self, who: &Identity, p: &str, title: &str) -> Value {
        self.ok(who, "tasks.create", json!({"project": p, "title": title}))
    }
    fn titles(&self, who: &Identity, p: &str, status: &str) -> Vec<String> {
        self.ok(who, "tasks.list", json!({"project": p, "status": status}))["tasks"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_string()).collect()
    }
    fn settle(&self) {
        // listeners run after commit; drain until quiet (they may cause more events)
        for _ in 0..5 {
            if self.core.drain_listeners().unwrap() == 0 {
                break;
            }
        }
    }
}

#[test]
fn a_new_project_has_columns_and_you_own_it() {
    let a = app();
    let al = who("alice");
    let p = a.ok(&al, "projects.create", json!({"name": "Home"}));
    assert_eq!(p["level"], "owner");
    assert_eq!(p["statuses"].as_array().unwrap().len(), 3);
    assert_eq!(p["can"], json!(["projects.read", "projects.write", "projects.manage"]));
    assert_eq!(a.ok(&al, "projects.list", json!({}))["projects"].as_array().unwrap().len(), 1);
    assert_eq!(a.err(&al, "projects.create", json!({"name": "x", "statuses": [{"id": "a", "name": "A"}]})).category, Category::Invalid, "at least two columns");
    assert_eq!(a.err(&al, "projects.create", json!({"name": "x", "statuses": [{"id": "a", "name": "A"}, {"id": "a", "name": "B"}]})).category, Category::Invalid, "ids are unique");
}

#[test]
fn access_is_answered_by_the_core_not_the_face() {
    let a = app();
    let (al, bo, ca, vi) = (who("alice"), who("bob"), who("carol"), viewer("vic"));
    let p = a.project(&al, "Home");
    let t = a.task(&al, &p, "Fix tap");
    // a stranger cannot tell the project exists
    assert_eq!(a.err(&bo, "tasks.list", json!({"project": p})).category, Category::NotFound);
    assert_eq!(a.err(&bo, "projects.get", json!({"project": p})).category, Category::NotFound);
    assert!(a.ok(&bo, "projects.list", json!({}))["projects"].as_array().unwrap().is_empty());
    // viewer level: reads, cannot write; the result says so
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "viewer"}));
    let got = a.ok(&bo, "tasks.get", json!({"project": p, "id": t["id"]}));
    assert_eq!(got["can"], json!(["projects.read"]));
    assert_eq!(a.err(&bo, "tasks.update", json!({"project": p, "id": t["id"], "title": "x"})).category, Category::Denied);
    // editor level: writes, cannot manage
    a.ok(&al, "projects.share", json!({"project": p, "subject": "carol", "level": "editor"}));
    a.ok(&ca, "tasks.update", json!({"project": p, "id": t["id"], "title": "Fix the tap"}));
    assert_eq!(a.err(&ca, "projects.update", json!({"project": p, "name": "Mine"})).category, Category::Denied);
    assert_eq!(a.err(&ca, "projects.share", json!({"project": p, "subject": "dave", "level": "viewer"})).category, Category::Denied);
    // an instance-wide viewer Role cannot write even as an editor of the project
    a.ok(&al, "projects.share", json!({"project": p, "subject": "vic", "level": "editor"}));
    assert_eq!(a.err(&vi, "tasks.update", json!({"project": p, "id": t["id"], "title": "y"})).category, Category::Denied);
    assert!(a.call(&vi, "tasks.get", json!({"project": p, "id": t["id"]})).is_ok());
    // a task id from another project is not found
    let q = a.project(&al, "Work");
    assert_eq!(a.err(&al, "tasks.get", json!({"project": q, "id": t["id"]})).category, Category::NotFound);
}

#[test]
fn the_owner_cannot_be_removed_and_anyone_can_leave() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Home");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    assert_eq!(a.err(&al, "projects.unshare", json!({"project": p, "subject": "alice"})).reason.as_deref(), Some("projects.owner_fixed"));
    assert_eq!(a.err(&al, "projects.share", json!({"project": p, "subject": "alice", "level": "viewer"})).reason.as_deref(), Some("projects.owner_fixed"));
    assert_eq!(a.err(&al, "projects.leave", json!({"project": p})).reason.as_deref(), Some("projects.owner_fixed"));
    a.ok(&bo, "projects.leave", json!({"project": p}));
    assert_eq!(a.err(&bo, "tasks.list", json!({"project": p})).category, Category::NotFound);
}

#[test]
fn tasks_have_a_board_order_and_moves_keep_it() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let t: Vec<Value> = ["a", "b", "c"].iter().map(|n| a.task(&al, &p, n)).collect();
    assert_eq!(a.titles(&al, &p, "todo"), ["a", "b", "c"]);
    // c to the top, then a after b in another column
    a.ok(&al, "tasks.move", json!({"project": p, "id": t[2]["id"]}));
    assert_eq!(a.titles(&al, &p, "todo"), ["c", "a", "b"]);
    a.ok(&al, "tasks.move", json!({"project": p, "id": t[0]["id"], "status": "doing"}));
    assert_eq!(a.titles(&al, &p, "doing"), ["a"]);
    a.ok(&al, "tasks.move", json!({"project": p, "id": t[1]["id"], "status": "doing", "after": t[0]["id"]}));
    assert_eq!(a.titles(&al, &p, "doing"), ["a", "b"]);
    // many moves to the same spot squeeze the gap; the column is renumbered and order survives
    for _ in 0..60 {
        a.ok(&al, "tasks.move", json!({"project": p, "id": t[1]["id"], "status": "doing", "after": t[0]["id"]}));
        a.ok(&al, "tasks.move", json!({"project": p, "id": t[2]["id"], "status": "doing", "after": t[0]["id"]}));
    }
    assert_eq!(a.titles(&al, &p, "doing"), ["a", "c", "b"]);
    assert_eq!(a.err(&al, "tasks.move", json!({"project": p, "id": t[0]["id"], "status": "nope"})).reason.as_deref(), Some("tasks.bad_status"));
    assert_eq!(a.err(&al, "tasks.move", json!({"project": p, "id": t[0]["id"], "after": "ghost"})).category, Category::NotFound);
}

#[test]
fn finishing_sets_the_completion_time_and_reopening_clears_it() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let t = a.task(&al, &p, "x");
    assert!(t["completed_at"].is_null());
    let done = a.ok(&al, "tasks.update", json!({"project": p, "id": t["id"], "status": "done"}));
    assert_eq!(done["completed_at"], 1_700_000_000_000i64);
    let back = a.ok(&al, "tasks.move", json!({"project": p, "id": t["id"], "status": "todo"}));
    assert!(back["completed_at"].is_null());
    let again = a.ok(&al, "tasks.move", json!({"project": p, "id": t["id"], "status": "done"}));
    assert!(!again["completed_at"].is_null());
}

#[test]
fn editing_a_stale_copy_is_a_conflict_with_the_tasks_own_reason() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let t = a.task(&al, &p, "x");
    let first = a.ok(&al, "tasks.update", json!({"project": p, "id": t["id"], "title": "y", "expected_rev": t["rev"]}));
    assert!(first["rev"].as_u64() > t["rev"].as_u64());
    let e = a.err(&al, "tasks.update", json!({"project": p, "id": t["id"], "title": "z", "expected_rev": t["rev"]}));
    assert_eq!((e.category, e.reason.as_deref()), (Category::Conflict, Some("tasks.stale_revision")));
}

#[test]
fn subtasks_are_one_level_and_go_with_their_parent() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let parent = a.task(&al, &p, "parent");
    let sub = a.ok(&al, "tasks.create", json!({"project": p, "title": "sub", "parent": parent["id"]}));
    assert_eq!(a.err(&al, "tasks.create", json!({"project": p, "title": "deep", "parent": sub["id"]})).reason.as_deref(), Some("tasks.bad_parent"));
    assert_eq!(a.err(&al, "tasks.create", json!({"project": p, "title": "ghost", "parent": "nope"})).reason.as_deref(), Some("tasks.bad_parent"));
    assert_eq!(a.titles(&al, &p, "todo"), ["parent", "sub"].iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter().filter(|_| true).collect::<Vec<_>>());
    a.ok(&al, "discussion.add", json!({"project": p, "task": sub["id"], "body": "note on sub"}));
    a.ok(&al, "tasks.remove", json!({"project": p, "id": parent["id"]}));
    assert!(a.ok(&al, "tasks.list", json!({"project": p}))["tasks"].as_array().unwrap().is_empty());
    a.settle();
    // the comment on the removed subtask is cleaned up after the commit
    let rec = a.ok(&al, "export.project", json!({"project": p}));
    assert!(rec["comments"].as_array().unwrap().is_empty());
}

#[test]
fn assignees_must_be_members_and_leaving_clears_the_assignment() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Home");
    let e = a.err(&al, "tasks.create", json!({"project": p, "title": "x", "assignee": "bob"}));
    assert_eq!(e.reason.as_deref(), Some("tasks.assignee_not_member"));
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = a.ok(&al, "tasks.create", json!({"project": p, "title": "x", "assignee": "bob"}));
    assert_eq!(t["assignee"], "bob");
    a.ok(&bo, "projects.leave", json!({"project": p}));
    a.settle();
    assert!(a.ok(&al, "tasks.get", json!({"project": p, "id": t["id"]}))["assignee"].is_null());
}

#[test]
fn today_gathers_what_is_assigned_to_you_across_projects() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let (p, q) = (a.project(&al, "Home"), a.project(&bo, "Work"));
    a.ok(&bo, "projects.share", json!({"project": q, "subject": "alice", "level": "editor"}));
    a.ok(&al, "tasks.create", json!({"project": p, "title": "late", "assignee": "alice", "due": "2023-11-10"}));
    a.ok(&al, "tasks.create", json!({"project": p, "title": "now", "assignee": "alice", "due": "2023-11-14", "priority": 9}));
    a.ok(&bo, "tasks.create", json!({"project": q, "title": "soon", "assignee": "alice", "due": "2023-12-01"}));
    a.ok(&bo, "tasks.create", json!({"project": q, "title": "someday", "assignee": "alice"}));
    a.ok(&bo, "tasks.create", json!({"project": q, "title": "not mine", "assignee": "bob"}));
    let done = a.ok(&al, "tasks.create", json!({"project": p, "title": "finished", "assignee": "alice", "status": "done"}));
    let my = a.ok(&al, "tasks.my", json!({}));
    assert_eq!(my["today"], "2023-11-14");
    let rows: Vec<(String, String)> = my["tasks"].as_array().unwrap().iter().map(|t| (t["title"].as_str().unwrap().into(), t["bucket"].as_str().unwrap().into())).collect();
    assert_eq!(rows, [("late", "overdue"), ("now", "today"), ("soon", "upcoming"), ("someday", "undated")].map(|(a, b)| (a.to_string(), b.to_string())));
    assert!(my["tasks"].as_array().unwrap().iter().all(|t| t["id"] != done["id"]), "finished tasks are not on Today");
    assert_eq!(my["tasks"][2]["project_name"], "Work");
    assert!(my["tasks"][0]["can"].as_array().unwrap().contains(&json!("projects.write")));
}

#[test]
fn labels_filter_and_removing_one_strips_it_from_tasks() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let l = a.ok(&al, "tasks.labels.create", json!({"project": p, "name": "urgent", "color": "red"}));
    assert_eq!(a.err(&al, "tasks.labels.create", json!({"project": p, "name": "urgent"})).reason.as_deref(), Some("tasks.label_exists"));
    let t = a.ok(&al, "tasks.create", json!({"project": p, "title": "tagged", "labels": [l["id"]]}));
    a.task(&al, &p, "plain");
    let q = a.project(&al, "Other");
    assert_eq!(a.err(&al, "tasks.create", json!({"project": q, "title": "x", "labels": [l["id"]]})).reason.as_deref(), Some("tasks.unknown_label"));
    let by = a.ok(&al, "tasks.list", json!({"project": p, "label": l["id"]}));
    assert_eq!(by["tasks"].as_array().unwrap().len(), 1);
    a.ok(&al, "tasks.labels.remove", json!({"project": p, "id": l["id"]}));
    assert_eq!(a.ok(&al, "tasks.get", json!({"project": p, "id": t["id"]}))["labels"], json!([]));
    assert!(a.ok(&al, "tasks.labels.list", json!({"project": p}))["labels"].as_array().unwrap().is_empty());
}

#[test]
fn a_column_that_holds_tasks_cannot_be_removed() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    a.task(&al, &p, "x");
    let cols = json!([{"id": "todo", "name": "Todo"}, {"id": "done", "name": "Done"}]);
    // "doing" is empty, so it can go; "todo" is in use
    a.ok(&al, "projects.update", json!({"project": p, "statuses": cols}));
    let e = a.err(&al, "projects.update", json!({"project": p, "statuses": [{"id": "a", "name": "A"}, {"id": "done", "name": "Done"}]}));
    assert_eq!(e.reason.as_deref(), Some("tasks.status_in_use"));
    assert_eq!(e.params["status"], "todo");
}

#[test]
fn the_quota_is_a_number_another_plugin_sets_and_the_task_plugin_keeps() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    for n in 0..50 {
        a.task(&al, &p, &format!("t{n}"));
    }
    let e = a.err(&al, "tasks.create", json!({"project": p, "title": "one too many"}));
    assert_eq!(e.reason.as_deref(), Some("quota.exceeded"));
    assert_eq!(e.params["max"], 50);
    let q = a.project(&al, "Other");
    a.task(&al, &q, "fine");
}

#[test]
fn a_comment_can_belong_to_one_block_of_a_page() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let pg = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Guide"}))["id"].as_str().unwrap().to_string();
    let t = a.task(&al, &p, "x");
    let c = a.ok(&al, "discussion.add", json!({"project": p, "page": pg, "block": "b1", "body": "why?"}));
    a.ok(&al, "discussion.add", json!({"project": p, "page": pg, "block": "b1", "body": "because", "parent": c["id"]}));
    a.ok(&al, "discussion.add", json!({"project": p, "page": pg, "block": "b2", "body": "and here"}));
    a.ok(&al, "discussion.add", json!({"project": p, "page": pg, "body": "whole page"}));
    let counts = a.ok(&al, "discussion.block_counts", json!({"project": p, "page": pg}));
    assert_eq!(counts["counts"], json!({"b1": 1, "b2": 1}), "replies and page-level comments do not count");
    let one = a.ok(&al, "discussion.list", json!({"project": p, "page": pg, "block": "b1", "roots": true}));
    assert_eq!(one["comments"].as_array().unwrap().len(), 1);
    assert_eq!(a.err(&al, "discussion.add", json!({"project": p, "task": t["id"], "block": "b1", "body": "no"})).category, Category::Invalid, "a task has no blocks");
    assert_eq!(a.err(&al, "discussion.add", json!({"project": p, "page": pg, "block": "b9", "body": "x", "parent": c["id"]})).reason.as_deref(), Some("discussion.bad_parent"), "a reply stays in its block");
}

#[test]
fn comments_replies_and_who_may_remove_them() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Home");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = a.task(&al, &p, "x");
    let c = a.ok(&bo, "discussion.add", json!({"project": p, "task": t["id"], "body": "hello"}));
    a.clock.advance(1000); // two comments of one moment have no order of their own
    let r = a.ok(&al, "discussion.add", json!({"project": p, "task": t["id"], "body": "hi", "parent": c["id"]}));
    assert_eq!(a.err(&al, "discussion.add", json!({"project": p, "task": t["id"], "body": "deep", "parent": r["id"]})).reason.as_deref(), Some("discussion.bad_parent"));
    let list = a.ok(&bo, "discussion.list", json!({"project": p, "task": t["id"]}));
    assert_eq!(list["comments"].as_array().unwrap().len(), 2);
    assert_eq!(list["comments"][0]["can_remove"], true, "bob wrote it");
    assert_eq!(list["comments"][1]["can_remove"], false, "bob did not write the reply, and is not the owner");
    assert_eq!(a.err(&bo, "discussion.remove", json!({"project": p, "id": r["id"]})).reason.as_deref(), Some("discussion.not_yours"));
    a.ok(&al, "discussion.remove", json!({"project": p, "id": c["id"]})); // the owner may; the reply goes too
    assert!(a.ok(&al, "discussion.list", json!({"project": p, "task": t["id"]}))["comments"].as_array().unwrap().is_empty());
}

#[test]
fn only_owners_read_the_audit_and_it_records_what_happened() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Home");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = a.task(&bo, &p, "x");
    a.ok(&bo, "tasks.update", json!({"project": p, "id": t["id"], "priority": 8}));
    a.settle();
    assert_eq!(a.err(&bo, "audit.list", json!({"project": p})).category, Category::Denied);
    let entries = a.ok(&al, "audit.list", json!({"project": p}));
    let kinds: Vec<&str> = entries["entries"].as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
    for k in ["projects.created", "projects.shared", "tasks.created", "tasks.updated"] {
        assert!(kinds.contains(&k), "{k} missing from {kinds:?}");
    }
    let upd = entries["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "tasks.updated").unwrap();
    assert_eq!(upd["actor"], "bob");
    assert_eq!(upd["data"]["changes"]["priority"], json!([0, 8]));
    // delivering twice records once
    let n = kinds.len();
    a.settle();
    assert_eq!(a.ok(&al, "audit.list", json!({"project": p}))["entries"].as_array().unwrap().len(), n);
}

#[test]
fn people_hear_about_assignments_and_finished_work() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Home");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = a.ok(&al, "tasks.create", json!({"project": p, "title": "Fix the tap", "assignee": "bob"}));
    a.settle();
    let inbox = a.ok(&bo, "inbox.list", json!({}));
    assert_eq!(inbox["unread"], 1);
    assert!(inbox["messages"][0]["text"].as_str().unwrap().contains("alice assigned you: Fix the tap"));
    assert_eq!(inbox["messages"][0]["link"]["project"], p.as_str());
    // assigning to yourself says nothing; finishing tells the creator
    a.ok(&bo, "tasks.update", json!({"project": p, "id": t["id"], "status": "done"}));
    a.settle();
    assert_eq!(a.ok(&al, "inbox.list", json!({}))["messages"][0]["text"], "bob finished: Fix the tap");
    assert!(a.ok(&bo, "inbox.list", json!({"unread": true}))["messages"].as_array().unwrap().len() == 1);
    a.ok(&bo, "inbox.read", json!({}));
    assert_eq!(a.ok(&bo, "inbox.list", json!({}))["unread"], 0);
    assert_eq!(a.ok(&al, "inbox.list", json!({}))["messages"].as_array().unwrap().len(), 1, "inboxes are private");
}

#[test]
fn live_changes_reach_members_and_stop_reaching_someone_who_left() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Home");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let (ca, cb) = (a.core.pulse_now().unwrap(), a.core.pulse_now().unwrap());
    a.task(&al, &p, "one");
    let kinds = |who: &Identity, c: &str| a.core.pulse(who, Some(c), 100).unwrap().events.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&bo, &cb), ["tasks.created"]);
    assert_eq!(kinds(&al, &ca), ["tasks.created"]);
    a.ok(&al, "projects.unshare", json!({"project": p, "subject": "bob"}));
    let cb2 = a.core.pulse_now().unwrap();
    a.task(&al, &p, "two");
    assert!(kinds(&bo, &cb2).is_empty(), "bob left, so he hears nothing more from this project");
    // but bob is told he was removed
    assert_eq!(kinds(&bo, &cb).iter().filter(|k| *k == "projects.unshared").count(), 1);
}

#[test]
fn export_holds_the_whole_project() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let t = a.task(&al, &p, "x");
    a.ok(&al, "tasks.update", json!({"project": p, "id": t["id"], "archived": true}));
    a.task(&al, &p, "y");
    a.ok(&al, "tasks.labels.create", json!({"project": p, "name": "l"}));
    a.ok(&al, "discussion.add", json!({"project": p, "task": t["id"], "body": "c"}));
    let e = a.ok(&al, "export.project", json!({"project": p}));
    assert_eq!(e["tasks"].as_array().unwrap().len(), 2, "archived tasks are included");
    assert_eq!(e["labels"].as_array().unwrap().len(), 1);
    assert_eq!(e["comments"].as_array().unwrap().len(), 1);
    assert_eq!(a.err(&who("bob"), "export.project", json!({"project": p})).category, Category::NotFound);
}

#[test]
fn archived_tasks_can_only_be_restored() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let t = a.task(&al, &p, "x");
    a.ok(&al, "tasks.update", json!({"project": p, "id": t["id"], "archived": true}));
    assert!(a.ok(&al, "tasks.list", json!({"project": p}))["tasks"].as_array().unwrap().is_empty());
    assert_eq!(a.ok(&al, "tasks.list", json!({"project": p, "archived": true}))["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(a.err(&al, "tasks.update", json!({"project": p, "id": t["id"], "title": "y"})).reason.as_deref(), Some("tasks.archived"));
    assert_eq!(a.err(&al, "tasks.move", json!({"project": p, "id": t["id"]})).reason.as_deref(), Some("tasks.archived"));
    a.ok(&al, "tasks.update", json!({"project": p, "id": t["id"], "archived": false}));
}

#[test]
fn deleting_a_project_removes_everything_in_it_after_the_commit() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Home");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = a.task(&al, &p, "x");
    a.ok(&al, "discussion.add", json!({"project": p, "task": t["id"], "body": "c"}));
    a.ok(&al, "tasks.labels.create", json!({"project": p, "name": "l"}));
    a.settle();
    let cb = a.core.pulse_now().unwrap();
    a.ok(&al, "projects.delete", json!({"project": p}));
    assert_eq!(a.err(&al, "tasks.list", json!({"project": p})).category, Category::NotFound);
    assert_eq!(a.err(&bo, "tasks.list", json!({"project": p})).category, Category::NotFound);
    assert!(a.ok(&bo, "projects.list", json!({}))["projects"].as_array().unwrap().is_empty());
    let kinds: Vec<String> = a.core.pulse(&bo, Some(&cb), 50).unwrap().events.iter().map(|e| e.kind.clone()).collect();
    assert_eq!(kinds, ["projects.deleted"], "members hear that it is gone");
    a.settle();
}

#[test]
fn a_retried_create_runs_once() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let one = a.core.call_as(&al, "tasks.create", json!({"project": p, "title": "once"}), Some("k")).unwrap();
    let two = a.core.call_as(&al, "tasks.create", json!({"project": p, "title": "once"}), Some("k")).unwrap();
    assert!(two.replayed);
    assert_eq!(one.output["id"], two.output["id"]);
    assert_eq!(a.titles(&al, &p, "todo"), ["once"]);
}

#[test]
fn prefs_default_and_change_and_tell_only_their_owner() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    assert_eq!(a.ok(&al, "prefs.get", json!({}))["theme"], "shadcn");
    assert_eq!(a.ok(&al, "prefs.get", json!({}))["scheme"], "auto");
    let (ca, cb) = (a.core.pulse_now().unwrap(), a.core.pulse_now().unwrap());
    a.ok(&al, "prefs.set", json!({"theme": "ink", "language": "ar"}));
    assert_eq!(a.ok(&al, "prefs.get", json!({}))["language"], "ar");
    assert_eq!(a.ok(&bo, "prefs.get", json!({}))["language"], "en");
    assert_eq!(a.core.pulse(&al, Some(&ca), 10).unwrap().events.len(), 1);
    assert!(a.core.pulse(&bo, Some(&cb), 10).unwrap().events.is_empty());
}

#[test]
fn input_that_could_hurt_is_refused_before_any_plugin_sees_it() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    for bad in [json!({"project": p, "title": ""}), json!({"project": p, "title": "x", "priority": 11}), json!({"project": p, "title": "x", "due": "tomorrow"}), json!({"project": p, "title": "x", "nope": 1})] {
        assert_eq!(a.err(&al, "tasks.create", bad).category, Category::Invalid);
    }
    assert_eq!(a.err(&al, "tasks.create", json!({"title": "no project"})).category, Category::Invalid);
}

#[test]
fn memory_and_sqlite_tell_the_same_story() {
    fn story(a: &App) -> Vec<Value> {
        let (al, bo) = (who("alice"), who("bob"));
        let mut out = vec![];
        let p = a.project(&al, "Home");
        a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
        let l = a.ok(&al, "tasks.labels.create", json!({"project": p, "name": "x"}));
        for (i, n) in ["a", "b", "c", "d"].iter().enumerate() {
            let t = a.ok(&if i % 2 == 0 { al.clone() } else { bo.clone() }, "tasks.create", json!({"project": p, "title": n, "priority": i, "assignee": "bob", "labels": [l["id"]]}));
            out.push(t);
        }
        let first = out[0]["id"].clone();
        a.ok(&bo, "tasks.move", json!({"project": p, "id": out[3]["id"], "after": first}));
        a.ok(&al, "tasks.update", json!({"project": p, "id": first, "status": "done"}));
        a.ok(&al, "discussion.add", json!({"project": p, "task": first, "body": "hi"}));
        a.settle();
        out.push(a.ok(&al, "tasks.list", json!({"project": p})));
        out.push(a.ok(&bo, "tasks.my", json!({})));
        out.push(a.ok(&bo, "inbox.list", json!({})));
        out.push(a.ok(&al, "export.project", json!({"project": p})));
        out.push(a.ok(&al, "audit.list", json!({"project": p})));
        out
    }
    assert_eq!(story(&app_on("memory")), story(&app_on("sqlite")));
}

#[test]
fn a_viewer_role_sees_what_they_may_do_in_describe() {
    let a = app();
    let d = a.core.describe(&viewer("vic"));
    assert_eq!(d["operations"]["projects.create"]["allowed"], false);
    assert_eq!(d["operations"]["prefs.get"]["allowed"], true);
    assert_eq!(d["permissions"]["projects.read"]["held"], true);
    let kinds: std::collections::BTreeMap<String, String> = d["plugins"].as_array().unwrap().iter().filter(|p| p["state"] == "active").map(|p| (p["id"].as_str().unwrap().to_string(), p["kind"].as_str().unwrap().to_string())).collect();
    assert_eq!(kinds["@madar/notify-inbox"], "provider");
    assert_eq!(kinds["@nuah/theme-phantom-onyx"], "theme");
    assert_eq!(kinds["@nuah/db-memory"], "adapter");
    assert_eq!(kinds["@madar/tasks"], "feature");
    assert_eq!(d["themes"].as_array().unwrap().len(), 13);
    // fonts are data plugins too (ADR 0090): the open-licence families and Satoshi, with their faces
    let sets: Vec<&str> = d["fonts"].as_array().unwrap().iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(sets, ["@nuah/fonts-fontshare", "@nuah/fonts-google"]);
    assert_eq!(kinds["@nuah/fonts-google"], "font");
    assert_eq!(d["fonts"][0]["families"]["schema"], "fonts/1");
    let onyx = d["themes"].as_array().unwrap().iter().find(|t| t["id"] == "@nuah/theme-phantom-onyx").expect("the default preset is there");
    assert_eq!(onyx["tokens"]["schema"], "theme/1");
    assert_eq!(d["extension_points"]["notify.channel"]["providers"], json!(["@madar/notify-inbox"]));
}

#[test]
fn the_time_a_task_was_made_comes_from_the_clock_port() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    a.clock.advance(5000);
    let t = a.task(&al, &p, "x");
    assert_eq!(t["created_at"], 1_700_000_005_000i64);
}

#[test]
fn sign_in_gives_an_expiring_session() {
    let clock = FixedClock::at(1_700_000_000_000);
    let hash = AuthPassword::hash_password("correct horse");
    let mut p = profile_server(":memory:", json!([{"username": "alice", "password_hash": hash, "roles": ["member"]}]));
    p.enabled.retain(|e| !["@nuah/db-sqlite", "@nuah/clock-system", "@nuah/ids-random"].contains(&e.as_str()));
    p.enabled.extend(["@nuah/db-memory", "@nuah/clock-fixed", "@nuah/ids-sequential"].map(String::from));
    p.settings.remove("db-sqlite");
    p.settings.insert("@nuah/auth-password".into(), json!({"session_hours": 1, "accounts": [{"username": "alice", "password_hash": hash, "roles": ["member"]}]}));
    p.grants.insert("auth-password".into(), vec![]);
    let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock.clone())), Arc::new(TestIds)])).unwrap_or_else(|p| panic!("{p:#?}"));
    let call = |cred: Option<&str>, op: &str, input: Value| core.call(CallRequest { credential: cred.map(String::from), op: op.into(), input, key: None, contract: None });
    assert_eq!(call(None, "projects.list", json!({})).unwrap_err().category, Category::Unauthenticated, "no credential, no entry");
    let bad = call(None, "auth.sign_in", json!({"username": "alice", "password": "wrong"})).unwrap_err();
    assert_eq!((bad.category, bad.reason.as_deref()), (Category::Unauthenticated, Some("auth.bad_credentials")));
    assert_eq!(call(None, "auth.sign_in", json!({"username": "nobody", "password": "x"})).unwrap_err().reason.as_deref(), Some("auth.bad_credentials"), "same answer for an unknown name");
    let s = call(None, "auth.sign_in", json!({"username": "alice", "password": "correct horse"})).unwrap().output;
    let token = s["token"].as_str().unwrap().to_string();
    let who = call(Some(&token), "auth.who", json!({})).unwrap().output;
    assert_eq!(who["display"], "alice");
    assert_ne!(who["subject"], "alice", "the subject is an opaque id, not the login name");
    assert_eq!(who["subject"], s["who"]["subject"]);
    assert!(call(Some(&token), "projects.create", json!({"name": "Home"})).is_ok());
    assert_eq!(call(Some("made-up"), "projects.list", json!({})).unwrap_err().category, Category::Unauthenticated);
    clock.advance(30 * 60 * 1000);
    call(Some(&token), "auth.refresh", json!({"token": token})).unwrap();
    clock.advance(45 * 60 * 1000);
    assert!(call(Some(&token), "projects.list", json!({})).is_ok(), "refreshed, so still valid");
    clock.advance(2 * 60 * 60 * 1000);
    assert_eq!(call(Some(&token), "projects.list", json!({})).unwrap_err().category, Category::Unauthenticated, "expired");
    let s2 = call(None, "auth.sign_in", json!({"username": "alice", "password": "correct horse"})).unwrap().output;
    let t2 = s2["token"].as_str().unwrap().to_string();
    call(Some(&t2), "auth.sign_out", json!({"token": t2})).unwrap();
    assert_eq!(call(Some(&t2), "projects.list", json!({})).unwrap_err().category, Category::Unauthenticated, "signed out");
    // the public description says how to sign in and how to read what was shared, and nothing else
    let public = core.describe_public();
    assert!(public["operations"].as_object().unwrap().keys().all(|k| k == "auth.sign_in" || k == "shares.open" || k == "shares.file" || k == "sharing.open" || k == "sharing.file" || k == "fonts.get" || k == "fonts.families"));
}

// ---- the database file outlives the process (PRD criteria 6 and 9) -------------------------------

fn temp_db() -> String {
    let dir = std::env::temp_dir().join(format!("madar-test-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("madar.db").display().to_string()
}
fn uuid_like() -> String {
    format!("{}-{:?}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos())
}
fn start_file(path: &str, without: &[&str]) -> std::result::Result<Core, Vec<Problem>> {
    let mut p = profile_embedded(path);
    // `without` names plugins by their short names
    let hit = |id: &str| without.iter().any(|w| id == *w || id.ends_with(&format!("/{w}")));
    p.enabled.retain(|e| !hit(e));
    p.grants.retain(|k, _| !hit(k));
    // a permission of a plugin that is off cannot be given; @nuah/export goes by the same short name as Madar's
    p.permissions.retain(|k, _| !(hit("@nuah/export") && k.starts_with("exports.")));
    Core::start(&distribution(p))
}

#[test]
fn pulse_resumes_after_the_process_restarts() {
    let path = temp_db();
    let al = who("alice");
    let core = start_file(&path, &[]).unwrap();
    let p = core.call_as(&al, "projects.create", json!({"name": "Home"}), None).unwrap().output["id"].as_str().unwrap().to_string();
    let cursor = core.pulse_now().unwrap();
    core.call_as(&al, "tasks.create", json!({"project": p, "title": "after the cursor"}), None).unwrap();
    drop(core);

    let core = start_file(&path, &[]).unwrap();
    let batch = core.pulse(&al, Some(&cursor), 100).unwrap();
    let kinds: Vec<_> = batch.events.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&"tasks.created"), "the event written before the restart is still there: {kinds:?}");
    assert!(!batch.reset, "a cursor from before the restart still works");
    // A person who cannot see the project still hears nothing.
    let other = core.pulse(&who("mallory"), Some(&cursor), 100).unwrap();
    assert!(other.events.iter().all(|e| e.kind != "tasks.created"));
}

#[test]
fn switching_a_plugin_off_removes_what_it_adds_and_keeps_its_data() {
    let path = temp_db();
    let al = who("alice");
    let core = start_file(&path, &[]).unwrap();
    let p = core.call_as(&al, "projects.create", json!({"name": "Home"}), None).unwrap().output["id"].as_str().unwrap().to_string();
    core.call_as(&al, "tasks.create", json!({"project": p, "title": "Keep me"}), None).unwrap();
    drop(core);

    // Everything that needs tasks goes off with it.
    let without = ["tasks", "discussion", "export", "notify", "notify-inbox", "audit", "quota"];
    let off = start_file(&path, &without).unwrap_or_else(|p| panic!("{p:#?}"));
    let d = off.describe(&al);
    assert!(d["operations"].get("tasks.create").is_none(), "its operations are gone");
    assert!(d["operations"].get("projects.create").is_some(), "the rest still works");
    assert_eq!(off.call_as(&al, "tasks.create", json!({"project": p, "title": "x"}), None).unwrap_err().category, Category::NotFound);
    drop(off);

    let back = start_file(&path, &[]).unwrap();
    let list = back.call_as(&al, "tasks.list", json!({"project": p}), None).unwrap().output;
    assert_eq!(list["tasks"][0]["title"], "Keep me", "its data was kept while it was off");
}

// ---- Slots (ADR 0016; PRD criteria 4 and 8) -----------------------------------------------------

struct Pin(Value);
impl Plugin for Pin {
    fn manifest(&self) -> Manifest {
        serde_json::from_value(self.0.clone()).expect("test manifest")
    }
}

fn pin_with(slots: Value) -> Arc<dyn Plugin> {
    Arc::new(Pin(json!({"id": "@acme/pin", "version": "0.1.0", "name": "Pin", "namespaces": ["pin"],
        "requires": {"plugins": ["@madar/tasks"]}, "slots": slots})))
}

fn slot_problems(slots: Value) -> Vec<Problem> {
    let mut p = profile_embedded(":memory:");
    p.enabled.push("@acme/pin".into());
    Core::check(&distribution_with(p, vec![pin_with(slots)]))
}

fn archive_item() -> Value {
    json!({"slot": "task.actions", "id": "pin.archive", "label": {"en": "Archive now", "ar": "أرشفة"},
        "operation": "tasks.update", "args": {"project": "$project.id", "id": "$task.id", "archived": true}})
}

#[test]
fn a_plugin_adds_a_button_by_declaring_it_and_nobody_else_changes() {
    let mut p = profile_test(&[]);
    p.enabled.push("@acme/pin".into());
    let dist = distribution_with(p, vec![pin_with(json!([archive_item()])), Arc::new(TestClock(FixedClock::at(1_700_000_000_000))), Arc::new(TestIds)]);
    let core = Core::start(&dist).unwrap_or_else(|p| panic!("{p:#?}"));
    let d = core.describe(&who("alice"));
    let items: Vec<&Value> = d["slots"].as_array().unwrap().iter().collect();
    // Madar's export item and the new one, in their Slots, each in the caller's reach.
    assert!(items.iter().any(|i| i["id"] == "export.project" && i["slot"] == "project.actions"));
    let mine = items.iter().find(|i| i["id"] == "pin.archive").expect("the new item is listed");
    assert_eq!((mine["slot"].as_str(), mine["operation"].as_str(), mine["plugin"].as_str()), (Some("task.actions"), Some("tasks.update"), Some("@acme/pin")));
    assert_eq!(mine["label"]["en"], "Archive now");
    // The item does what its Operation does: run it the way a Face would, with the context filled in.
    let al = who("alice");
    let proj = core.call_as(&al, "projects.create", json!({"name": "Home"}), None).unwrap().output;
    let task = core.call_as(&al, "tasks.create", json!({"project": proj["id"], "title": "Old"}), None).unwrap().output;
    let ran = core.call_as(&al, "tasks.update", json!({"project": proj["id"], "id": task["id"], "archived": true}), None).unwrap().output;
    assert_eq!(ran["archived"], true);
}

#[test]
fn before_sign_in_a_face_learns_nothing_about_slots() {
    let a = app();
    assert!(a.core.describe_public().get("slots").is_none());
    assert!(!a.core.describe(&who("alice"))["slots"].as_array().unwrap().is_empty());
}

#[test]
fn the_resolver_rejects_slot_items_that_cannot_work() {
    assert_eq!(slot_problems(json!([archive_item()])), vec![], "the good item resolves");
    let codes = |slots: Value| slot_problems(slots).into_iter().map(|p| (p.code, p.message)).collect::<Vec<_>>();
    let with = |change: &dyn Fn(&mut Value)| {
        let mut i = archive_item();
        change(&mut i);
        codes(json!([i]))
    };
    let has = |found: &[(String, String)], code: &str, word: &str| found.iter().any(|(c, m)| c == code && m.contains(word));
    assert!(has(&with(&|i| i["operation"] = json!("tasks.nope")), "bad_slot", "no enabled plugin declares"));
    assert!(has(&with(&|i| { i["args"].as_object_mut().unwrap().remove("id"); }), "bad_slot", "requires id"));
    assert!(has(&with(&|i| { i["args"]["colour"] = json!("red"); }), "bad_slot", "no input called colour"));
    assert!(has(&with(&|i| i["id"] = json!("elsewhere.archive")), "name_outside_namespace", "elsewhere.archive"));
    assert!(has(&with(&|i| i["label"] = json!({"ar": "x"})), "bad_slot", "English label"));
    assert!(has(&with(&|i| i["args"]["id"] = json!("$Task id")), "bad_slot", "not `$name`"));
    assert!(has(&with(&|i| i["result"] = json!("download")), "bad_slot", "file"));
    assert!(has(&with(&|i| i["slot"] = json!("Task Actions")), "bad_slot", "lowercase"));
    // The same id twice, in one plugin.
    assert!(has(&codes(json!([archive_item(), archive_item()])), "duplicate_slot_item", "pin.archive"));
}

// ---- policy-allow-all (ADR 0018) ------------------------------------------------------------------

#[test]
fn allow_all_ignores_roles_but_not_what_the_project_grants() {
    let clock = FixedClock::at(1_700_000_000_000);
    let mut p = profile_test(&[]);
    p.enabled.retain(|e| e != "@nuah/policy-roles");
    p.enabled.push("@nuah/policy-allow-all".into());
    let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock)), Arc::new(TestIds)])).unwrap_or_else(|p| panic!("{p:#?}"));
    // Nobody has any Role: under allow-all that makes no difference.
    let (owner, viewer, stranger) = (Identity::new("alice", "alice", &[]), Identity::new("bob", "bob", &[]), Identity::new("eve", "eve", &[]));
    let call = |who: &Identity, op: &str, input: Value| core.call_as(who, op, input, None).map(|r| r.output);
    let proj = call(&owner, "projects.create", json!({"name": "Home"})).expect("no Role is needed to start a project").clone();
    let id = proj["id"].as_str().unwrap().to_string();
    call(&owner, "projects.share", json!({"project": id, "subject": "bob", "level": "viewer"})).unwrap();

    assert!(call(&viewer, "tasks.list", json!({"project": id})).is_ok(), "a viewer reads");
    let denied = call(&viewer, "tasks.create", json!({"project": id, "title": "x"})).unwrap_err();
    assert_eq!(denied.category, Category::Denied, "a viewer may not write, whatever the policy");
    assert_eq!(call(&stranger, "tasks.list", json!({"project": id})).unwrap_err().category, Category::NotFound);
    // The can-list tells the viewer the truth too.
    let seen = call(&viewer, "projects.get", json!({"project": id})).unwrap();
    assert!(!seen["can"].as_array().unwrap().iter().any(|c| c == "projects.write"), "{}", seen["can"]);
    assert!(call(&owner, "tasks.create", json!({"project": id, "title": "ok"})).is_ok());
}

// ---- preferences (ADR 0021) -----------------------------------------------------------------------

#[test]
fn each_plugin_declares_its_own_preferences_and_the_prefs_plugin_checks_them() {
    let a = app();
    let al = who("alice");
    let keys: Vec<String> = a.ok(&al, "prefs.schema", json!({}))["items"].as_array().unwrap().iter().map(|i| i["key"].as_str().unwrap().to_string()).collect();
    for k in ["theme", "language", "density", "calendar", "confirm_before_delete", "tasks.default_priority", "tasks.due_soon_days", "projects.default_tab"] {
        assert!(keys.contains(&k.to_string()), "{k} is declared: {keys:?}");
    }
    let got = a.ok(&al, "prefs.get", json!({}));
    assert_eq!(got["tasks.default_priority"], 0);
    assert_eq!(got["confirm_before_delete"], true);
    a.ok(&al, "prefs.set", json!({"tasks.default_priority": 7, "calendar": "hijri", "avatar_color": "#1a2b3c"}));
    let got = a.ok(&al, "prefs.get", json!({}));
    assert_eq!((got["tasks.default_priority"].clone(), got["calendar"].clone(), got["avatar_color"].clone()), (json!(7), json!("hijri"), json!("#1a2b3c")));
    // refused: unknown key, out of range, not a choice, wrong type, bad colour
    for bad in [json!({"nope": 1}), json!({"tasks.default_priority": 11}), json!({"calendar": "lunar"}), json!({"confirm_before_delete": "yes"}), json!({"avatar_color": "red"})] {
        assert_eq!(a.err(&al, "prefs.set", bad.clone()).category, Category::Invalid, "{bad}");
    }
    // one bad key means nothing is stored
    a.err(&al, "prefs.set", json!({"density": "compact", "calendar": "lunar"}));
    assert_eq!(a.ok(&al, "prefs.get", json!({}))["density"], "comfortable");
    // only your own
    assert_eq!(a.ok(&who("bob"), "prefs.get", json!({}))["tasks.default_priority"], 0);
}

#[test]
fn a_plugin_that_offers_preferences_still_runs_when_the_prefs_plugin_is_off() {
    let path = temp_db();
    let core = start_file(&path, &["prefs"]).unwrap_or_else(|p| panic!("{p:#?}"));
    let al = who("alice");
    let p = core.call_as(&al, "projects.create", json!({"name": "Home"}), None).unwrap().output["id"].as_str().unwrap().to_string();
    core.call_as(&al, "tasks.create", json!({"project": p, "title": "still works"}), None).unwrap();
    assert!(core.call_as(&al, "prefs.get", json!({}), None).is_err(), "the Operation is gone with its plugin");
}

// ---- knowledge, pages, links, editor (ADR 0019, 0020, 0022) ---------------------------------------------------

fn doc_with(text_: &str, refs: &[(&str, &str)]) -> Value {
    let mut kids = vec![json!({"type": "text", "text": text_})];
    for (k, i) in refs {
        kids.push(json!({"type": "entityRef", "attrs": {"kind": k, "id": i}}));
    }
    json!({"type": "doc", "content": [{"type": "paragraph", "content": kids}]})
}

#[test]
fn project_pages_form_a_tree_that_follows_the_projects_access() {
    let a = app();
    let (al, bo, ve, mal) = (who("alice"), who("bob"), viewer("vera"), who("mallory"));
    let p = a.project(&al, "Docs");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    a.ok(&al, "projects.share", json!({"project": p, "subject": "vera", "level": "viewer"}));
    let root = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Guide"}));
    let (r, ) = (root["id"].as_str().unwrap().to_string(),);
    let b = a.ok(&bo, "knowledge.create", json!({"project": p, "title": "Setup", "parent": r}))["id"].as_str().unwrap().to_string();
    let c = a.ok(&bo, "knowledge.create", json!({"project": p, "title": "Usage", "parent": r}))["id"].as_str().unwrap().to_string();
    let titles = |who: &Identity| -> Vec<String> { a.ok(who, "knowledge.list", json!({"project": p}))["pages"].as_array().unwrap().iter().map(|x| x["title"].as_str().unwrap().to_string()).collect() };
    assert_eq!(titles(&ve), ["Guide", "Setup", "Usage"]);
    // the viewer reads but does not write; a stranger does not even know the project
    assert_eq!(a.ok(&ve, "knowledge.get", json!({"project": p, "id": b}))["title"], "Setup");
    assert_eq!(a.err(&ve, "knowledge.create", json!({"project": p, "title": "No"})).category, Category::Denied);
    assert_eq!(a.err(&mal, "knowledge.list", json!({"project": p})).category, Category::NotFound);
    // a page of another project is not reachable through this one
    let q = a.project(&al, "Other");
    assert_eq!(a.err(&al, "knowledge.get", json!({"project": q, "id": b})).category, Category::NotFound);
    // reorder: Usage before Setup
    a.ok(&bo, "knowledge.move", json!({"project": p, "id": c, "parent": r, "before": b}));
    let kids: Vec<String> = a.ok(&al, "knowledge.list", json!({"project": p}))["pages"].as_array().unwrap().iter().filter(|x| x["parent"] == r.as_str()).map(|x| x["title"].as_str().unwrap().to_string()).collect();
    assert_eq!(kids, ["Usage", "Setup"]);
    // a page cannot go under itself or its own child
    assert_eq!(a.err(&al, "knowledge.move", json!({"project": p, "id": r, "parent": b})).category, Category::Invalid);
    assert_eq!(a.err(&al, "knowledge.move", json!({"project": p, "id": r, "parent": r})).category, Category::Invalid);
    // move under another page, then delete the branch
    a.ok(&al, "knowledge.move", json!({"project": p, "id": b, "parent": c}));
    let gone = a.ok(&al, "knowledge.delete", json!({"project": p, "id": c}));
    assert_eq!(gone["removed"], 2);
    assert_eq!(titles(&al), ["Guide"]);
    // search by title
    a.ok(&al, "knowledge.create", json!({"project": p, "title": "Release notes"}));
    assert_eq!(a.ok(&al, "knowledge.search", json!({"project": p, "q": "RELEASE"}))["pages"].as_array().unwrap().len(), 1);
}

#[test]
fn pages_nest_to_a_limit_and_an_edit_of_a_stale_copy_is_a_conflict() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Deep");
    let mut parent = Value::Null;
    for n in 1..=12 {
        let r = a.ok(&al, "knowledge.create", json!({"project": p, "title": format!("L{n}"), "parent": parent}));
        parent = r["id"].clone();
    }
    assert_eq!(a.err(&al, "knowledge.create", json!({"project": p, "title": "L13", "parent": parent})).reason.as_deref(), Some("pages.too_deep"));
    let page = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Edit me"}));
    let (id, rev) = (page["id"].as_str().unwrap(), page["rev"].as_u64().unwrap());
    a.ok(&al, "knowledge.update", json!({"project": p, "id": id, "title": "First", "expected_rev": rev}));
    let e = a.err(&al, "knowledge.update", json!({"project": p, "id": id, "title": "Second", "expected_rev": rev}));
    assert_eq!((e.category, e.reason.as_deref()), (Category::Conflict, Some("pages.stale_revision")));
    // a body that is not a document is refused before anything is stored
    assert_eq!(a.err(&al, "knowledge.update", json!({"project": p, "id": id, "body": {"type": "paragraph"}})).category, Category::Invalid);
}

#[test]
fn emoji_sets_come_from_plugins_and_the_choice_is_a_preference() {
    let a = app();
    let al = who("alice");
    let sets = a.ok(&al, "emoji.sets", json!({}));
    let ids: Vec<&str> = sets["sets"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"system") && ids.contains(&"twemoji"), "the plugin's own sets are offered: {ids:?}");
    let schema = a.ok(&al, "prefs.schema", json!({}));
    let item = schema["items"].as_array().unwrap().iter().find(|i| i["key"] == "emoji.set").expect("the choice is in the settings");
    assert_eq!(item["group"], "appearance");
    assert_eq!(item["choices"].as_array().unwrap().len(), ids.len());
    a.ok(&al, "prefs.set", json!({"emoji.set": "microsoft"}));
    assert_eq!(a.ok(&al, "prefs.get", json!({}))["emoji.set"], "microsoft");
    assert_eq!(a.err(&al, "prefs.set", json!({"emoji.set": "nonsense"})).category, Category::Invalid, "only a set a plugin offers");
}

#[test]
fn your_own_pages_live_in_a_space_and_search_can_stay_in_one() {
    let a = app();
    let al = who("alice");
    let w = a.ok(&al, "spaces.create", json!({"name": "Studio"}))["id"].as_str().unwrap().to_string();
    let home = a.ok(&al, "pages.create", json!({"title": "Zebra plan"}));
    let studio = a.ok(&al, "pages.create", json!({"title": "Zebra mural", "space": w}));
    let under = a.ok(&al, "pages.create", json!({"title": "Zebra sketch", "parent": studio["id"], "space": "default"}));
    assert_eq!(home["space"], "default");
    assert_eq!(under["space"], json!(w), "a page goes in its parent's Space");
    let titles = |v: &Value| -> Vec<String> { let mut t: Vec<String> = v["pages"].as_array().unwrap().iter().map(|p| p["title"].as_str().unwrap().to_string()).collect(); t.sort(); t };
    assert_eq!(titles(&a.ok(&al, "pages.list", json!({"space": "default"}))), ["Zebra plan"]);
    assert_eq!(titles(&a.ok(&al, "pages.list", json!({"space": w}))), ["Zebra mural", "Zebra sketch"]);
    assert_eq!(titles(&a.ok(&al, "pages.list", json!({}))).len(), 3, "no Space asked for: all of them");
    a.settle();
    let all = a.ok(&al, "search.query", json!({"q": "zebra"}));
    assert_eq!(all["items"].as_array().unwrap().len(), 3);
    let one = a.ok(&al, "search.query", json!({"q": "zebra", "space": w}));
    assert_eq!(one["items"].as_array().unwrap().len(), 2);
    // move a page with what is under it into the default Space: it becomes a top page there
    a.ok(&al, "pages.set_space", json!({"id": studio["id"], "space": "default"}));
    assert_eq!(titles(&a.ok(&al, "pages.list", json!({"space": "default"}))).len(), 3);
    assert!(titles(&a.ok(&al, "pages.list", json!({"space": w}))).is_empty());
    assert_eq!(a.err(&al, "knowledge.set_space", json!({"project": "x", "id": "y", "space": "z"})).category, Category::NotFound, "only your own pages have Spaces");
}

#[test]
fn open_task_blocks_on_pages_can_be_listed_and_ticked_and_a_checklist_is_not_a_task() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let item = |id: &str, text: &str, checked: bool| json!({"type": "taskBlock", "attrs": {"checked": checked, "blockId": id}, "content": [{"type": "text", "text": text}]});
    let body = |items: Vec<Value>| json!({"type": "doc", "content": items});
    // text and other leaf nodes come before the task: ticking must not touch them
    let mut lines = vec![json!({"type": "paragraph", "content": [{"type": "text", "text": "intro"}]}), json!({"type": "horizontalRule"})];
    lines.extend([item("b1", "buy milk", false), item("b2", "call mum", true), item("b3", "book flights", false)]);
    let mine = a.ok(&al, "pages.create", json!({"title": "Errands", "body": body(lines)}));
    let shared = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Launch", "body": body(vec![item("c1", "write notes", false)])}));
    a.settle();
    let items = |v: &Value| -> Vec<String> { let mut t: Vec<String> = v["items"].as_array().unwrap().iter().map(|x| x["text"].as_str().unwrap().to_string()).collect(); t.sort(); t };
    let all = a.ok(&al, "pages.tasks", json!({}));
    assert_eq!(items(&all), ["book flights", "buy milk", "write notes"], "ticked ones are not open");
    let hit = all["items"].as_array().unwrap().iter().find(|x| x["text"] == "write notes").unwrap();
    assert_eq!(hit["project_name"], "Home");
    assert_eq!(items(&a.ok(&al, "pages.tasks", json!({"space": "other"}))), Vec::<String>::new(), "a Space with none of them");
    assert_eq!(items(&a.ok(&al, "pages.tasks", json!({"space": "default"}))), ["book flights", "buy milk", "write notes"], "a project never moved is in the personal Space");
    let w = a.ok(&al, "spaces.create", json!({"name": "Studio"}))["id"].as_str().unwrap().to_string();
    a.ok(&al, "projects.move", json!({"project": p, "space": w}));
    assert_eq!(items(&a.ok(&al, "pages.tasks", json!({"space": w}))), ["write notes"], "the project's pages follow the project");
    assert_eq!(items(&a.ok(&al, "pages.tasks", json!({"space": "default"}))), ["book flights", "buy milk"]);
    a.ok(&al, "projects.move", json!({"project": p, "space": "default"}));
    a.ok(&al, "pages.set_task", json!({"id": mine["id"], "block": "b1", "checked": true}));
    a.ok(&al, "knowledge.set_task", json!({"project": p, "id": shared["id"], "block": "c1", "checked": true}));
    assert_eq!(items(&a.ok(&al, "pages.tasks", json!({}))), ["book flights"]);
    a.ok(&al, "pages.set_task", json!({"id": mine["id"], "block": "b1", "checked": false}));
    assert_eq!(items(&a.ok(&al, "pages.tasks", json!({}))), ["book flights", "buy milk"]);
    assert_eq!(a.err(&al, "pages.set_task", json!({"id": mine["id"], "block": "nope", "checked": true})).category, Category::NotFound);
    // a checklist is not a task (ADR 0075): its items are never listed
    let checklist = json!({"type": "doc", "content": [{"type": "taskList", "content": [{"type": "taskItem", "attrs": {"checked": false, "blockId": "k1"}, "content": [{"type": "paragraph", "content": [{"type": "text", "text": "pack socks"}]}]}]}]});
    a.ok(&al, "pages.create", json!({"title": "Packing", "body": checklist}));
    a.settle();
    assert!(!items(&a.ok(&al, "pages.tasks", json!({}))).contains(&"pack socks".to_string()));
    // details: ones with a due date come first, soonest first, and carry their details
    let dated = json!({"type": "doc", "content": [{"type": "taskBlock", "attrs": {"checked": false, "blockId": "d1", "due": "2026-12-01", "priority": "high", "details": "bring ID"}, "content": [{"type": "text", "text": "renew passport"}]},
        {"type": "taskBlock", "attrs": {"checked": false, "blockId": "d2", "due": "2026-11-20"}, "content": [{"type": "text", "text": "pay rent"}]}]});
    a.ok(&al, "pages.create", json!({"title": "Admin", "body": dated}));
    a.settle();
    let list = a.ok(&al, "pages.tasks", json!({}));
    let order: Vec<&str> = list["items"].as_array().unwrap().iter().map(|x| x["text"].as_str().unwrap()).collect();
    assert_eq!(&order[..2], ["pay rent", "renew passport"], "dated first, soonest first");
    assert_eq!((list["items"][1]["priority"].as_str(), list["items"][1]["notes"].as_str(), list["items"][1]["due"].as_str()), (Some("high"), Some("bring ID"), Some("2026-12-01")));
    let ve = viewer("vic");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "vic", "level": "viewer"}));
    assert_eq!(a.err(&ve, "knowledge.set_task", json!({"project": p, "id": shared["id"], "block": "c1", "checked": false})).category, Category::Denied, "a viewer cannot tick");
}

#[test]
fn a_page_icon_is_one_emoji_not_a_paragraph() {
    let a = app();
    let al = who("alice");
    let p = a.ok(&al, "pages.create", json!({"title": "Icons", "icon": "👨‍👩‍👧‍👦"}));
    assert_eq!(p["icon"], "👨‍👩‍👧‍👦", "a joined family is one emoji");
    a.ok(&al, "pages.update", json!({"id": p["id"], "icon": "🚀"}));
    a.ok(&al, "pages.update", json!({"id": p["id"], "icon": null}));
    for bad in ["this is a whole sentence of text", "two words", "", "a\nb"] {
        assert_eq!(a.err(&al, "pages.update", json!({"id": p["id"], "icon": bad})).category, Category::Invalid, "{bad:?}");
    }
    assert_eq!(a.err(&al, "pages.create", json!({"title": "Nope", "icon": "a very long paragraph pretending to be an icon"})).category, Category::Invalid);
}

#[test]
fn a_folder_only_organises_and_lives_in_folders() {
    let a = app();
    let al = who("alice");
    let f = a.ok(&al, "pages.create", json!({"title": "Work", "folder": true}));
    assert_eq!(f["folder"], true);
    let sub = a.ok(&al, "pages.create", json!({"title": "2026", "folder": true, "parent": f["id"]}));
    let pg = a.ok(&al, "pages.create", json!({"title": "Notes", "parent": sub["id"]}));
    assert_eq!(pg["folder"], false);
    assert_eq!(a.err(&al, "pages.create", json!({"title": "Nope", "folder": true, "parent": pg["id"]})).reason.as_deref(), Some("pages.bad_parent"), "a folder does not go inside a page");
    assert_eq!(a.err(&al, "pages.move", json!({"id": sub["id"], "parent": pg["id"]})).reason.as_deref(), Some("pages.bad_parent"));
    a.ok(&al, "pages.move", json!({"id": pg["id"], "parent": f["id"]}));
    let found = a.ok(&al, "pages.search", json!({"q": "work"}));
    assert!(found["pages"].as_array().unwrap().is_empty(), "folders are not search results");
}

#[test]
fn personal_pages_are_private_to_their_owner() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let n = a.ok(&al, "pages.create", json!({"title": "Diary", "body": doc_with("secret", &[])}));
    let id = n["id"].as_str().unwrap();
    assert_eq!(a.ok(&al, "pages.get", json!({"id": id}))["title"], "Diary");
    assert_eq!(a.err(&bo, "pages.get", json!({"id": id})).category, Category::NotFound);
    assert!(a.ok(&bo, "pages.list", json!({}))["pages"].as_array().unwrap().is_empty());
    assert_eq!(a.err(&bo, "pages.update", json!({"id": id, "title": "mine now"})).category, Category::NotFound);
    // a note never shows up as a project page, and the other way round
    let p = a.project(&al, "P");
    assert_eq!(a.err(&al, "knowledge.get", json!({"project": p, "id": id})).category, Category::NotFound);
    // nothing about a note reaches another person's live feed
    let (cb, ) = (a.core.pulse_now().unwrap(), );
    a.ok(&al, "pages.update", json!({"id": id, "title": "Journal"}));
    assert!(a.core.pulse(&bo, Some(&cb), 10).unwrap().events.is_empty());
}

#[test]
fn references_remember_what_refers_to_what_and_follow_edits() {
    let a = app();
    let (al, mal) = (who("alice"), who("mallory"));
    let p = a.project(&al, "Wiki");
    let t = a.task(&al, &p, "Fix login");
    let target = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Design"}))["id"].as_str().unwrap().to_string();
    let t_id = t["id"].as_str().unwrap().to_string();
    let src = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": doc_with("see", &[("pages.page", &target), ("tasks.task", &t_id)])}));
    let src_id = src["id"].as_str().unwrap().to_string();
    a.settle();
    let to = |kind: &str, id: &str| -> Vec<String> { a.ok(&al, "refs.to", json!({"project": p, "kind": kind, "id": id}))["links"].as_array().unwrap().iter().map(|l| l["title"].as_str().unwrap().to_string()).collect() };
    assert_eq!(to("pages.page", &target), ["Plan"]);
    assert_eq!(to("tasks.task", &t_id), ["Plan"]);
    // editing the source to drop one reference removes that link only
    a.ok(&al, "knowledge.update", json!({"project": p, "id": src_id, "body": doc_with("see", &[("pages.page", &target)])}));
    a.settle();
    assert_eq!(to("pages.page", &target), ["Plan"]);
    assert!(to("tasks.task", &t_id).is_empty());
    // deleting the source removes the rest
    a.ok(&al, "knowledge.delete", json!({"project": p, "id": src_id}));
    a.settle();
    assert!(to("pages.page", &target).is_empty());
    // backlinks are answered only to people who can see the project
    assert_eq!(a.err(&mal, "refs.to", json!({"project": p, "kind": "pages.page", "id": target})).category, Category::NotFound);
    // pages: your own, and only yours
    let n = a.ok(&al, "pages.create", json!({"title": "Idea", "body": doc_with("x", &[("pages.page", "elsewhere")])}));
    a.settle();
    let mine = a.ok(&al, "refs.mine", json!({"kind": "pages.page", "id": "elsewhere"}));
    assert_eq!(mine["links"][0]["from"]["id"], n["id"]);
    assert!(a.ok(&mal, "refs.mine", json!({"kind": "pages.page", "id": "elsewhere"}))["links"].as_array().unwrap().is_empty());
}

#[test]
fn every_element_kind_has_an_icon_and_a_label_in_both_languages() {
    let a = app();
    let all = a.ok(&who("alice"), "editor.elements", json!({}));
    for k in all["kinds"].as_array().unwrap() {
        assert!(k["icon"].as_str().is_some_and(|i| !i.is_empty()), "{} has an icon", k["kind"]);
        assert!(k["label"]["en"].as_str().is_some_and(|l| !l.is_empty()) && k["label"]["ar"].as_str().is_some_and(|l| !l.is_empty()), "{} has both labels", k["kind"]);
        assert!(k["module"].as_str().is_some_and(|m| m.starts_with("/plugins/")), "{} has a module", k["kind"]);
    }
}

#[test]
fn switching_pages_off_keeps_its_data_and_the_rest_runs() {
    let path = temp_db();
    let al = who("alice");
    let core = start_file(&path, &[]).unwrap();
    let p = core.call_as(&al, "projects.create", json!({"name": "Home"}), None).unwrap().output["id"].as_str().unwrap().to_string();
    core.call_as(&al, "knowledge.create", json!({"project": p, "title": "Kept"}), None).unwrap();
    drop(core);
    let core = start_file(&path, &["pages", "refs", "shares"]).unwrap_or_else(|p| panic!("{p:#?}"));
    assert!(core.call_as(&al, "knowledge.list", json!({"project": p}), None).is_err());
    core.call_as(&al, "tasks.create", json!({"project": p, "title": "still fine"}), None).unwrap();
    drop(core);
    let core = start_file(&path, &[]).unwrap();
    assert_eq!(core.call_as(&al, "knowledge.list", json!({"project": p}), None).unwrap().output["pages"][0]["title"], "Kept");
}

// ---- custom attributes, query, stats, focus, rich descriptions (ADR 0024) -----------------------------------

fn project_with_attributes(a: &App, al: &Identity) -> String {
    let attrs = json!([{"key": "estimate", "label": "Estimate", "type": "number"}, {"key": "area", "label": "Area", "type": "choice", "choices": ["web", "api"]},
                       {"key": "ship", "label": "Ship date", "type": "date"}, {"key": "blocked", "label": "Blocked", "type": "boolean"}]);
    a.ok(al, "projects.create", json!({"name": "Attr", "attributes": attrs}))["id"].as_str().unwrap().to_string()
}

#[test]
fn custom_attributes_are_defined_by_the_project_and_checked_on_tasks() {
    let a = app();
    let al = who("alice");
    let p = project_with_attributes(&a, &al);
    let t = a.ok(&al, "tasks.create", json!({"project": p, "title": "A", "custom": {"estimate": 5, "area": "web", "ship": "2026-12-01", "blocked": false}}));
    assert_eq!(t["custom"]["estimate"], 5);
    for bad in [json!({"nope": 1}), json!({"estimate": "five"}), json!({"area": "mobile"}), json!({"ship": "soon"}), json!({"blocked": "no"})] {
        assert_eq!(a.err(&al, "tasks.create", json!({"project": p, "title": "B", "custom": bad.clone()})).category, Category::Invalid, "{bad}");
    }
    // update merges, and null removes one value
    let u = a.ok(&al, "tasks.update", json!({"project": p, "id": t["id"], "custom": {"estimate": 8, "area": null}}));
    assert_eq!((u["custom"]["estimate"].clone(), u["custom"]["area"].clone(), u["custom"]["ship"].clone()), (json!(8), Value::Null, json!("2026-12-01")));
    // the schema itself is checked: duplicate keys, a choice without choices
    let dup = json!([{"key": "x", "label": "X", "type": "text"}, {"key": "x", "label": "X2", "type": "text"}]);
    assert_eq!(a.err(&al, "projects.update", json!({"project": p, "attributes": dup})).category, Category::Invalid);
    let lonely = json!([{"key": "c", "label": "C", "type": "choice"}]);
    assert_eq!(a.err(&al, "projects.update", json!({"project": p, "attributes": lonely})).category, Category::Invalid);
}

#[test]
fn tasks_can_be_found_filtered_and_sorted_including_by_a_custom_attribute() {
    let a = app();
    let al = who("alice");
    let p = project_with_attributes(&a, &al);
    for (title, prio, est, area, due) in [("Alpha", 2, 8, "web", "2026-01-05"), ("Beta", 9, 3, "api", "2026-01-01"), ("Gamma", 5, 5, "web", "2026-01-09")] {
        a.ok(&al, "tasks.create", json!({"project": p, "title": title, "priority": prio, "due": due, "custom": {"estimate": est, "area": area}}));
    }
    let titles = |input: Value| -> Vec<String> { a.ok(&al, "tasks.query", input)["tasks"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_string()).collect() };
    assert_eq!(titles(json!({"project": p, "sort": "priority", "desc": true})), ["Beta", "Gamma", "Alpha"]);
    assert_eq!(titles(json!({"project": p, "sort": "custom.estimate"})), ["Beta", "Gamma", "Alpha"]);
    assert_eq!(titles(json!({"project": p, "custom": {"area": "web"}, "sort": "due"})), ["Alpha", "Gamma"]);
    assert_eq!(titles(json!({"project": p, "priority_min": 5, "sort": "title"})), ["Beta", "Gamma"]);
    assert_eq!(titles(json!({"project": p, "due_before": "2026-01-05", "sort": "due"})), ["Beta", "Alpha"]);
    assert_eq!(titles(json!({"project": p, "q": "amm"})), ["Gamma"]);
    // paging reports the total
    let page = a.ok(&al, "tasks.query", json!({"project": p, "sort": "title", "limit": 2}));
    assert_eq!((page["tasks"].as_array().unwrap().len(), page["total"].clone(), page["next"].clone()), (2, json!(3), json!(2)));
    // sorting by something that is not a column or an attribute is refused
    assert_eq!(a.err(&al, "tasks.query", json!({"project": p, "sort": "custom.nope"})).category, Category::Invalid);
    assert_eq!(a.err(&al, "tasks.query", json!({"project": p, "sort": "notes; drop"})).category, Category::Invalid);
    // a stranger cannot ask
    assert_eq!(a.err(&who("mallory"), "tasks.query", json!({"project": p})).category, Category::NotFound);
}

#[test]
fn the_overview_counts_columns_bands_overdue_and_completions_per_day() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Stats");
    let today = date_of_clock(&a);
    let t1 = a.ok(&al, "tasks.create", json!({"project": p, "title": "late", "priority": 9, "due": "2020-01-01"}));
    a.ok(&al, "tasks.create", json!({"project": p, "title": "fine", "priority": 1}));
    let t3 = a.ok(&al, "tasks.create", json!({"project": p, "title": "finished"}));
    a.ok(&al, "tasks.update", json!({"project": p, "id": t3["id"], "status": "done"}));
    let s = a.ok(&al, "tasks.stats", json!({"project": p, "days": 7}));
    assert_eq!((s["total"].clone(), s["open"].clone(), s["done"].clone(), s["overdue"].clone()), (json!(3), json!(2), json!(1), json!(1)));
    assert_eq!(s["by_status"]["todo"], 2);
    assert_eq!(s["by_status"]["done"], 1);
    assert_eq!((s["by_band"]["urgent"].clone(), s["by_band"]["low"].clone()), (json!(1), json!(1)));
    let days = s["completed_per_day"].as_array().unwrap();
    assert_eq!(days.len(), 7);
    assert_eq!(days.last().unwrap()["date"], today.as_str());
    assert_eq!(days.last().unwrap()["n"], 1);
    let _ = t1;
}

fn date_of_clock(a: &App) -> String {
    madar_plugins::util::date_of(a.core.now())
}

#[test]
fn focus_ranks_your_open_tasks_by_urgency_in_two_lists() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Day");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let today = date_of_clock(&a);
    let mk = |title: &str, prio: i64, due: Value| a.ok(&al, "tasks.create", json!({"project": p, "title": title, "priority": prio, "due": due, "assignee": "bob"}))["id"].clone();
    mk("low and undated", 0, Value::Null);
    mk("urgent but far", 9, json!("2099-01-01"));
    mk("due today", 3, json!(today));
    mk("a week late", 3, json!(madar_plugins::util::days_before(&today, 7)));
    for n in 0..8 {
        mk(&format!("filler {n}"), 1, Value::Null);
    }
    a.ok(&al, "tasks.create", json!({"project": p, "title": "not bob's", "priority": 10}));
    let f = a.ok(&bo, "tasks.focus", json!({}));
    let names = |k: &str| -> Vec<String> { f[k].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_string()).collect() };
    assert_eq!(names("start").len(), 5);
    assert_eq!(names("also").len(), 7);
    // 3*1.5 + 7*2 = 18.5 beats 9*1.5 = 13.5, which beats due today 3*1.5 + 3 = 7.5
    assert_eq!(&names("start")[..3], ["a week late", "urgent but far", "due today"]);
    assert!(!names("start").iter().chain(names("also").iter()).any(|t| t == "not bob's"));
    assert_eq!(f["open"], 12);
}

#[test]
fn a_rich_task_description_is_checked_and_its_references_become_links() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Rich");
    let page = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Spec"}))["id"].as_str().unwrap().to_string();
    assert_eq!(a.err(&al, "tasks.create", json!({"project": p, "title": "bad", "description": {"type": "paragraph"}})).category, Category::Invalid);
    let t = a.ok(&al, "tasks.create", json!({"project": p, "title": "Implement", "description": doc_with("per the", &[("pages.page", &page)])}));
    a.settle();
    let links = a.ok(&al, "refs.to", json!({"project": p, "kind": "pages.page", "id": page}));
    assert_eq!(links["links"][0]["from"]["id"], t["id"]);
    assert_eq!(links["links"][0]["title"], "Implement");
}

// ---- threads and the timeline (ADR 0024) ---------------------------------------------------------------------

#[test]
fn a_comment_thread_counts_its_replies_and_replies_do_not_nest() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Talk");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = a.task(&al, &p, "Discuss")["id"].as_str().unwrap().to_string();
    let root = a.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": "start"}))["id"].as_str().unwrap().to_string();
    let r1 = a.ok(&bo, "discussion.add", json!({"project": p, "task": t, "body": "reply one", "parent": root}))["id"].as_str().unwrap().to_string();
    a.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": doc_with("rich reply", &[]), "parent": root}));
    // a reply to a reply is refused
    assert_eq!(a.err(&al, "discussion.add", json!({"project": p, "task": t, "body": "deeper", "parent": r1})).reason.as_deref(), Some("discussion.bad_parent"));
    let roots = a.ok(&al, "discussion.list", json!({"project": p, "task": t, "roots": true}))["comments"].clone();
    assert_eq!(roots.as_array().unwrap().len(), 1);
    assert_eq!(roots[0]["reply_count"], 2);
    assert_eq!(roots[0]["participants"], json!(["bob", "alice"]));
    let thread = a.ok(&al, "discussion.list", json!({"project": p, "task": t, "parent": root}))["comments"].clone();
    assert_eq!(thread.as_array().unwrap().len(), 2);
    // removing a reply lowers the count; removing the root takes the replies with it
    a.ok(&bo, "discussion.remove", json!({"project": p, "id": r1}));
    assert_eq!(a.ok(&al, "discussion.list", json!({"project": p, "task": t, "roots": true}))["comments"][0]["reply_count"], 1);
    a.ok(&al, "discussion.remove", json!({"project": p, "id": root}));
    assert!(a.ok(&al, "discussion.list", json!({"project": p, "task": t}))["comments"].as_array().unwrap().is_empty());
    // a comment needs a task or a page, not both and not neither
    assert_eq!(a.err(&al, "discussion.add", json!({"project": p, "body": "x"})).category, Category::Invalid);
}

#[test]
fn pages_can_be_discussed_and_their_comments_go_with_them() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Docs");
    let pg = a.ok(&al, "knowledge.create", json!({"project": p, "title": "RFC"}))["id"].as_str().unwrap().to_string();
    a.ok(&al, "discussion.add", json!({"project": p, "page": pg, "body": "looks good"}));
    assert_eq!(a.ok(&al, "discussion.list", json!({"project": p, "page": pg}))["comments"].as_array().unwrap().len(), 1);
    // a page of another project cannot be commented on through this one
    let q = a.project(&al, "Elsewhere");
    assert_eq!(a.err(&al, "discussion.add", json!({"project": q, "page": pg, "body": "no"})).category, Category::NotFound);
    a.ok(&al, "knowledge.delete", json!({"project": p, "id": pg}));
    a.settle();
    let comments_left = a.core.call_as(&al, "export.project", json!({"project": p}), None).unwrap().output["comments"].as_array().unwrap().len();
    assert_eq!(comments_left, 0);
}

#[test]
fn the_timeline_merges_comments_and_history_newest_first_and_pages_through_them() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Feed");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = a.task(&al, &p, "Story");
    let tid = t["id"].as_str().unwrap().to_string();
    for n in 0..4 {
        a.clock.advance(1000);
        a.ok(&al, "discussion.add", json!({"project": p, "task": tid, "body": format!("note {n}")}));
    }
    a.clock.advance(1000);
    a.ok(&al, "tasks.update", json!({"project": p, "id": tid, "priority": 7}));
    a.settle();
    let target = json!({"type": "tasks.task", "id": tid});
    let first = a.ok(&al, "timeline.feed", json!({"project": p, "target": target, "limit": 3}));
    let kinds: Vec<&str> = first["items"].as_array().unwrap().iter().map(|x| x["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["tasks.updated", "comment", "comment"], "newest first, the owner sees history too");
    let (next, last) = (first["next"].clone(), first["items"][2]["at"].as_i64().unwrap());
    let rest = a.ok(&al, "timeline.feed", json!({"project": p, "target": target, "limit": 10, "before": next}));
    assert!(rest["items"].as_array().unwrap().iter().all(|x| x["at"].as_i64().unwrap() < last));
    assert!(rest["next"].is_null());
    // an editor who is not an owner sees the comments but not the history
    let for_bob = a.ok(&bo, "timeline.feed", json!({"project": p, "target": target}));
    assert!(for_bob["items"].as_array().unwrap().iter().all(|x| x["source"] == "discussion"));
    // a stranger asks and learns nothing
    assert_eq!(a.err(&who("mallory"), "timeline.feed", json!({"project": p, "target": target})).category, Category::NotFound);
}

// ---- Spaces (ADR 0049, 0083) ---------------------------------------------------------------------------------------

fn space_of(a: &App, who: &Identity, name: &str) -> String {
    a.ok(who, "spaces.create", json!({"name": name}))["id"].as_str().unwrap().to_string()
}

#[test]
fn everyone_has_a_personal_space_that_is_not_stored_and_cannot_be_shared() {
    let a = app();
    let al = who("alice");
    let l = a.ok(&al, "spaces.list", json!({}));
    assert_eq!(l["spaces"], json!([{"id": "default", "name": "My Space", "builtin": true, "role": "admin"}]));
    assert_eq!(a.err(&al, "spaces.members", json!({"space": "default"})).category, Category::NotFound);
    assert_eq!(a.err(&al, "spaces.share", json!({"space": "default", "subject": "bob", "role": "member"})).category, Category::NotFound);
    assert_eq!(a.err(&al, "spaces.rename", json!({"space": "default", "name": "Mine"})).category, Category::NotFound);
}

#[test]
fn a_project_in_a_space_takes_its_members_and_their_levels_from_it() {
    let a = app();
    let (al, bo, ca, da) = (who("alice"), who("bob"), who("carol"), who("dave"));
    let team = space_of(&a, &al, "Team");
    a.ok(&al, "spaces.share", json!({"space": team, "subject": "bob", "role": "member"}));
    a.ok(&al, "spaces.share", json!({"space": team, "subject": "carol", "role": "viewer"}));
    let p = a.ok(&bo, "projects.create", json!({"name": "Launch", "space": team}))["id"].as_str().unwrap().to_string();
    // the viewer reads and cannot write; the stranger does not know it exists; the admin who never touched it owns it
    a.ok(&ca, "projects.get", json!({"project": p}));
    assert_eq!(a.err(&ca, "tasks.create", json!({"project": p, "title": "x"})).category, Category::Denied);
    assert_eq!(a.err(&da, "projects.get", json!({"project": p})).category, Category::NotFound);
    a.ok(&bo, "tasks.create", json!({"project": p, "title": "write"}));
    assert_eq!(a.ok(&al, "projects.get", json!({"project": p}))["level"], "owner");
    // the list says where it is and at what level
    let l = a.ok(&ca, "projects.list", json!({}));
    assert_eq!(l["projects"][0]["space"], json!(team));
    assert_eq!(l["projects"][0]["level"], "viewer");
    let rows = a.ok(&al, "projects.members", json!({"project": p}))["members"].clone();
    let level_of = |s: &str| rows.as_array().unwrap().iter().find(|r| r["subject"] == s).map(|r| (r["level"].clone(), r["via"].clone()));
    assert_eq!(level_of("carol"), Some((json!("viewer"), json!("space"))));
    assert_eq!(level_of("alice"), Some((json!("owner"), json!("space"))));
    assert_eq!(level_of("bob"), Some((json!("owner"), json!("project"))), "the creator's own row is the owner's");
    // a Space member cannot be removed from one project, only from the Space
    assert_eq!(a.err(&al, "projects.unshare", json!({"project": p, "subject": "carol"})).category, Category::NotFound);
    // but a project can add someone beside the Space, and the larger level wins
    a.ok(&al, "projects.share", json!({"project": p, "subject": "carol", "level": "editor"}));
    a.ok(&ca, "tasks.create", json!({"project": p, "title": "now allowed"}));
    // leaving the Space takes the Space's part away
    a.ok(&al, "spaces.unshare", json!({"space": team, "subject": "bob"}));
    a.settle();
    a.ok(&bo, "projects.get", json!({"project": p})); // he created it, so his own row remains
    assert_eq!(a.ok(&bo, "projects.get", json!({"project": p}))["level"], "owner");
    assert_eq!(a.err(&da, "tasks.list", json!({"project": p})).category, Category::NotFound);
}

#[test]
fn only_a_member_may_start_a_project_in_a_space() {
    let a = app();
    let (al, ca, da) = (who("alice"), who("carol"), who("dave"));
    let team = space_of(&a, &al, "Team");
    a.ok(&al, "spaces.share", json!({"space": team, "subject": "carol", "role": "viewer"}));
    assert_eq!(a.err(&ca, "projects.create", json!({"name": "x", "space": team})).category, Category::NotFound, "a viewer cannot start one");
    assert_eq!(a.err(&da, "projects.create", json!({"name": "x", "space": team})).category, Category::NotFound, "a stranger cannot");
    assert_eq!(a.err(&al, "projects.create", json!({"name": "x", "space": "nope"})).category, Category::NotFound);
}

#[test]
fn moving_a_project_needs_admin_in_both_spaces_and_becoming_personal_needs_its_owner() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let (from, to) = (space_of(&a, &al, "From"), space_of(&a, &al, "To"));
    a.ok(&al, "spaces.share", json!({"space": from, "subject": "bob", "role": "member"}));
    let p = a.ok(&al, "projects.create", json!({"name": "Move me", "space": from}))["id"].as_str().unwrap().to_string();
    // a member of the Space is not enough to move it out
    let e = a.err(&bo, "projects.move", json!({"project": p, "space": "default"}));
    assert_eq!(e.category, Category::Denied, "{e}");
    // an admin of the source who is not in the target cannot send it there
    let stranger = space_of(&a, &bo, "Bob's");
    assert_eq!(a.err(&al, "projects.move", json!({"project": p, "space": stranger})).category, Category::NotFound);
    a.ok(&al, "projects.move", json!({"project": p, "space": to}));
    assert_eq!(a.ok(&al, "projects.get", json!({"project": p}))["space"], json!(to));
    assert_eq!(a.err(&bo, "projects.get", json!({"project": p})).category, Category::NotFound, "bob was in the old Space only");
    // personal: only the people on the project's own rows keep it
    a.ok(&al, "projects.move", json!({"project": p, "space": "default"}));
    assert_eq!(a.ok(&al, "projects.get", json!({"project": p}))["space"], "default");
}

#[test]
fn a_space_keeps_an_admin_and_is_deleted_only_when_empty() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let team = space_of(&a, &al, "Team");
    assert_eq!(a.err(&al, "spaces.leave", json!({"space": team})).reason.as_deref(), Some("spaces.last_admin"));
    assert_eq!(a.err(&al, "spaces.share", json!({"space": team, "subject": "alice", "role": "member"})).reason.as_deref(), Some("spaces.last_admin"));
    a.ok(&al, "spaces.share", json!({"space": team, "subject": "bob", "role": "admin"}));
    let p = a.ok(&al, "projects.create", json!({"name": "In it", "space": team}))["id"].as_str().unwrap().to_string();
    let e = a.err(&bo, "spaces.delete", json!({"space": team}));
    assert_eq!(e.reason.as_deref(), Some("spaces.not_empty"));
    assert!(e.message.contains("1 project"), "{}", e.message);
    a.ok(&al, "projects.move", json!({"project": p, "space": "default"}));
    a.ok(&bo, "spaces.delete", json!({"space": team}));
    assert_eq!(a.ok(&al, "spaces.list", json!({}))["spaces"].as_array().unwrap().len(), 1);
    assert_eq!(a.err(&al, "spaces.members", json!({"space": team})).category, Category::NotFound);
}

#[test]
fn deleting_a_space_with_cascade_deletes_its_projects_and_what_is_in_them() {
    let a = app();
    let (al, bo, ca) = (who("alice"), who("bob"), who("carol"));
    let team = space_of(&a, &al, "Team");
    a.ok(&al, "spaces.share", json!({"space": team, "subject": "bob", "role": "member"}));
    let p = a.ok(&bo, "projects.create", json!({"name": "Doomed", "space": team}))["id"].as_str().unwrap().to_string();
    a.task(&bo, &p, "a task");
    // a member may not delete the Space, with or without the cascade
    assert_eq!(a.err(&bo, "spaces.delete", json!({"space": team, "cascade": true})).category, Category::Denied);
    a.ok(&al, "spaces.delete", json!({"space": team, "cascade": true}));
    a.settle();
    assert_eq!(a.err(&bo, "projects.get", json!({"project": p})).category, Category::NotFound);
    assert!(a.ok(&bo, "projects.list", json!({}))["projects"].as_array().unwrap().is_empty());
    assert_eq!(a.err(&al, "spaces.members", json!({"space": team})).category, Category::NotFound);
    // another person's project in the personal Space is untouched
    let mine = a.project(&ca, "Mine");
    assert_eq!(a.ok(&ca, "projects.get", json!({"project": mine}))["name"], "Mine");
}

#[test]
fn the_number_of_spaces_a_person_may_start_is_a_setting_the_owner_can_change() {
    let clock = FixedClock::at(1_700_000_000_000);
    let p = profile_test(&[("@madar/spaces", json!({"max_per_person": 2}))]);
    let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock)), Arc::new(TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"));
    let a = App { core, clock: FixedClock::at(0) };
    let al = who("alice");
    space_of(&a, &al, "One");
    space_of(&a, &al, "Two");
    assert_eq!(a.err(&al, "spaces.create", json!({"name": "Three"})).reason.as_deref(), Some("spaces.too_many"));
    // and the setting is the owner's: it does not make the plugin the operator's
    assert_eq!(spaces::Spaces.manifest().class().class, PluginClass::Feature);
}

#[test]
fn a_space_admin_chooses_which_features_the_space_uses_and_the_core_refuses_the_rest() {
    let a = app();
    let (al, bo, da) = (who("alice"), who("bob"), who("dave"));
    let team = space_of(&a, &al, "Team");
    a.ok(&al, "spaces.share", json!({"space": team, "subject": "bob", "role": "member"}));
    let p = a.ok(&al, "projects.create", json!({"name": "Launch", "space": team}))["id"].as_str().unwrap().to_string();
    let t = a.task(&al, &p, "seed")["id"].as_str().unwrap().to_string();
    // never chosen: everything the instance allows is on
    let l = a.ok(&bo, "spaces.features", json!({"space": team}));
    assert!(l["features"].as_array().unwrap().iter().all(|f| f["enabled"] == true && f["allowed"] == true), "{l}");
    a.ok(&bo, "discussion.list", json!({"project": p, "task": t}));
    // only an admin may choose
    assert_eq!(a.err(&bo, "spaces.set_features", json!({"space": team, "features": ["@madar/tasks"]})).category, Category::Denied);
    let out = a.ok(&al, "spaces.set_features", json!({"space": team, "features": ["@madar/tasks"]}));
    let on: Vec<&str> = out["features"].as_array().unwrap().iter().filter(|f| f["enabled"] == true).map(|f| f["id"].as_str().unwrap()).collect();
    assert_eq!(on, ["@madar/tasks"]);
    // tasks still work for every member; comments and the project's pages are refused with the reason
    a.task(&bo, &p, "still here");
    for (op, input) in [("discussion.list", json!({"project": p, "task": t})), ("knowledge.list", json!({"project": p})), ("timeline.feed", json!({"project": p, "target": {"type": "tasks.task", "id": t}}))] {
        let e = a.err(&bo, op, input);
        assert_eq!(e.reason.as_deref(), Some("spaces.feature_off"), "{op}: {e}");
    }
    // someone outside the Space learns nothing from the switch: they get what they always got
    assert_eq!(a.err(&da, "knowledge.list", json!({"project": p})).category, Category::NotFound);
    // switching it back on restores it, and nothing was lost
    a.ok(&al, "spaces.set_features", json!({"space": team, "features": ["@madar/tasks", "@madar/pages"]}));
    a.ok(&bo, "knowledge.list", json!({"project": p}));
    assert_eq!(a.titles(&bo, &p, "todo").len(), 2);
    // the personal Space is not switchable: its projects keep everything
    let mine = a.project(&al, "Mine");
    a.ok(&al, "knowledge.list", json!({"project": mine}));
    // a made-up feature is refused
    assert_eq!(a.err(&al, "spaces.set_features", json!({"space": team, "features": ["@madar/nothing"]})).category, Category::Invalid);
}

#[test]
fn the_owner_decides_which_features_spaces_may_use_at_all() {
    let clock = FixedClock::at(1_700_000_000_000);
    let p = profile_test(&[("@madar/spaces", json!({"allowed_features": ["@madar/tasks", "@madar/pages"]}))]);
    let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock)), Arc::new(TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"));
    let a = App { core, clock: FixedClock::at(0) };
    let al = who("alice");
    let team = space_of(&a, &al, "Team");
    let p = a.ok(&al, "projects.create", json!({"name": "Launch", "space": team}))["id"].as_str().unwrap().to_string();
    let l = a.ok(&al, "spaces.features", json!({"space": team}));
    let state = |id: &str| l["features"].as_array().unwrap().iter().find(|f| f["id"] == id).map(|f| (f["allowed"].clone(), f["enabled"].clone())).unwrap();
    assert_eq!(state("@madar/tasks"), (json!(true), json!(true)));
    assert_eq!(state("@madar/discussion"), (json!(false), json!(false)), "not allowed, so not on, whatever the Space says");
    assert_eq!(a.err(&al, "discussion.list", json!({"project": p, "task": "x"})).reason.as_deref(), Some("spaces.feature_off"));
    assert_eq!(a.err(&al, "spaces.set_features", json!({"space": team, "features": ["@madar/discussion"]})).category, Category::Invalid);
}

#[test]
fn a_person_may_start_twenty_spaces_and_a_viewer_may_not_manage_one() {
    let a = app();
    let (al, ca) = (who("alice"), who("carol"));
    for n in 0..20 {
        space_of(&a, &al, &format!("S{n}"));
    }
    assert_eq!(a.err(&al, "spaces.create", json!({"name": "one too many"})).reason.as_deref(), Some("spaces.too_many"));
    let team = a.ok(&al, "spaces.list", json!({}))["spaces"][1]["id"].as_str().unwrap().to_string();
    a.ok(&al, "spaces.share", json!({"space": team, "subject": "carol", "role": "viewer"}));
    a.ok(&ca, "spaces.members", json!({"space": team}));
    for (op, input) in [("spaces.rename", json!({"space": team, "name": "x"})), ("spaces.share", json!({"space": team, "subject": "dave", "role": "member"})), ("spaces.delete", json!({"space": team}))] {
        assert_eq!(a.err(&ca, op, input).category, Category::Denied, "{op}");
    }
    a.ok(&ca, "spaces.leave", json!({"space": team}));
}

#[test]
fn your_own_pages_can_only_be_put_in_a_space_you_are_in() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let team = space_of(&a, &al, "Team");
    a.ok(&al, "pages.create", json!({"title": "In Team", "space": team}));
    assert_eq!(a.err(&bo, "pages.create", json!({"title": "Sneaky", "space": team})).category, Category::NotFound);
    let page = a.ok(&al, "pages.create", json!({"title": "Home"}));
    assert_eq!(a.err(&al, "pages.set_space", json!({"id": page["id"], "space": "made-up"})).category, Category::NotFound);
}

// ---- search, versions, recurrence, page history, files (ADR 0025) ---------------------------------------------------

fn rich(text: &str) -> Value {
    json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": text}]}]})
}

#[test]
fn search_finds_what_you_can_see_best_match_first() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Alpha");
    let secret = a.project(&bo, "Bob only");
    a.task(&al, &p, "Buy oat milk");
    a.ok(&al, "tasks.create", json!({"project": p, "title": "Errands", "description": rich("remember the MILK and eggs")}));
    a.task(&bo, &secret, "milk run for bob");
    a.ok(&al, "knowledge.create", json!({"project": p, "title": "Milk supplier notes", "body": rich("prices of milk")}));
    a.ok(&al, "pages.create", json!({"title": "Shopping", "body": rich("milk, bread")}));
    // the index of entities takes what was announced once the Events are delivered
    a.settle();
    let found = a.ok(&al, "search.query", json!({"q": "milk"}));
    let items = found["items"].as_array().unwrap();
    let titles: Vec<&str> = items.iter().map(|x| x["title"].as_str().unwrap()).collect();
    assert_eq!(items.len(), 4, "{titles:?}");
    assert!(!titles.contains(&"milk run for bob"), "never another person's project");
    assert_eq!(titles[0], "Milk supplier notes", "title hit plus body hits ranks first");
    assert!(items.iter().any(|x| x["kind"] == "page") && items.iter().any(|x| x["kind"] == "knowledge") && items.iter().any(|x| x["kind"] == "task"));
    let snippet = items.iter().find(|x| x["title"] == "Errands").unwrap()["snippet"].as_str().unwrap().to_lowercase();
    assert!(snippet.contains("milk"));
    // every word must match; kinds narrow it
    assert!(a.ok(&al, "search.query", json!({"q": "milk zebra"}))["items"].as_array().unwrap().is_empty());
    assert_eq!(a.ok(&al, "search.query", json!({"q": "milk", "kinds": ["page"]}))["items"].as_array().unwrap().len(), 1);
    // bob's private page is invisible to alice
    a.ok(&bo, "pages.create", json!({"title": "Bob diary", "body": rich("milk")}));
    a.settle();
    assert_eq!(a.ok(&al, "search.query", json!({"q": "milk"}))["items"].as_array().unwrap().len(), 4);
    assert_eq!(a.err(&al, "search.query", json!({"q": "m"})).category, Category::Invalid);
}

#[test]
fn a_page_keeps_pictures_of_itself_and_a_restore_can_be_undone() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Docs");
    let page = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": rich("one")}));
    let id = page["id"].as_str().unwrap().to_string();
    a.clock.advance(1000);
    a.ok(&al, "knowledge.update", json!({"project": p, "id": id, "body": rich("two")}));
    a.clock.advance(1000);
    a.ok(&al, "knowledge.update", json!({"project": p, "id": id, "body": rich("three")}));
    let v = a.ok(&al, "knowledge.versions", json!({"project": p, "id": id}));
    assert_eq!(v["versions"].as_array().unwrap().len(), 1, "one picture per editing spell");
    assert_eq!(v["versions"][0]["text"], "one");
    a.clock.advance(11 * 60 * 1000);
    a.ok(&al, "knowledge.update", json!({"project": p, "id": id, "body": rich("four")}));
    let v = a.ok(&al, "knowledge.versions", json!({"project": p, "id": id}));
    let list = v["versions"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["text"], "three", "newest first");
    let vid = list[1]["id"].as_str().unwrap().to_string();
    assert_eq!(a.ok(&al, "knowledge.version", json!({"project": p, "id": id, "version": vid}))["body"], rich("one"));
    a.clock.advance(1000);
    let back = a.ok(&al, "knowledge.restore", json!({"project": p, "id": id, "version": vid}));
    assert_eq!(back["body"], rich("one"));
    let v = a.ok(&al, "knowledge.versions", json!({"project": p, "id": id}));
    assert_eq!(v["versions"][0]["text"], "four", "the page as it was before the restore is kept");
    // a viewer reads versions but cannot restore; a stranger sees nothing
    a.ok(&al, "projects.share", json!({"project": p, "subject": "vera", "level": "viewer"}));
    let vera = viewer("vera");
    assert_eq!(a.ok(&vera, "knowledge.versions", json!({"project": p, "id": id}))["versions"].as_array().unwrap().len(), 3);
    assert_eq!(a.err(&vera, "knowledge.restore", json!({"project": p, "id": id, "version": vid})).category, Category::Denied);
    assert_eq!(a.err(&who("mallory"), "knowledge.versions", json!({"project": p, "id": id})).category, Category::NotFound);
    // personal pages keep versions too, and deleting the page deletes them
    let n = a.ok(&al, "pages.create", json!({"title": "N", "body": rich("a")}));
    a.ok(&al, "pages.update", json!({"id": n["id"], "body": rich("b")}));
    assert_eq!(a.ok(&al, "pages.versions", json!({"id": n["id"]}))["versions"].as_array().unwrap().len(), 1);
    a.ok(&al, "knowledge.delete", json!({"project": p, "id": id}));
    assert_eq!(a.err(&al, "knowledge.versions", json!({"project": p, "id": id})).category, Category::NotFound);
}

#[test]
fn the_history_records_page_changes_but_autosave_is_one_entry() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Docs");
    let page = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan"}));
    let id = page["id"].as_str().unwrap().to_string();
    for n in 0..5 {
        a.clock.advance(2000);
        a.ok(&al, "knowledge.update", json!({"project": p, "id": id, "body": rich(&format!("v{n}"))}));
    }
    a.ok(&al, "pages.create", json!({"title": "Private"}));
    a.settle();
    let h = a.ok(&al, "audit.list", json!({"project": p}));
    let kinds: Vec<&str> = h["entries"].as_array().unwrap().iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds.iter().filter(|k| **k == "pages.updated").count(), 1, "{kinds:?}");
    assert!(kinds.contains(&"pages.created"));
    assert_eq!(kinds.iter().filter(|k| **k == "pages.created").count(), 1, "a private page is never recorded: {kinds:?}");
}

#[test]
fn a_repeating_task_leaves_the_next_one_when_it_is_finished_and_only_once() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Home");
    let pr = a.ok(&al, "projects.get", json!({"project": p}));
    let (first, last) = (pr["statuses"][0]["id"].as_str().unwrap().to_string(), pr["statuses"][2]["id"].as_str().unwrap().to_string());
    let t = a.ok(&al, "tasks.create", json!({"project": p, "title": "Water plants", "due": "2023-11-20", "priority": 4,
        "repeat": {"every": 1, "unit": "week"}, "labels": []}));
    assert_eq!(t["repeat"]["unit"], "week");
    let id = t["id"].as_str().unwrap().to_string();
    a.ok(&al, "tasks.move", json!({"project": p, "id": id, "status": last}));
    let open = a.ok(&al, "tasks.list", json!({"project": p, "status": first}))["tasks"].clone();
    assert_eq!(open.as_array().unwrap().len(), 1);
    assert_eq!(open[0]["title"], "Water plants");
    assert_eq!(open[0]["due"], "2023-11-27", "a week after the old due date, which is still ahead");
    assert_eq!(open[0]["priority"], 4);
    assert_eq!(open[0]["repeat"]["every"], 1);
    // finishing it again (move out and back) does not make a second copy
    a.ok(&al, "tasks.move", json!({"project": p, "id": id, "status": first}));
    a.ok(&al, "tasks.update", json!({"project": p, "id": id, "status": last}));
    assert_eq!(a.ok(&al, "tasks.list", json!({"project": p, "status": first}))["tasks"].as_array().unwrap().len(), 1, "only the one copy, finishing again made no second");
    // the new one repeats too, and a monthly step lands on the month's last day when needed
    let nid = open[0]["id"].as_str().unwrap().to_string();
    a.ok(&al, "tasks.update", json!({"project": p, "id": nid, "due": "2023-01-31", "repeat": {"every": 1, "unit": "month"}}));
    a.ok(&al, "tasks.update", json!({"project": p, "id": nid, "status": last}));
    let dues: Vec<String> = a.ok(&al, "tasks.list", json!({"project": p, "status": first}))["tasks"].as_array().unwrap().iter().filter_map(|t| t["due"].as_str().map(String::from)).collect();
    assert!(dues.contains(&"2023-12-14".to_string()) || dues.iter().any(|d| d.starts_with("2023-12")), "{dues:?}");
    // a bad repeat is refused
    assert!(a.call(&al, "tasks.create", json!({"project": p, "title": "x", "repeat": {"every": 0, "unit": "day"}})).is_err());
    assert!(a.call(&al, "tasks.create", json!({"project": p, "title": "x", "repeat": {"every": 2, "unit": "year"}})).is_err());
}

#[test]
fn intervals_step_over_short_months() {
    assert_eq!(add_interval_for_test("2024-01-31", 1, "month"), "2024-02-29");
    assert_eq!(add_interval_for_test("2023-12-15", 2, "month"), "2024-02-15");
    assert_eq!(add_interval_for_test("2023-12-30", 1, "day"), "2023-12-31");
    assert_eq!(add_interval_for_test("2023-12-30", 2, "week"), "2024-01-13");
}
fn add_interval_for_test(d: &str, n: i64, u: &str) -> String {
    madar_plugins::add_interval(d, n, u)
}

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

#[test]
fn files_are_sniffed_limited_and_only_shown_to_who_may_see_them() {
    let a = app();
    let (al, bo, vera) = (who("alice"), who("bob"), viewer("vera"));
    let p = a.project(&al, "Shots");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    a.ok(&al, "projects.share", json!({"project": p, "subject": "vera", "level": "viewer"}));
    let up = a.ok(&bo, "files.upload", json!({"name": "../../etc/shot.png", "data": PNG, "project": p}));
    assert_eq!(up["type"], "image/png");
    assert_eq!(up["name"], "shot.png", "a path in the name is dropped");
    let id = up["id"].as_str().unwrap().to_string();
    assert_eq!(up["url"], format!("/files/{id}"));
    assert_eq!(a.ok(&al, "files.download", json!({"id": id}))["data"], PNG, "members read it");
    assert_eq!(a.ok(&vera, "files.download", json!({"id": id}))["type"], "image/png");
    assert_eq!(a.err(&who("mallory"), "files.download", json!({"id": id})).category, Category::NotFound);
    // a viewer cannot add to the project; the declared name cannot change what a file is
    assert_eq!(a.err(&vera, "files.upload", json!({"name": "x.png", "data": PNG, "project": p})).category, Category::Denied);
    use base64::{engine::general_purpose::STANDARD, Engine};
    let script = STANDARD.encode(b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>");
    let svg = a.ok(&al, "files.upload", json!({"name": "evil.png", "data": script}));
    assert_eq!(svg["type"], "text/plain", "markup is never served as an image");
    let bin = STANDARD.encode([0u8, 1, 2, 3, 255]);
    assert_eq!(a.err(&al, "files.upload", json!({"name": "a.bin", "data": bin})).reason.as_deref(), Some("files.bad_type"));
    let big = STANDARD.encode(vec![b'a'; 4 * 1024 * 1024 + 1]);
    assert_eq!(a.err(&al, "files.upload", json!({"name": "big.txt", "data": big})).reason.as_deref(), Some("files.too_big"));
    assert_eq!(a.err(&al, "files.upload", json!({"name": "x", "data": "***"})).category, Category::Invalid);
    // a personal file is its uploader's alone
    let mine = a.ok(&al, "files.upload", json!({"name": "me.png", "data": PNG}));
    assert_eq!(a.err(&bo, "files.download", json!({"id": mine["id"]})).category, Category::NotFound);
    // only the uploader or a project owner removes it
    assert_eq!(a.err(&vera, "files.remove", json!({"id": id})).category, Category::NotFound);
    a.ok(&al, "files.remove", json!({"id": id}));
    assert_eq!(a.err(&al, "files.download", json!({"id": id})).category, Category::NotFound);
}

#[test]
fn search_and_files_can_be_switched_off_without_touching_the_rest() {
    let mut p = profile_test(&[]);
    p.enabled.retain(|e| e != "@madar/search" && e != "@madar/files" && e != "@madar/files-db" && e != "@madar/shares");
    p.grants.remove("search");
    p.grants.remove("files");
    let dist = distribution_with(p, vec![Arc::new(TestClock(FixedClock::at(1_700_000_000_000))), Arc::new(TestIds)]);
    let core = Core::start(&dist).unwrap_or_else(|p| panic!("{p:#?}"));
    let al = who("alice");
    let t = core.call_as(&al, "projects.create", json!({"name": "P"}), None).unwrap().output;
    core.call_as(&al, "tasks.create", json!({"project": t["id"], "title": "still works"}), None).unwrap();
    assert!(core.call_as(&al, "search.query", json!({"q": "still"}), None).is_err());
}

fn image_doc(urls: &[&str]) -> Value {
    let mut c: Vec<Value> = vec![json!({"type": "paragraph"})];
    for u in urls {
        c.push(json!({"type": "image", "attrs": {"src": u, "alt": ""}}));
    }
    json!({"type": "doc", "content": c})
}

#[test]
fn a_page_style_has_colours_and_a_background_image_that_stay_alive_while_the_page_lives() {
    let a = app();
    let al = who("alice");
    let pg = a.ok(&al, "pages.create", json!({"title": "Styled"}))["id"].as_str().unwrap().to_string();
    let file = a.ok(&al, "files.upload", json!({"name": "bg.png", "data": PNG}))["id"].as_str().unwrap().to_string();
    let good = json!({"line_height": 190, "block_gap": 0, "text_color": "#243a6b", "pattern": "ruled", "pattern_color": "#9db7d6", "margin_line": "#d9534f", "block_rule": "dashed", "band_shadow": true, "flavor": "terminal", "font": "serif", "page_color": "#fdf6e3", "page_opacity": 85, "bg_color": "#1a2b3c", "bg_image": format!("/files/{file}"), "bg_fit": "tile", "bg_tile": 200, "bg_attach": "fixed", "bg_dim": 30});
    let saved = a.ok(&al, "pages.update", json!({"id": pg, "settings": good}));
    assert_eq!(saved["settings"]["bg_fit"], "tile");
    a.settle();
    for bad in [json!({"page_color": "red"}), json!({"page_color": "#12345"}), json!({"page_opacity": 101}), json!({"line_height": 50}), json!({"block_gap": 400}), json!({"pattern": "lines"}), json!({"block_rule": "double"}), json!({"flavor": "neon"}), json!({"band_shadow": "yes"}), json!({"text_color": "#12"}), json!({"bg_dim": 90}), json!({"bg_fit": "stretch"}), json!({"bg_scale": 5}),
        json!({"bg_image": "javascript:alert(1)"}), json!({"bg_image": "http://example.com/a.png"}), json!({"bg_image": "https://x.com/a.png\") ;"}), json!({"bg_image": "/files/../etc"}), json!({"colour": "#ffffff"})] {
        assert_eq!(a.err(&al, "pages.update", json!({"id": pg, "settings": bad.clone()})).category, Category::Invalid, "{bad}");
    }
    // a look is kept by name and mode; the colours are worked out where it is shown
    assert_eq!(a.ok(&al, "pages.update", json!({"id": pg, "settings": {"preset": "paper", "preset_mode": "dark", "line_height": 150}}))["settings"]["preset"], "paper");
    for bad in [json!({"preset": "Paper!"}), json!({"preset": ""}), json!({"preset_mode": "auto"}), json!({"preset_mode": "blue"})] {
        assert_eq!(a.err(&al, "pages.update", json!({"id": pg, "settings": bad.clone()})).category, Category::Invalid, "{bad}");
    }
    // a picture on the sheet is kept alive like the backdrop's, and its corner, size and copy are checked
    let sheet = a.ok(&al, "files.upload", json!({"name": "leaf.png", "data": PNG}))["id"].as_str().unwrap().to_string();
    a.ok(&al, "pages.update", json!({"id": pg, "settings": {"sheet_image": format!("/files/{sheet}"), "sheet_corner": "bottom-left", "sheet_size": 240, "sheet_mirror": true, "sheet_art": "autumn"}}));
    for bad in [json!({"sheet_corner": "middle"}), json!({"sheet_size": 10}), json!({"sheet_mirror": "yes"}), json!({"sheet_image": "javascript:alert(1)"}), json!({"sheet_art": "snow"})] {
        assert_eq!(a.err(&al, "pages.update", json!({"id": pg, "settings": bad.clone()})).category, Category::Invalid, "{bad}");
    }
    a.settle();
    a.ok(&al, "files.info", json!({"id": sheet}));
    a.ok(&al, "pages.update", json!({"id": pg, "settings": {"bg_image": "https://example.com/a.png"}}));
    a.ok(&al, "pages.update", json!({"id": pg, "settings": {"bg_image": format!("/files/{file}")}}));
    a.settle();
    // the picture is the page's: the page that shows it keeps it, and deleting the page takes it along
    a.ok(&al, "pages.delete", json!({"id": pg}));
    a.settle();
    assert_eq!(a.err(&al, "files.info", json!({"id": file})).category, Category::NotFound, "only that page showed it");
}

#[test]
fn deleting_a_page_deletes_the_files_only_it_showed() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let p = a.project(&al, "Shots");
    let q = a.project(&al, "Other");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let up = |who: &Identity, project: Option<&str>| {
        let mut i = json!({"name": "s.png", "data": PNG});
        if let Some(pr) = project { i["project"] = json!(pr); }
        a.ok(who, "files.upload", i)["id"].as_str().unwrap().to_string()
    };
    let (only, shared, elsewhere, stray) = (up(&bo, Some(&p)), up(&bo, Some(&p)), up(&al, Some(&q)), up(&bo, Some(&p)));
    let (u_only, u_shared, u_else) = (format!("/files/{only}"), format!("/files/{shared}"), format!("/files/{elsewhere}"));
    let one = a.ok(&bo, "knowledge.create", json!({"project": p, "title": "One", "body": image_doc(&[&u_only, &u_shared, &u_else, "https://example.com/x.png"])}))["id"].as_str().unwrap().to_string();
    let two = a.ok(&bo, "knowledge.create", json!({"project": p, "title": "Two", "body": image_doc(&[&u_shared])}))["id"].as_str().unwrap().to_string();
    a.settle();
    // editing the picture out does not delete it: an undo or a restored version can bring it back
    a.ok(&bo, "knowledge.update", json!({"project": p, "id": two, "body": image_doc(&[])}));
    a.settle();
    assert!(a.ok(&bo, "files.info", json!({"id": shared}))["id"].is_string());
    a.ok(&bo, "knowledge.update", json!({"project": p, "id": two, "body": image_doc(&[&u_shared])}));
    a.settle();
    a.ok(&bo, "knowledge.delete", json!({"project": p, "id": one}));
    a.settle();
    assert_eq!(a.err(&bo, "files.info", json!({"id": only})).category, Category::NotFound, "only that page showed it");
    assert!(a.ok(&bo, "files.info", json!({"id": shared}))["id"].is_string(), "another page still shows it");
    assert!(a.ok(&al, "files.info", json!({"id": elsewhere}))["id"].is_string(), "a file from another project is never touched");
    assert!(a.ok(&bo, "files.info", json!({"id": stray}))["id"].is_string());
    a.ok(&bo, "knowledge.delete", json!({"project": p, "id": two}));
    a.settle();
    assert_eq!(a.err(&bo, "files.download", json!({"id": shared})).category, Category::NotFound, "the last page that showed it is gone");
    // the bytes went too, not only the record
    assert_eq!(a.err(&al, "files.info", json!({"id": shared})).category, Category::NotFound);
}

#[test]
fn deleting_a_note_deletes_its_files_and_the_sweep_removes_strays() {
    let a = app();
    let al = who("alice");
    let f = a.ok(&al, "files.upload", json!({"name": "n.png", "data": PNG}))["id"].as_str().unwrap().to_string();
    let n = a.ok(&al, "pages.create", json!({"title": "Diary", "body": image_doc(&[&format!("/files/{f}")])}))["id"].as_str().unwrap().to_string();
    let stray = a.ok(&al, "files.upload", json!({"name": "s.png", "data": PNG}))["id"].as_str().unwrap().to_string();
    a.settle();
    a.ok(&al, "pages.delete", json!({"id": n}));
    a.settle();
    assert_eq!(a.err(&al, "files.info", json!({"id": f})).category, Category::NotFound);
    // a stray is young: kept; after a day it goes
    assert_eq!(a.ok(&al, "files.sweep", json!({}))["removed"], 0);
    a.clock.advance(2 * 86_400_000);
    assert_eq!(a.ok(&al, "files.sweep", json!({}))["removed"], 1);
    assert_eq!(a.err(&al, "files.info", json!({"id": stray})).category, Category::NotFound);
}

#[test]
fn deleting_a_project_deletes_its_uploads() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Gone");
    let f = a.ok(&al, "files.upload", json!({"name": "g.png", "data": PNG, "project": p}))["id"].as_str().unwrap().to_string();
    let mine = a.ok(&al, "files.upload", json!({"name": "m.png", "data": PNG}))["id"].as_str().unwrap().to_string();
    a.ok(&al, "projects.delete", json!({"project": p}));
    a.settle();
    assert_eq!(a.err(&al, "files.info", json!({"id": f})).category, Category::NotFound);
    assert!(a.ok(&al, "files.info", json!({"id": mine}))["id"].is_string());
}

#[test]
fn a_person_changes_the_look_with_checked_overrides_and_only_they_are_told() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let schema = a.ok(&al, "appearance.schema", json!({}));
    assert_eq!(schema["version"], "theme/1");
    let keys: Vec<&str> = schema["items"].as_array().unwrap().iter().map(|i| i["key"].as_str().unwrap()).collect();
    for k in ["accent", "r", "rcard", "rbtn", "rchip", "material", "sig.r_tint", "texture"] {
        assert!(keys.contains(&k), "{k} is a token: {keys:?}");
    }
    assert_eq!(a.ok(&al, "appearance.get", json!({}))["overrides"], json!({}));
    let (ca, cb) = (a.core.pulse_now().unwrap(), a.core.pulse_now().unwrap());
    let saved = a.ok(&al, "appearance.save", json!({"overrides": {"r": 5, "rbtn": 5, "rcard": "auto", "dark:accent": "#D9D9D9", "sig.r_tint": true}}));
    assert_eq!(saved["overrides"]["dark:accent"], "#d9d9d9", "colours are stored in lower case");
    assert_eq!(a.ok(&al, "appearance.get", json!({}))["overrides"]["r"], 5);
    assert_eq!(a.ok(&bo, "appearance.get", json!({}))["overrides"], json!({}), "only your own");
    assert_eq!(a.core.pulse(&al, Some(&ca), 10).unwrap().events.len(), 1);
    assert!(a.core.pulse(&bo, Some(&cb), 10).unwrap().events.is_empty());
    // a bad value changes nothing
    for bad in [json!({"r": 99}), json!({"dark:accent": "red"}), json!({"nope": 1}), json!({"font": "Comic Sans"})] {
        assert_eq!(a.err(&al, "appearance.save", json!({"overrides": bad.clone()})).category, Category::Invalid, "{bad}");
    }
    assert_eq!(a.ok(&al, "appearance.get", json!({}))["overrides"]["r"], 5);
    // saving replaces; reset returns to the preset
    a.ok(&al, "appearance.save", json!({"overrides": {"gap": 4}}));
    assert_eq!(a.ok(&al, "appearance.get", json!({}))["overrides"], json!({"gap": 4}));
    a.ok(&al, "appearance.reset", json!({}));
    assert_eq!(a.ok(&al, "appearance.get", json!({}))["overrides"], json!({}));
}

/// The look options of this app are all under a box the owner can tick: the real ones, not a stand-in's.
#[test]
fn the_owners_lock_holds_every_look_option_of_the_app() {
    let locked = |parts: &[&str]| {
        let p = profile_test(&[("@nuah/appearance", json!({"locked": parts}))]);
        let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(FixedClock::at(1_700_000_000_000))), Arc::new(TestIds)])).unwrap_or_else(|p| panic!("{p:#?}"));
        move |op: &str, input: Value| core.call_as(&who("alice"), op, input, None).map(|r| r.output)
    };
    let refused = |e: Result<Value>, key: &str| assert_eq!(e.expect_err(key).reason.as_deref(), Some("appearance.locked"), "{key}");

    let colour = locked(&["colour"]);
    for key in ["sig.r_tint", "sig.r_harmony"] {
        refused(colour("appearance.save", json!({"overrides": {key: true}})), key);
    }

    let all = locked(&["theme", "colour", "shape", "depth", "space", "type", "texture", "look"]);
    let items = all("appearance.schema", json!({})).unwrap()["items"].as_array().unwrap().clone();
    let mut free: Vec<&str> = items.iter().filter(|i| i["locked"] != true).map(|i| i["key"].as_str().unwrap()).collect();
    free.sort_unstable();
    assert_eq!(free, ["contrast", "fs", "motion"]);
    for i in items.iter().filter(|i| i["locked"] == true) {
        let value = match i["type"].as_str().unwrap() {
            "color" => json!("#112233"),
            "bool" => json!(true),
            "choice" => i["choices"][0].clone(),
            "number" | "number_or_auto" => i["min"].clone(),
            _ => json!("made-up-file-id"),
        };
        let key = i["key"].as_str().unwrap();
        let key = if i["per_scheme"] == true { format!("light:{key}") } else { key.to_string() };
        refused(all("appearance.save", json!({"overrides": {key.clone(): value}})), &key);
    }
}

#[test]
fn projects_get_a_latin_key_even_from_an_arabic_name_and_keys_stay_unique() {
    let a = app();
    let al = who("alice");
    let one = a.ok(&al, "projects.create", json!({"name": "madar"}));
    assert_eq!(one["key"], "MDR");
    let two = a.ok(&al, "projects.create", json!({"name": "مدار"}));
    assert_eq!(two["key"], "MDR2", "a clash adds a number, and the Arabic name still gives Latin letters");
    let three = a.ok(&al, "projects.create", json!({"name": "خطة الإطلاق"}));
    assert_eq!(three["key"], "KA");
    assert!(three["key"].as_str().unwrap().is_ascii());
    // a chosen key must be well formed and free
    assert_eq!(a.ok(&al, "projects.create", json!({"name": "x", "key": "OPS"}))["key"], "OPS");
    assert_eq!(a.err(&al, "projects.create", json!({"name": "y", "key": "OPS"})).category, Category::Conflict);
    for bad in ["o", "ops", "1AB", "TOOLONGKEY", "مدار"] {
        assert_eq!(a.err(&al, "projects.create", json!({"name": "z", "key": bad})).category, Category::Invalid, "{bad}");
    }
    // renaming does not change the key; editing the key does, and cannot take another project's
    let id = one["id"].as_str().unwrap();
    assert_eq!(a.ok(&al, "projects.update", json!({"project": id, "name": "Orbit"}))["key"], "MDR");
    assert_eq!(a.ok(&al, "projects.update", json!({"project": id, "key": "ORB"}))["key"], "ORB");
    assert!(a.call(&al, "projects.update", json!({"project": id, "key": "OPS"})).is_err());
    assert_eq!(a.ok(&al, "projects.get", json!({"project": id}))["key"], "ORB");
}

#[test]
fn tasks_and_pages_are_numbered_per_project_and_numbers_are_never_reused() {
    let a = app();
    let al = who("alice");
    let (p, q) = (a.project(&al, "alpha"), a.project(&al, "beta"));
    let t1 = a.task(&al, &p, "one");
    let t2 = a.task(&al, &p, "two");
    let q1 = a.task(&al, &q, "other project");
    assert_eq!((t1["number"].clone(), t2["number"].clone(), q1["number"].clone()), (json!(1), json!(2), json!(1)));
    let sub = a.ok(&al, "tasks.create", json!({"project": p, "title": "a subtask", "parent": t1["id"]}));
    assert_eq!(sub["number"], 3, "subtasks count too");
    // deleting the last one does not hand its number out again
    a.ok(&al, "tasks.remove", json!({"project": p, "id": sub["id"]}));
    assert_eq!(a.task(&al, &p, "three")["number"], 4);
    assert_eq!(a.ok(&al, "tasks.get", json!({"project": p, "id": t2["id"]}))["number"], 2);
    // a repeat leaves a new number too
    let r = a.ok(&al, "tasks.create", json!({"project": p, "title": "weekly", "due": "2023-01-01", "repeat": {"every": 1, "unit": "week"}}));
    a.ok(&al, "tasks.move", json!({"project": p, "id": r["id"], "status": "done"}));
    let numbers: Vec<i64> = a.ok(&al, "tasks.list", json!({"project": p, "limit": 100}))["tasks"].as_array().unwrap().iter().map(|t| t["number"].as_i64().unwrap()).collect();
    let mut sorted = numbers.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(numbers.len(), 5, "the repeat left its next task: {numbers:?}");
    assert_eq!(sorted.len(), numbers.len(), "no number is used twice: {numbers:?}");
    // pages: numbered inside a project, none for personal pages
    let pg = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan"}));
    let pg2 = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Notes"}));
    assert_eq!((pg["number"].clone(), pg2["number"].clone()), (json!(1), json!(2)));
    assert!(a.ok(&al, "pages.create", json!({"title": "mine"}))["number"].is_null());
}

#[test]
fn a_page_remembers_how_it_is_shown_and_refuses_anything_else() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "docs");
    let pg = a.ok(&al, "knowledge.create", json!({"project": p, "title": "Guide"}));
    assert_eq!(pg["settings"], json!({}));
    let id = pg["id"].as_str().unwrap();
    let out = a.ok(&al, "knowledge.update", json!({"project": p, "id": id, "settings": {"font": "serif", "size": 18, "width": "wide"}}));
    assert_eq!(out["settings"], json!({"font": "serif", "size": 18, "width": "wide"}));
    assert_eq!(a.ok(&al, "knowledge.get", json!({"project": p, "id": id}))["settings"]["size"], 18);
    // a font is a family id of a font plugin, with the features the page switches (ADR 0090)
    let fam = a.ok(&al, "knowledge.update", json!({"project": p, "id": id, "settings": {"font": "eb-garamond", "font_features": {"liga": false, "ss01": true}}}));
    assert_eq!(fam["settings"], json!({"font": "eb-garamond", "font_features": {"liga": false, "ss01": true}}));
    for bad in [json!({"font": "Comic Sans"}), json!({"font": "../x"}), json!({"font": ""}), json!({"font_features": {"liga": 1}}), json!({"font_features": {"ligature": true}}), json!({"font_features": []}), json!({"size": 99}), json!({"width": "huge"}), json!({"colour": "red"}), json!("x")] {
        assert_eq!(a.err(&al, "knowledge.update", json!({"project": p, "id": id, "settings": bad.clone()})).category, Category::Invalid, "{bad}");
    }
    // a page may have no title yet: the Face shows "Untitled", and no stand-in word is stored
    let blank = a.ok(&al, "knowledge.create", json!({"project": p, "title": ""}));
    assert_eq!(blank["title"], "");
    assert_eq!(a.ok(&al, "knowledge.update", json!({"project": p, "id": blank["id"], "title": "   "}))["title"], "");
    assert_eq!(a.err(&al, "knowledge.update", json!({"project": p, "id": blank["id"], "title": "x".repeat(201)})).category, Category::Invalid);
    // personal pages keep settings too
    let n = a.ok(&al, "pages.create", json!({"title": "mine"}));
    assert_eq!(a.ok(&al, "pages.update", json!({"id": n["id"], "settings": {"font": "mono"}}))["settings"]["font"], "mono");
}

#[test]
fn a_postgres_url_selects_the_postgres_adapter_and_a_path_selects_sqlite() {
    let pg = profile_server("postgres://u:p@db/madar", json!([]));
    assert!(pg.enabled.iter().any(|e| e == "@nuah/db-postgres") && !pg.enabled.iter().any(|e| e == "@nuah/db-sqlite"));
    assert_eq!(pg.settings["@nuah/db-postgres"], json!({"url": "postgres://u:p@db/madar"}));
    let lite = profile_server("/data/madar.db", json!([]));
    assert!(lite.enabled.iter().any(|e| e == "@nuah/db-sqlite") && !lite.enabled.iter().any(|e| e == "@nuah/db-postgres"));
    assert_eq!(lite.settings["@nuah/db-sqlite"], json!({"path": "/data/madar.db"}));
    assert!(catalog().0.iter().any(|p| p.manifest().id == "@nuah/db-postgres"));
}

#[test]
fn a_saved_page_style_is_yours_and_keeps_its_background_image() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let file = a.ok(&al, "files.upload", json!({"name": "bg.png", "data": PNG}))["id"].as_str().unwrap().to_string();
    let settings = json!({"page_color": "#fbf6e6", "bg_art": "leaves", "bg_image": format!("/files/{file}"), "preset": "paper"});
    let saved = a.ok(&al, "pages.style_save", json!({"name": "Mine", "settings": settings}));
    let id = saved["id"].as_str().unwrap().to_string();
    a.settle();
    assert_eq!(a.ok(&al, "pages.styles", json!({}))["styles"].as_array().unwrap().len(), 1);
    assert_eq!(a.ok(&bo, "pages.styles", json!({}))["styles"].as_array().unwrap().len(), 0, "a style is its owner's");
    assert_eq!(a.err(&bo, "pages.style_delete", json!({"id": id})).category, Category::NotFound);
    // renaming keeps the picture alive; a bad name or setting is refused
    a.ok(&al, "pages.style_save", json!({"id": id, "name": "Mine 2", "settings": settings}));
    assert_eq!(a.err(&al, "pages.style_save", json!({"name": "", "settings": {}})).category, Category::Invalid);
    assert_eq!(a.err(&al, "pages.style_save", json!({"name": "x", "settings": {"bg_art": "stars"}})).category, Category::Invalid);
    a.settle();
    a.ok(&al, "files.info", json!({"id": file}));
    // deleting the style takes the picture with it (nothing else shows it)
    a.ok(&al, "pages.style_delete", json!({"id": id}));
    a.settle();
    assert_eq!(a.err(&al, "files.info", json!({"id": file})).category, Category::NotFound);
}

#[test]
fn a_page_can_be_tagged_and_found_by_its_tags() {
    let a = app();
    let al = who("alice");
    let p1 = a.ok(&al, "pages.create", json!({"title": "Plan"}));
    let p2 = a.ok(&al, "pages.create", json!({"title": "Other"}));
    assert_eq!(p1["tags"], json!([]), "a page starts with none");
    let t = a.ok(&al, "pages.update", json!({"id": p1["id"], "tags": [" Work ", "work", "urgent"]}));
    assert_eq!(t["tags"], json!(["Work", "urgent"]), "trimmed, and no two alike when case is ignored");
    a.ok(&al, "pages.update", json!({"id": p2["id"], "tags": ["work"]}));
    let names = |v: Value| v["pages"].as_array().unwrap().iter().map(|p| p["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(names(a.ok(&al, "pages.search", json!({"q": "#WORK"}))).len(), 2, "#tag finds by tag, ignoring case");
    assert_eq!(names(a.ok(&al, "pages.search", json!({"q": "#urg"}))).len(), 0, "#tag is the whole tag");
    assert_eq!(names(a.ok(&al, "pages.search", json!({"q": "urg"}))), ["Plan"], "plain text also finds a tag");
    let all = a.ok(&al, "pages.tags", json!({}));
    assert_eq!(all["tags"][0], json!({"tag": "Work", "pages": 2}), "most used first");
    assert_eq!(a.err(&al, "pages.update", json!({"id": p1["id"], "tags": [""]})).category, Category::Invalid);
    assert_eq!(a.err(&al, "pages.update", json!({"id": p1["id"], "tags": (0..21).map(|n| format!("t{n}")).collect::<Vec<_>>()})).category, Category::Invalid);
}

#[test]
fn searching_for_a_hash_finds_the_pages_with_that_tag() {
    let a = app();
    let al = who("alice");
    let p1 = a.ok(&al, "pages.create", json!({"title": "Plan"}));
    let p2 = a.ok(&al, "pages.create", json!({"title": "Other"}));
    a.ok(&al, "pages.update", json!({"id": p1["id"], "tags": ["Work"]}));
    a.ok(&al, "pages.update", json!({"id": p2["id"], "tags": ["home"]}));
    a.settle();
    let hits = a.ok(&al, "search.query", json!({"q": "#work"}));
    let titles: Vec<&str> = hits["items"].as_array().unwrap().iter().map(|x| x["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Plan"], "the tag, ignoring case, and only that tag");
    assert_eq!(hits["items"][0]["tags"], json!(["Work"]));
    assert!(a.ok(&al, "search.query", json!({"q": "#wor"}))["items"].as_array().unwrap().is_empty(), "a tag is matched whole");
}

#[test]
fn files_list_shows_the_pictures_of_one_place_only() {
    let a = app();
    let (al, bo, vera) = (who("alice"), who("bob"), viewer("vera"));
    let p = a.project(&al, "Stickers");
    a.ok(&al, "projects.share", json!({"project": p, "subject": "vera", "level": "viewer"}));
    let shared = a.ok(&al, "files.upload", json!({"name": "shared.png", "data": PNG, "project": p}));
    let mine = a.ok(&al, "files.upload", json!({"name": "mine.png", "data": PNG}));
    let in_project = a.ok(&vera, "files.list", json!({"project": p}));
    let ids: Vec<_> = in_project["files"].as_array().unwrap().iter().map(|f| f["id"].clone()).collect();
    assert_eq!(ids, vec![shared["id"].clone()], "members see the project's pictures, not alice's own");
    let own = a.ok(&al, "files.list", json!({}));
    assert_eq!(own["files"].as_array().unwrap().iter().map(|f| f["id"].clone()).collect::<Vec<_>>(), vec![mine["id"].clone()]);
    assert_eq!(a.err(&who("mallory"), "files.list", json!({"project": p})).category, Category::NotFound);
    assert!(a.ok(&bo, "files.list", json!({}))["files"].as_array().unwrap().is_empty(), "personal pictures are their uploader's alone");
}

#[test]
fn stickers_on_a_page_are_checked_and_keep_their_pictures_alive() {
    use madar_plugins::content::richtext;
    let ok = |stickers: serde_json::Value| richtext::check("body", &json!({"type": "doc", "attrs": {"stickers": stickers}, "content": [{"type": "paragraph"}]}));
    let s = |extra: serde_json::Value| { let mut b = json!({"id": "s1", "kind": "emoji", "value": "🎉", "anchor": "b1", "x": 0.3, "y": 1.5, "w": 0.2, "rot": 0, "z": "a0"}); for (k, v) in extra.as_object().unwrap() { b[k] = v.clone(); } b };
    assert!(ok(json!([s(json!({}))])).is_ok());
    assert!(ok(json!([s(json!({"anchor": null}))])).is_ok(), "pinned to the page");
    assert!(ok(json!([s(json!({"x": 99}))])).is_err(), "far outside the page");
    assert!(ok(json!([s(json!({"w": 0}))])).is_err());
    assert!(ok(json!([s(json!({"kind": "image", "value": "https://evil.example/x.png"}))])).is_err(), "only our own files");
    assert!(ok(json!([s(json!({})), s(json!({}))])).is_err(), "ids are unique");
    assert!(ok(json!([s(json!({"kind": "gif", "value": "https://media.giphy.com/media/x/giphy.gif"}))])).is_ok(), "a GIF is its provider's address");
    assert!(ok(json!([s(json!({"kind": "gif", "value": "http://media.giphy.com/x.gif"}))])).is_err(), "https only");
    assert!(ok(json!([s(json!({"kind": "gif", "value": "javascript:alert(1)"}))])).is_err());
    assert!(ok(json!([s(json!({"wrap": "oval", "at": 12, "sizes": {"narrow": {"x": 0.1, "w": 0.3, "hidden": false}}}))])).is_ok(), "wrap, a word and a narrower layout");
    assert!(ok(json!([s(json!({"wrap": "sideways"}))])).is_err());
    assert!(ok(json!([s(json!({"sizes": {"huge": {"x": 0.1}}}))])).is_err(), "only the classes there are");
    assert!(ok(json!([s(json!({"sizes": {"narrow": {"anchor": "other", "at": null, "y": 0.0}}, "wm": 1.0}))])).is_ok(), "a layout for a narrower page may attach it to another paragraph; the gap text keeps");
    assert!(ok(json!([s(json!({"sizes": {"narrow": {"anchor": "has space"}}}))])).is_err());
    assert!(ok(json!([s(json!({"wm": 99}))])).is_err());
    assert!(ok(json!([s(json!({"sizes": {"narrow": {"x": 99}}}))])).is_err());
    assert!(ok(json!("nope")).is_err());
    let doc = json!({"type": "doc", "attrs": {"stickers": [s(json!({"kind": "image", "value": "/files/abc123"}))]}, "content": []});
    assert_eq!(richtext::files_of(&doc), vec!["abc123".to_string()]);
}

#[test]
fn kinds_declare_their_options_and_a_page_keeps_defaults_for_a_type() {
    let a = app();
    let al = who("alice");
    let all = a.ok(&al, "editor.elements", json!({}));
    let list = all["kinds"].as_array().unwrap();
    let opts = |kind: &str| -> Vec<String> { list.iter().filter(|k| k["kind"] == kind).flat_map(|k| k["options"].as_array().cloned().unwrap_or_default()).map(|o| o["id"].as_str().unwrap().to_string()).collect() };
    assert_eq!(opts("@nuah/editor-basic/paragraph"), ["align"]);
    assert_eq!(opts("@nuah/mermaid/diagram"), ["theme"]);
    let theme = list.iter().find(|k| k["kind"] == "@nuah/mermaid/diagram").unwrap()["options"][0].clone();
    assert_eq!((theme["type"].as_str(), theme["inherit"].as_bool(), theme["pinned"].as_bool()), (Some("choice"), Some(true), Some(true)));
    // the choice to show the type in the tab is a preference
    let prefs = a.ok(&al, "prefs.schema", json!({}));
    assert!(prefs["items"].as_array().unwrap().iter().any(|i| i["key"] == "editor.element_type_in_tab" && i["type"] == "boolean"));
    assert!(prefs["items"].as_array().unwrap().iter().any(|i| i["key"] == "editor.selection_bar" && i["type"] == "boolean" && i["group"] == "appearance"));
    // a page's defaults for a type
    let pg = a.ok(&al, "pages.create", json!({"title": "Defaults"}))["id"].as_str().unwrap().to_string();
    let good = json!({"elements": {"image": {"size": "large"}, "youtube": {"size": "small", "start": 30}, "paragraph": {"align": "center"}}});
    assert_eq!(a.ok(&al, "pages.update", json!({"id": pg, "settings": good}))["settings"]["elements"]["image"]["size"], "large");
    a.settle();
    for bad in [json!({"elements": []}), json!({"elements": {"image": "large"}}), json!({"elements": {"Bad Name": {"size": "x"}}}), json!({"elements": {"image": {"size": {"deep": 1}}}}), json!({"elements": {"image": {"size": "x".repeat(80)}}})] {
        assert_eq!(a.err(&al, "pages.update", json!({"id": pg, "settings": bad.clone()})).category, Category::Invalid, "{bad}");
    }
}


#[test]
fn an_owner_instance_has_no_sign_in_for_the_app_and_keeps_the_console_behind_a_password() {
    use madar_plugins::{distribution, profile_owner};
    let hash = nuah_adapters::AuthPassword::hash_password("console-secret");
    let mut p = profile_owner(":memory:", "Sam", &hash);
    p.settings.insert("@nuah/db-sqlite".into(), json!({"path": ":memory:"}));
    let core = Core::start(&distribution(p)).unwrap_or_else(|e| panic!("{e:?}"));
    let call = |cred: Option<&str>, op: &str, input: Value| core.call(CallRequest { op: op.into(), input, credential: cred.map(String::from), key: None, contract: None }).map(|r| r.output);
    // the app works with no credential, as the Owner
    let who = call(None, "auth.who", json!({})).unwrap();
    assert_eq!((who["display"].as_str(), who["roles"].clone()), (Some("Sam"), json!(["member"])));
    let made = call(None, "projects.create", json!({"name": "Home"})).unwrap();
    assert!(made["id"].as_str().is_some());
    // the Admin role (what the console's operations ask for) comes only from the admin password, and is added to the same person
    assert!(call(None, "auth.sign_in", json!({"password": "wrong"})).is_err());
    let tok = call(None, "auth.sign_in", json!({"password": "console-secret"})).unwrap()["token"].as_str().unwrap().to_string();
    let admin = call(Some(&tok), "auth.who", json!({})).unwrap();
    assert_eq!((admin["subject"].as_str(), admin["roles"].clone()), (Some("owner"), json!(["member", "admin"])));
    assert_eq!(call(Some(&tok), "projects.list", json!({})).unwrap()["projects"].as_array().unwrap().len(), 1, "and sees the same Owner's data");
}

// ---- shared with the editor's tests (ADR 0078) ----

fn fixture_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

#[test]
fn the_server_check_gives_the_verdicts_the_shared_fixtures_record() {
    let file: Value = serde_json::from_str(&std::fs::read_to_string(fixture_path("richtext.json")).unwrap()).unwrap();
    let docs = file["documents"].as_array().unwrap();
    assert!(docs.len() >= 15);
    for d in docs {
        let got = madar_plugins::content::richtext::check("content", &d["doc"]).is_ok();
        assert_eq!(got, d["server"].as_bool().unwrap(), "{}: richtext::check said {got}", d["name"]);
    }
}


/// Every event the Core can announce, written to `fixtures/events.json`; the Face's table of which reads each event makes stale is tested against it,
/// so an event added by a plugin cannot be forgotten there. Regenerate with `UPDATE_FIXTURES=1 cargo test`.
#[test]
fn the_declared_events_match_the_golden_file_the_face_tests_read() {
    let a = app();
    let d = a.core.describe(&who("alice"));
    let mut kinds: Vec<String> = match &d["events"] {
        Value::Array(l) => l.iter().filter_map(|e| e.as_str().or_else(|| e["kind"].as_str()).map(String::from)).collect(),
        Value::Object(m) => m.keys().cloned().collect(),
        other => panic!("describe has no events list: {other}"),
    };
    kinds.sort();
    kinds.dedup();
    assert!(kinds.len() > 10, "{kinds:?}");
    let got = serde_json::to_string_pretty(&json!({"about": "Written by the Rust test `the_declared_events_match_the_golden_file_the_face_tests_read`; do not edit by hand.", "events": kinds})).unwrap() + "\n";
    let path = fixture_path("events.json");
    if std::env::var("UPDATE_FIXTURES").is_ok() {
        std::fs::write(&path, &got).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), got, "run `UPDATE_FIXTURES=1 cargo test` to regenerate fixtures/events.json");
}

/// The code of pages runs at a place each person connects, not in the browser: what an operator switches on and agrees to in the console.
fn code_runs_elsewhere(p: &mut Profile) {
    p.enabled.retain(|e| e != "@nuah/python" && !["@nuah/secrets-file", "@nuah/connections", "@nuah/remote-code"].contains(&e.as_str()));
    p.enabled.extend(["@nuah/secrets-file", "@nuah/connections", "@nuah/remote-code"].map(String::from));
    p.settings.insert("@nuah/secrets-file".into(), json!({"key_file": std::env::temp_dir().join(format!("madar-secrets-{}.key", std::process::id()))}));
    let ops = |of: &str, names: &[&str]| names.iter().map(|n| format!("call:{of}.{n}")).collect::<Vec<_>>();
    p.grants.insert("@nuah/connections".into(), [vec!["emit".to_string()], ops("@nuah/remote-code:remote_code", &["connect", "check", "disconnect"])].concat());
    p.grants.insert("@nuah/remote-code".into(), [vec!["net".to_string(), "secrets".into()], ops("@nuah/connections:connections", &["for", "touch", "check"])].concat());
}

#[test]
fn a_page_runs_its_code_in_the_browser_or_at_a_connected_place() {
    let runners = |c: &Core| -> Vec<String> { c.call_as(&who("alice"), "editor.elements", json!({}), None).unwrap().output["runners"].as_array().unwrap().iter().map(|r| r["plugin"].as_str().unwrap().to_string()).collect() };
    assert_eq!(runners(&app().core), ["@nuah/python"], "nothing changes for who does not choose it");
    let mut p = profile_test(&[]);
    code_runs_elsewhere(&mut p);
    let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(FixedClock::at(1_700_000_000_000))), Arc::new(TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(runners(&core), ["@nuah/remote-code"]);
    let kinds = core.call_as(&who("alice"), "connections.kinds", json!({}), None).unwrap().output;
    assert_eq!((&kinds["kinds"][0]["id"], &kinds["kinds"][0]["available"]), (&json!("runs-code"), &json!(true)));
    let run = |w: &Identity| core.call_as(w, "remote_code.run", json!({"language": "python", "source": "print(1)"}), None).unwrap_err();
    assert_eq!(run(&who("alice")).reason.as_deref(), Some("remote_code.not_connected"));
    let e = run(&viewer("vic"));
    assert_eq!((e.category, e.reason.as_deref() == Some("remote_code.not_connected")), (Category::Denied, false), "who may only read is refused before that");
}

/// A Core with every optional plugin on (password sign-in has the most operations; link analysis, previews and GIFs are optional).
fn every_plugin_core() -> Core {
    let mut p = profile_test(&[("@nuah/gifs-giphy", json!({"api_key": "abcdefgh12345678"}))]);
    // the password sign-in has the most operations (accounts); an admin sees all of them
    p.enabled.retain(|e| e != "@nuah/auth-local");
    p.enabled.push("@nuah/auth-password".into());
    p.settings.insert("@nuah/auth-password".into(), json!({"accounts": []}));
    for id in ["@nuah/link-analyzer", "@nuah/previews", "@nuah/gifs", "@nuah/gifs-giphy", "@nuah/features", "@nuah/secrets-file", "@nuah/connections", "@nuah/remote-code"] {
        p.enabled.push(id.into());
    }
    p.grants.insert("@nuah/features".into(), vec!["shell".into()]);
    p.grants.insert("@nuah/link-analyzer".into(), vec!["net".into()]);
    p.grants.insert("@nuah/previews".into(), vec!["net".into()]);
    code_runs_elsewhere(&mut p);
    let clock = FixedClock::at(1_700_000_000_000);
    Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock)), Arc::new(TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"))
}

/// Every Operation says what it returns, so the Face's client is typed and the Core checks the answer. The few that are not Madar's own are listed with the
/// plugin that owns them (a request to that repository), so a new Madar operation cannot be added without a result shape.
#[test]
fn every_operation_declares_what_it_returns() {
    const NOT_OURS: &[&str] = &[]; // Nuah 0.16.1 gave auth-password's account operations their schemas
    let d = every_plugin_core().describe(&Identity::new("root", "root", &["admin"]));
    let missing: Vec<&String> = d["operations"].as_object().unwrap().iter().filter(|(k, v)| v["output"].is_null() && !NOT_OURS.contains(&k.as_str())).map(|(k, _)| k).collect();
    assert!(missing.is_empty(), "operations with no output schema: {missing:?}");
    for k in NOT_OURS {
        assert!(d["operations"][*k]["output"].is_null(), "{k} has a schema now: take it off the list");
    }
}

/// The Face's typed calls come from `web/contract/describe.json`. It is written from a profile with every optional plugin on, not from whichever instance the
/// author happened to run, so an operation of an optional plugin (link analysis, GIFs, previews) is typed too. Regenerate with `UPDATE_FIXTURES=1 cargo test`
/// and then `bun run contract` in `web/`.
#[test]
fn the_face_contract_snapshot_is_made_from_a_profile_with_every_plugin_on() {
    let core = every_plugin_core();
    let d = core.describe(&Identity::new("root", "root", &["admin"]));
    let ops = d["operations"].as_object().unwrap();
    for must in ["auth.sign_in", "auth.account.create", "links.analyze", "links.fetch", "gifs.provider", "pages.tasks", "pages.set_task", "files.upload", "editor.elements", "fonts.fetch", "fonts.status"] {
        assert!(ops.contains_key(must), "{must} is missing from the snapshot");
    }
    let got = serde_json::to_string_pretty(&json!({"contract": d["contract"], "operations": d["operations"]})).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/contract/describe.json");
    if std::env::var("UPDATE_FIXTURES").is_ok() {
        std::fs::write(&path, &got).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), got, "run `UPDATE_FIXTURES=1 cargo test` and `bun run contract` in web/");

    // what the web app says it draws, beside every look option there is: `web/src/app/used.test.ts` holds the two against the sources
    let schema = core.call_as(&Identity::new("root", "root", &["admin"]), "appearance.schema", json!({}), None).unwrap().output;
    let tokens: Vec<Value> = schema["items"].as_array().unwrap().iter().map(|i| {
        let mut t = i.as_object().unwrap().clone();
        t.retain(|k, _| ["key", "type", "choices", "min", "max", "per_scheme"].contains(&k.as_str()));
        Value::Object(t)
    }).collect();
    let got = serde_json::to_string_pretty(&json!({"offers": WebReact.manifest().offers, "tokens": tokens})).unwrap() + "\n";
    let path = path.with_file_name("offers.json");
    if std::env::var("UPDATE_FIXTURES").is_ok() {
        std::fs::write(&path, &got).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap_or_default(), got, "run `UPDATE_FIXTURES=1 cargo test` to regenerate web/contract/offers.json");
}

/// What a change may report about Madar's web app (ADR FACE-01): only what it really does not show. It has no place for a plugin's button on a
/// project, and what is for the administrator (the Inspection) is shown by the console; everything else the plugins offer, it has.
#[test]
fn only_what_the_web_app_does_not_show_is_reported_as_a_gap() {
    let manifests: Vec<Manifest> = full_catalog().0.iter().map(|p| p.manifest()).collect();
    let gaps: Vec<(String, String)> = nuah_kernel::face::gaps(&manifests).into_iter().filter(|g| g.face == "web-react").map(|g| (g.item, g.why)).collect();
    let expected = [
        ("export.project", "web-react does not offer the slot project.actions"),
        ("inspect.parts", "web-react does not list the area administration, so it is not found there"),
    ];
    assert_eq!(gaps, expected.map(|(item, why)| (item.to_string(), why.to_string())));
}

#[test]
fn search_follows_archive_and_removal_and_finds_arabic_as_people_type_it() {
    let a = app();
    let al = who("alice");
    let p = a.project(&al, "Alpha");
    let t = a.task(&al, &p, "مُراجعة الخُطَّة");
    let sub = a.ok(&al, "tasks.create", json!({"project": p, "title": "مراجعة الفصل الأول", "parent": t["id"]}));
    a.settle();
    let found = |q: &str| -> Vec<String> { a.ok(&al, "search.query", json!({"q": q}))["items"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect() };
    assert_eq!(found("الخطة"), vec![t["id"].as_str().unwrap().to_string()], "without diacritics, and taa marbuta as haa");
    assert_eq!(found("مراجعه").len(), 2);
    a.ok(&al, "tasks.update", json!({"project": p, "id": sub["id"], "archived": true}));
    a.settle();
    assert_eq!(found("مراجعه").len(), 1, "an archived task is not found");
    a.ok(&al, "tasks.update", json!({"project": p, "id": sub["id"], "archived": false}));
    a.settle();
    assert_eq!(found("مراجعه").len(), 2, "and is found again when restored");
    a.ok(&al, "tasks.remove", json!({"project": p, "id": t["id"]}));
    a.settle();
    assert!(found("مراجعه").is_empty(), "a removed task takes its subtasks out of the index");
}

// ---- Live documents (ADR 0093): page bodies as Loro documents shared by browsers and the server ----

mod live {
    use super::*;
    use nuah_live::loro::{ExportMode, LoroDoc};
    use nuah_live::{b64, new_doc, to_json, unb64, write_json, TextStyles};

    pub fn para(id: &str, t: &str) -> Value {
        json!({"type": "paragraph", "attrs": {"blockId": id}, "content": [{"type": "text", "text": t}]})
    }
    pub fn doc(paras: &[(&str, &str)]) -> Value {
        json!({"type": "doc", "content": paras.iter().map(|(i, t)| para(i, t)).collect::<Vec<_>>()})
    }

    /// A browser's copy of a page: what `body.pull` gives.
    pub struct Browser { pub doc: LoroDoc, pub client: String }
    impl Browser {
        pub fn open(a: &App, who: &Identity, prefix: &str, scope: Value) -> Browser {
            let mut input = scope.clone();
            let out = a.ok(who, &format!("{prefix}.body.pull"), input.take());
            let d = new_doc(&TextStyles::default());
            d.import(&unb64("u", out["update"].as_str().unwrap()).unwrap()).unwrap();
            Browser { doc: d, client: format!("c{}", rand_id()) }
        }
        /// Change the copy to `to` and give the update to send.
        pub fn edit(&self, to: &Value) -> String {
            let before = self.doc.oplog_vv();
            write_json(&self.doc, to).unwrap();
            b64(&self.doc.export(ExportMode::updates(&before)).unwrap())
        }
        pub fn json(&self) -> Value { to_json(&self.doc) }
        pub fn take(&self, update: &str) { self.doc.import(&unb64("u", update).unwrap()).unwrap(); }
    }
    fn rand_id() -> u64 { use std::sync::atomic::*; static N: AtomicU64 = AtomicU64::new(1); N.fetch_add(1, Ordering::Relaxed) }

    pub fn with(scope: &Value, extra: Value) -> Value {
        let mut v = scope.clone();
        for (k, x) in extra.as_object().unwrap() { v[k] = x.clone(); }
        v
    }
}
use live::*;
use nuah_live::b64;

fn knowledge_page(a: &App, al: &Identity, body: Value) -> (String, Value) {
    let p = a.project(al, "Docs");
    let page = a.ok(al, "knowledge.create", json!({"project": p, "title": "Plan", "body": body}));
    (p.clone(), json!({"project": p, "id": page["id"]}))
}

#[test]
fn two_people_push_to_one_page_and_both_edits_are_kept() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let (p, at) = knowledge_page(&a, &al, doc(&[("a", "hello world")]));
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let (ba, bb) = (Browser::open(&a, &al, "knowledge", at.clone()), Browser::open(&a, &bo, "knowledge", at.clone()));
    let ua = ba.edit(&doc(&[("a", "hello big world")]));
    let ub = bb.edit(&doc(&[("a", "hello world!")]));
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": ua, "client": ba.client})));
    a.ok(&bo, "knowledge.body.push", with(&at, json!({"update": ub, "client": bb.client})));
    let page = a.ok(&al, "knowledge.get", at.clone());
    assert_eq!(page["body"]["content"][0]["content"][0]["text"], "hello big world!", "{}", page["body"]);
    // each browser catches up from its own version
    let since = b64(&ba.doc.oplog_vv().encode());
    let more = a.ok(&al, "knowledge.body.pull", with(&at, json!({"since": since})));
    ba.take(more["update"].as_str().unwrap());
    assert_eq!(ba.json(), page["body"]);
}

#[test]
fn a_viewer_cannot_push_but_can_read_the_document() {
    let a = app();
    let al = who("alice");
    let (p, at) = knowledge_page(&a, &al, doc(&[("a", "hi")]));
    a.ok(&al, "projects.share", json!({"project": p, "subject": "vera", "level": "viewer"}));
    let vera = viewer("vera");
    let b = Browser::open(&a, &vera, "knowledge", at.clone());
    let up = b.edit(&doc(&[("a", "hijacked")]));
    assert_eq!(a.err(&vera, "knowledge.body.push", with(&at, json!({"update": up, "client": b.client}))).category, Category::Denied);
    assert_eq!(a.ok(&al, "knowledge.get", at.clone())["body"], doc(&[("a", "hi")]));
    assert_eq!(a.err(&who("mallory"), "knowledge.body.pull", at.clone()).category, Category::NotFound);
}

#[test]
fn body_changes_reach_members_as_signals_and_stop_after_they_leave() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let (p, at) = knowledge_page(&a, &al, doc(&[("a", "x")]));
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let b = Browser::open(&a, &al, "knowledge", at.clone());
    let from = a.core.signal_now();
    let up = b.edit(&doc(&[("a", "xy")]));
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": up, "client": b.client})));
    let (got, next) = a.core.signals(&bo, from).unwrap();
    let body: Vec<_> = got.iter().filter(|s| s.kind == "pages.body").collect();
    assert_eq!(body.len(), 1);
    assert_eq!((body[0].data["page"].clone(), body[0].data["client"].as_str()), (at["id"].clone(), Some(b.client.as_str())));
    assert!(!body[0].data["update"].as_str().unwrap().is_empty());
    assert!(a.core.signals(&who("carol"), from).unwrap().0.is_empty());
    a.ok(&bo, "projects.leave", json!({"project": p}));
    let up = b.edit(&doc(&[("a", "xyz")]));
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": up, "client": b.client})));
    assert!(a.core.signals(&bo, next).unwrap().0.is_empty(), "someone who left hears nothing more");
}

#[test]
fn a_push_that_breaks_the_page_is_refused_and_changes_nothing() {
    let a = app();
    let al = who("alice");
    let (_p, at) = knowledge_page(&a, &al, doc(&[("a", "fine")]));
    let b = Browser::open(&a, &al, "knowledge", at.clone());
    let mut deep = json!({"type": "paragraph", "content": [{"type": "text", "text": "deep"}]});
    for _ in 0..30 { deep = json!({"type": "blockquote", "content": [deep]}); }
    let up = b.edit(&json!({"type": "doc", "content": [deep]}));
    let e = a.err(&al, "knowledge.body.push", with(&at, json!({"update": up, "client": b.client})));
    assert_eq!((e.category, e.reason.as_deref()), (Category::Invalid, Some("pages.body_rejected")));
    assert_eq!(a.ok(&al, "knowledge.get", at.clone())["body"], doc(&[("a", "fine")]));
}

#[test]
fn the_same_push_twice_changes_nothing_the_second_time() {
    let a = app();
    let al = who("alice");
    let (_p, at) = knowledge_page(&a, &al, doc(&[("a", "one")]));
    let b = Browser::open(&a, &al, "knowledge", at.clone());
    let up = b.edit(&doc(&[("a", "one two")]));
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": up, "client": b.client})));
    let rev = a.ok(&al, "knowledge.get", at.clone())["rev"].clone();
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": up, "client": b.client})));
    let page = a.ok(&al, "knowledge.get", at.clone());
    assert_eq!((page["rev"].clone(), page["body"].clone()), (rev, doc(&[("a", "one two")])));
}

#[test]
fn presence_reaches_project_members_only() {
    let a = app();
    let (al, bo) = (who("alice"), who("bob"));
    let (p, at) = knowledge_page(&a, &al, doc(&[("a", "x")]));
    a.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "viewer"}));
    let from = a.core.signal_now();
    a.ok(&viewer("bob"), "knowledge.presence", with(&at, json!({"state": b64(b"cursor here")})));
    let (got, _) = a.core.signals(&al, from).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].kind.as_str(), got[0].actor.as_str(), got[0].data["state"].as_str()), ("pages.presence", "bob", Some(b64(b"cursor here").as_str())));
    assert!(a.core.signals(&who("carol"), from).unwrap().0.is_empty());
    let _ = bo;
}

#[test]
fn ticking_a_task_block_is_a_change_in_the_document() {
    let a = app();
    let al = who("alice");
    let item = json!({"type": "taskBlock", "attrs": {"blockId": "t1", "checked": false}, "content": [{"type": "text", "text": "buy milk"}]});
    let (_p, at) = knowledge_page(&a, &al, json!({"type": "doc", "content": [item]}));
    let b = Browser::open(&a, &al, "knowledge", at.clone());
    let since = b64(&b.doc.oplog_vv().encode());
    a.ok(&al, "knowledge.set_task", with(&at, json!({"block": "t1", "checked": true})));
    let more = a.ok(&al, "knowledge.body.pull", with(&at, json!({"since": since})));
    b.take(more["update"].as_str().unwrap());
    assert_eq!(b.json(), a.ok(&al, "knowledge.get", at.clone())["body"]);
}

#[test]
fn a_version_is_made_after_a_pause_and_can_be_named() {
    let a = app();
    let al = who("alice");
    let (_p, at) = knowledge_page(&a, &al, doc(&[("a", "first")]));
    let b = Browser::open(&a, &al, "knowledge", at.clone());
    a.clock.advance(1000);
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": b.edit(&doc(&[("a", "first edit")])), "client": b.client})));
    a.clock.advance(1000);
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": b.edit(&doc(&[("a", "first edit again")])), "client": b.client})));
    let list = a.ok(&al, "knowledge.versions", at.clone());
    assert_eq!(list["versions"].as_array().unwrap().len(), 1, "one Version per editing spell: {list}");
    assert_eq!(list["versions"][0]["text"], "first");
    a.clock.advance(11 * 60 * 1000);
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": b.edit(&doc(&[("a", "later")])), "client": b.client})));
    let list = a.ok(&al, "knowledge.versions", at.clone());
    let vs = list["versions"].as_array().unwrap();
    assert_eq!((vs.len(), vs[0]["text"].as_str()), (2, Some("first edit again")));
    let named = a.ok(&al, "knowledge.version_name", with(&at, json!({"version": vs[0]["id"], "name": "Before the rewrite"})));
    assert_eq!(named["name"], "Before the rewrite");
    assert_eq!(a.ok(&al, "knowledge.versions", at.clone())["versions"][0]["name"], "Before the rewrite");
    let one = a.ok(&al, "knowledge.version", with(&at, json!({"version": vs[0]["id"]})));
    assert_eq!(one["body"], doc(&[("a", "first edit again")]));
}

#[test]
fn search_finds_text_typed_through_pushes() {
    let a = app();
    let al = who("alice");
    let (_p, at) = knowledge_page(&a, &al, doc(&[("a", "nothing yet")]));
    let b = Browser::open(&a, &al, "knowledge", at.clone());
    a.ok(&al, "knowledge.body.push", with(&at, json!({"update": b.edit(&doc(&[("a", "the zebra crossing")])), "client": b.client})));
    a.settle();
    let hits = a.ok(&al, "search.query", json!({"q": "zebra"}));
    assert_eq!(hits["items"].as_array().unwrap().len(), 1, "{hits}");
}

/// The other half of the editor's layout test: what the browser binding wrote (fixtures/live-layout.json) is read by the server into the same JSON,
/// and that JSON passes the body check, so a browser's push is never refused for its shape.
#[test]
fn the_server_reads_the_browser_bindings_documents_as_the_editor_does() {
    fn norm(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut out = serde_json::Map::new();
                for (k, x) in m {
                    if k == "attrs" {
                        let a: serde_json::Map<String, Value> = x.as_object().unwrap().iter().filter(|(k, v)| !v.is_null() && k.as_str() != "dirAuto" && !(k.as_str() == "stickers" && v.as_array().is_some_and(|a| a.is_empty()))).map(|(k, v)| (k.clone(), norm(v))).collect();
                        if !a.is_empty() { out.insert(k.clone(), Value::Object(a)); }
                    } else if k == "marks" {
                        let mut ms: Vec<Value> = x.as_array().unwrap().iter().map(norm).collect();
                        ms.sort_by(|a, b| a["type"].as_str().cmp(&b["type"].as_str()));
                        out.insert(k.clone(), Value::Array(ms));
                    } else {
                        out.insert(k.clone(), norm(x));
                    }
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
            x => x.clone(),
        }
    }
    let f: Value = serde_json::from_str(include_str!("../../../fixtures/live-layout.json")).unwrap();
    let list = f["documents"].as_array().unwrap();
    assert!(list.len() > 10);
    for d in list {
        let name = d["name"].as_str().unwrap();
        let doc = nuah_live::new_doc(&nuah_live::TextStyles::default());
        doc.import(&nuah_live::unb64("s", d["snapshot"].as_str().unwrap()).unwrap()).unwrap();
        let json = nuah_live::to_json(&doc);
        madar_plugins::content::richtext::check("body", &json).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(norm(&json), norm(&d["json"]), "{name}");
    }
}

// ---- elements (ADR 0094) ------------------------------------------------------------------------------------------

fn diagram(theme: &str, fallback: &str) -> Value {
    json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Intro"}]},
        {"type": "element", "attrs": {"blockId": "e1", "kind": "@nuah/mermaid/diagram", "v": 1, "plugin": "@nuah/mermaid", "data": {"theme": theme}, "fallback": {"text": fallback}}}]})
}

#[test]
fn page_with_mermaid_element_saves() {
    let a = app();
    let al = who("al");
    let p = a.ok(&al, "pages.create", json!({"title": "Flows", "body": diagram("dark", "flowchart LR")}));
    let got = a.ok(&al, "pages.get", json!({"id": p["id"]}));
    assert_eq!(got["body"]["content"][1]["attrs"]["kind"], "@nuah/mermaid/diagram");
    assert_eq!(got["body"]["content"][1]["attrs"]["data"]["theme"], "dark");
}

#[test]
fn bad_element_data_refused_with_reason() {
    let a = app();
    let al = who("al");
    let e = a.err(&al, "pages.create", json!({"title": "Flows", "body": diagram("neon", "x")}));
    assert_eq!(e.category, Category::Invalid, "{e}");
    let e = a.err(&al, "pages.create", json!({"title": "Flows", "body": {"type": "doc", "content": [{"type": "element", "attrs": {"kind": "@nuah/mermaid/diagram", "plugin": "@evil/x", "data": {}}}]}}));
    assert_eq!(e.category, Category::Invalid, "{e}");
    // a kind no enabled plugin declares is kept as it is
    a.ok(&al, "pages.create", json!({"title": "Kept", "body": {"type": "doc", "content": [{"type": "element", "attrs": {"kind": "@acme/sketch/canvas", "plugin": "@acme/sketch", "data": {"anything": [1]}}}]}}));
}

#[test]
fn an_older_element_does_not_block_editing_its_page() {
    // stored by an earlier version of the plugin, not yet brought up to date (that happens in a writer's browser)
    let a = app();
    let al = who("al");
    let mut body = diagram("neon", "x");
    body["content"][1]["attrs"]["v"] = json!(0);
    let p = a.ok(&al, "pages.create", json!({"title": "Flows", "body": body.clone()}));
    body["content"][0]["content"][0]["text"] = json!("Intro, edited");
    a.ok(&al, "pages.update", json!({"id": p["id"], "body": body}));
}

#[test]
fn search_finds_fallback_text() {
    let a = app();
    let al = who("al");
    a.ok(&al, "pages.create", json!({"title": "Flows", "body": diagram("default", "flowchart giraffe to zebra")}));
    a.settle();
    let found = a.ok(&al, "search.query", json!({"q": "giraffe"}));
    assert!(found.to_string().contains("Flows"), "{found}");
}

#[test]
fn the_editor_is_the_plugin_that_provides_face_editor() {
    let a = app();
    let d = a.core.describe_public();
    let host = d["browser"].as_array().unwrap().iter().find(|b| b["point"] == "face.editor").cloned();
    assert_eq!(host.map(|h| h["plugin"].clone()), Some(json!("@nuah/editor")));
    let kinds = a.ok(&who("al"), "editor.elements", json!({}))["kinds"].as_array().unwrap().iter().map(|k| k["kind"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    for k in ["@nuah/editor-basic/paragraph", "@nuah/mermaid/diagram", "@nuah/excalidraw/sketch", "@nuah/notebook/cell", "@madar/task-block/task"] {
        assert!(kinds.contains(&k.to_string()), "{k} in {kinds:?}");
    }
}

/// ADR 0103: a page is written block by block, each kind from the input it publishes, never from its internal JSON.
#[test]
fn a_page_is_written_block_by_block_from_each_kinds_input() {
    let a = app();
    let al = who("al");
    let code = json!({"type": "codeBlock", "attrs": {"language": "mermaid"}, "content": [{"type": "text", "text": "graph TD; A-->B"}]});
    let p = a.ok(&al, "pages.create", json!({"title": "Flows", "body": {"type": "doc", "content": [code]}}));
    let id = p["id"].clone();
    // what each kind takes
    let inputs = a.ok(&al, "editor.inputs", json!({}));
    let m = inputs["kinds"].as_array().unwrap().iter().find(|k| k["kind"] == "@nuah/mermaid/diagram").unwrap();
    assert!(m["input"]["properties"]["source"].is_object(), "{m}");
    // the outline: a block without a block id is named by its container
    let o = a.ok(&al, "pages.blocks", json!({"id": id}));
    let first = &o["blocks"][0];
    assert_eq!(first["kind"], "@nuah/editor-basic/code");
    assert_eq!(first["input"], json!({"text": "graph TD; A-->B"}));
    // the code block becomes a Mermaid card in place
    let u = a.ok(&al, "pages.blocks.update", json!({"id": id, "block": first["id"], "kind": "@nuah/mermaid/diagram", "input": {"source": "graph TD; A-->B"}}));
    let card = u["block"].as_str().unwrap().to_string();
    let o = a.ok(&al, "pages.blocks", json!({"id": id}));
    assert_eq!(o["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(o["blocks"][0]["id"], card.as_str());
    assert_eq!(o["blocks"][0]["input"], json!({"source": "graph TD; A-->B"}));
    let got = a.ok(&al, "pages.get", json!({"id": id}));
    assert_eq!(got["body"]["content"][0]["attrs"]["fallback"], json!({"text": "graph TD; A-->B"}));
    // a card's update keeps what it is not given
    a.ok(&al, "pages.blocks.update", json!({"id": id, "block": card, "input": {"theme": "dark"}}));
    assert_eq!(a.ok(&al, "pages.blocks", json!({"id": id}))["blocks"][0]["input"], json!({"source": "graph TD; A-->B", "theme": "dark"}));
    // insert at the start and at the end, move, delete
    let h = a.ok(&al, "pages.blocks.insert", json!({"id": id, "after": null, "kind": "@nuah/editor-basic/heading", "input": {"text": "Flows **now**", "level": 2}}))["block"].clone();
    let t = a.ok(&al, "pages.blocks.insert", json!({"id": id, "kind": "@nuah/editor-basic/paragraph", "input": {"text": "the end"}}))["block"].clone();
    let kinds = |a: &App| a.ok(&al, "pages.blocks", json!({"id": id}))["blocks"].as_array().unwrap().iter().map(|b| b["kind"].as_str().unwrap().rsplit('/').next().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(kinds(&a), ["heading", "diagram", "paragraph"]);
    a.ok(&al, "pages.blocks.move", json!({"id": id, "block": t, "after": h}));
    assert_eq!(kinds(&a), ["heading", "paragraph", "diagram"]);
    a.ok(&al, "pages.blocks.delete", json!({"id": id, "block": h}));
    assert_eq!(kinds(&a), ["paragraph", "diagram"]);
    // an input that does not fit names what was expected; an unknown block says so
    let e = a.err(&al, "pages.blocks.insert", json!({"id": id, "kind": "@nuah/mermaid/diagram", "input": {"diagram": "x"}}));
    assert_eq!(e.reason.as_deref(), Some("editor.bad_input"), "{e}");
    let e = a.err(&al, "pages.blocks.delete", json!({"id": id, "block": "nope"}));
    assert_eq!(e.reason.as_deref(), Some("live.no_block"), "{e}");
    // the same operations for a project's knowledge, under its permissions
    assert!(a.core.describe(&al)["operations"]["knowledge.blocks.update"].is_object());
}
