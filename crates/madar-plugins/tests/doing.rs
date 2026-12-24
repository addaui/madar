// SPDX-License-Identifier: Apache-2.0
//! What Madar offers to schedules and rules: things that can be done, and things that happen. The plugins that use them know nothing of tasks.
mod support;
use madar_plugins::grants;
use nuah_kernel::{Identity, Services};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use support::story::*;

struct Bench {
    w: World,
    _on: Services,
}
fn bench() -> Bench {
    let w = World::open(&folder().join("madar.db").display().to_string(), START, true);
    let on = w.core.start_services().unwrap();
    Bench { w, _on: on }
}
impl Bench {
    fn inbox(&self, me: &Identity) -> Vec<String> {
        self.w.call(me, "inbox.list", json!({})).unwrap()["messages"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap().to_string()).collect()
    }
    fn arrives(&self, me: &Identity, text: &str) {
        let t = Instant::now();
        while !self.inbox(me).iter().any(|m| m == text) {
            assert!(t.elapsed() < Duration::from_secs(10), "`{text}` never came: {:?}", self.inbox(me));
            let _ = self.w.core.drain_listeners();
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn rule(&self, me: &Identity, event: &str, only: Value, words: &str) {
        self.w.ok(me, "triggers.save", json!({"name": event, "event": event, "only": only, "action": "notify.me", "input": {"text": words}}));
    }
}

#[test]
fn everything_offered_can_be_picked_and_nothing_else_was_let_in() {
    let b = bench();
    let al = b.w.sign_in("alice");
    let names = |op: &str, k: &str| -> Vec<String> { b.w.ok(&al, op, json!({}))[k].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap().to_string()).collect() };
    let (mut a, mut e) = (names("actions.list", "actions"), names("triggers.events", "events"));
    a.sort();
    e.sort();
    assert_eq!(a, ["notify.me", "tasks.create"]);
    assert_eq!(e, ["discussion.added", "pages.created", "tasks.assigned", "tasks.completed"]);
    let mut let_in = grants::grants()["@nuah/actions"].clone();
    let_in.sort();
    assert_eq!(let_in, ["call:@madar/notify:notify.me", "call:@madar/tasks:tasks.create"]);
}

#[test]
fn a_schedule_adds_a_task_as_the_person_and_only_where_they_still_may() {
    let b = bench();
    let (al, bo) = (b.w.sign_in("alice"), b.w.sign_in("bob"));
    let p = id(&b.w.ok(&al, "projects.create", json!({"name": "Home"})));
    b.w.ok(&al, "projects.share", json!({"project": p, "username": "bob", "level": "editor"}));
    let every_day = |me: &Identity, title: &str| b.w.ok(me, "schedule.save", json!({"name": title, "action": "tasks.create", "input": {"project": p, "title": title}, "when": {"kind": "day", "at": "09:00"}, "zone": "Asia/Riyadh"}));
    let (_, his) = (every_day(&al, "Water the plants"), every_day(&bo, "Take out the bins"));
    b.w.ok(&al, "projects.unshare", json!({"project": p, "subject": bo.subject}));
    b.w.clock.advance(86_400_000);
    let t = Instant::now();
    let history = |me: &Identity, id: &Value| b.w.call(me, "actions.history", json!({"from_id": id})).unwrap()["done"].clone();
    while history(&bo, &his["id"])[0]["status"] != "failed" {
        assert!(t.elapsed() < Duration::from_secs(25), "{}", history(&bo, &his["id"]));
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(500));
    let tasks = b.w.ok(&al, "tasks.list", json!({"project": p}));
    let titles: Vec<&str> = tasks["tasks"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Water the plants"]);
    assert_eq!(tasks["tasks"][0]["created_by"], al.subject.as_str());
}

#[test]
fn a_rule_tells_about_a_task_a_page_and_a_comment() {
    let b = bench();
    let (al, bo) = (b.w.sign_in("alice"), b.w.sign_in("bob"));
    let p = id(&b.w.ok(&al, "projects.create", json!({"name": "Home"})));
    b.w.ok(&al, "projects.share", json!({"project": p, "username": "bob", "level": "editor"}));
    b.rule(&al, "tasks.completed", json!([{"field": "title", "is": "contains", "value": "invoice"}]), "Paid: {title}");
    b.rule(&al, "pages.created", json!([]), "New page: {title}");
    b.rule(&al, "discussion.added", json!([]), "{by} says {comment}");
    b.rule(&bo, "tasks.assigned", json!([]), "Mine: {title}");
    b.rule(&al, "tasks.assigned", json!([]), "Mine: {title}");
    for title in ["Buy milk", "Send Invoice 7"] {
        let t = id(&b.w.ok(&bo, "tasks.create", json!({"project": p, "title": title, "assignee": bo.subject})));
        b.w.ok(&bo, "tasks.update", json!({"project": p, "id": t, "status": "done"}));
        if title == "Buy milk" {
            b.w.ok(&bo, "discussion.add", json!({"project": p, "task": t, "body": doc(vec![para("a", "All done")])}));
            b.w.ok(&bo, "discussion.add", json!({"project": p, "task": t, "body": "Plain"}));
        }
    }
    b.w.ok(&bo, "knowledge.create", json!({"project": p, "title": "Plan"}));
    // bob's own page is nothing alice may see
    b.w.ok(&bo, "pages.create", json!({"title": "Diary"}));
    for text in ["Paid: Send Invoice 7", "New page: Plan", "bob says All done", "bob says Plain"] {
        b.arrives(&al, text);
    }
    b.arrives(&bo, "Mine: Buy milk");
    std::thread::sleep(Duration::from_millis(1200));
    let hers = b.inbox(&al);
    assert!(!hers.iter().any(|m| m.contains("Diary") || m.contains("Paid: Buy milk") || m.contains("Mine:")), "{hers:?}");
}
