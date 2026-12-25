// SPDX-License-Identifier: Apache-2.0
//! The export of a project: put together by `@nuah/export` from what each plugin hands over, and the same as when Madar asked them by name.

mod support;
use nuah_kernel::*;
use serde_json::{json, Value};
use support::story::*;

/// A project with everything in it that an export ever had, and some it never had: alice's, with bob writing and vic reading.
struct Story {
    w: World,
    p: String,
    t: String,
}
fn story() -> Story {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let (al, bo) = (who("alice"), who("bob"));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Home"})));
    for (who, level) in [("bob", "editor"), ("vic", "viewer")] {
        w.ok(&al, "projects.share", json!({"project": p, "subject": who, "level": level}));
    }
    let label = id(&w.ok(&al, "tasks.labels.create", json!({"project": p, "name": "soon"})));
    let task = |title: &str, more: Value| {
        let mut ask = json!({"project": p, "title": title});
        ask.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        id(&w.ok(&al, "tasks.create", ask))
    };
    let t = task("Paint", json!({"labels": [label], "assignee": "bob", "priority": 3}));
    task("Buy a brush", json!({"parent": t}));
    let old = task("Look around", json!({}));
    let last = task("Clean up", json!({}));
    for (who, on, body) in [(&al, &last, "last"), (&bo, &old, "old"), (&al, &t, "one"), (&bo, &t, "two")] {
        w.ok(who, "discussion.add", json!({"project": p, "task": on, "body": body}));
    }
    let root = id(&w.ok(&bo, "discussion.add", json!({"project": p, "task": t, "body": doc(vec![para("a", "Which colour?")]), "kind": "update"})));
    w.ok(&al, "discussion.add", json!({"project": p, "task": t, "parent": root, "body": "Green"}));
    w.ok(&al, "tasks.update", json!({"project": p, "id": old, "archived": true}));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": doc(vec![para("a", "x")])})));
    w.ok(&al, "discussion.add", json!({"project": p, "page": page, "body": "on a page"}));
    w.settle();
    Story { w, p, t }
}

/// The export as `@madar/export` 0.2.0 made it.
fn as_0_6_0(w: &World, who: &Identity, project: &str) -> Value {
    let p = w.ok(who, "projects.get", json!({"project": project}));
    let mut tasks = vec![];
    for archived in [false, true] {
        tasks.extend(w.ok(who, "tasks.list", json!({"project": project, "archived": archived, "limit": 500}))["tasks"].as_array().unwrap().clone());
    }
    let labels = w.ok(who, "tasks.labels.list", json!({"project": project}))["labels"].clone();
    let comments: Vec<Value> = tasks.iter().flat_map(|t| w.ok(who, "discussion.list", json!({"project": project, "task": t["id"], "limit": 500}))["comments"].as_array().unwrap().clone()).collect();
    json!({"project": {"id": p["id"], "name": p["name"], "statuses": p["statuses"]}, "tasks": tasks, "labels": labels, "comments": comments})
}

#[test]
fn a_project_is_exported_as_it_was_before() {
    let s = story();
    for person in ["alice", "bob", "vic"] {
        let mut got = s.w.ok(&who(person), "export.project", json!({"project": s.p}));
        assert!(got.as_object_mut().unwrap().remove("exported_at").unwrap().is_i64());
        let was = as_0_6_0(&s.w, &who(person), &s.p);
        assert_eq!(got, was, "{person}");
        assert_eq!((was["tasks"].as_array().unwrap().len(), was["comments"].as_array().unwrap().len()), (4, 6), "{person}");
    }
    let empty = id(&s.w.ok(&who("alice"), "projects.create", json!({"name": "Empty"})));
    let got = s.w.ok(&who("alice"), "export.project", json!({"project": empty}));
    assert_eq!((&got["tasks"], &got["labels"], &got["comments"]), (&json!([]), &json!([]), &json!([])));
}

#[test]
fn a_stranger_exports_nothing_of_it() {
    let s = story();
    let eve = who("eve");
    assert_eq!(s.w.call(&eve, "export.project", json!({"project": s.p})).unwrap_err().category, Category::NotFound);
    for on in [json!({"type": "projects.project", "id": s.p}), json!({"type": "tasks.task", "id": s.t})] {
        assert_eq!(s.w.call(&eve, "exports.make", json!({"on": on})).unwrap_err().category, Category::NotFound, "{on}");
    }
}

/// Only who looks after a project reads its history, here too.
#[test]
fn the_history_of_a_project_is_in_the_export_of_its_owner_only() {
    let s = story();
    let parts = |person: &str, on: Value| -> Vec<String> {
        let got = s.w.ok(&who(person), "exports.make", json!({"on": on}));
        assert_eq!(got["incomplete"], json!([]));
        got["parts"].as_object().unwrap().keys().cloned().collect()
    };
    let project = json!({"type": "projects.project", "id": s.p});
    assert_eq!(parts("alice", project.clone()), ["comments", "history", "projects", "tasks", "tasks.labels"]);
    assert_eq!(parts("bob", project.clone()), ["comments", "projects", "tasks", "tasks.labels"]);
    assert_eq!(parts("vic", project), ["comments", "projects", "tasks", "tasks.labels"]);
    let task = json!({"type": "tasks.task", "id": s.t});
    assert_eq!(parts("alice", task.clone()), ["comments", "history", "tasks"]);
    assert_eq!(parts("vic", task), ["comments", "tasks"]);
}

/// Comments switched off in the project's Space are refused there, and an export that has none of them would not say so.
#[test]
fn an_export_that_would_lack_the_comments_is_refused() {
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[]);
    let al = who("alice");
    let team = id(&w.ok(&al, "spaces.create", json!({"name": "Team"})));
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Launch", "space": team})));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "x"})));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan"})));
    w.ok(&al, "spaces.set_features", json!({"space": team, "features": ["@madar/tasks", "@madar/export"]}));
    assert_eq!(w.call(&al, "export.project", json!({"project": p})).unwrap_err().category, Category::Denied);
    w.ok(&al, "spaces.set_features", json!({"space": team, "features": ["@madar/tasks", "@madar/discussion", "@madar/export"]}));
    w.ok(&al, "export.project", json!({"project": p}));
    w.ok(&al, "spaces.set_features", json!({"space": team, "features": ["@madar/tasks", "@madar/discussion"]}));
    assert_eq!(w.call(&al, "export.project", json!({"project": p})).unwrap_err().reason.as_deref(), Some("spaces.feature_off"));
    // and not by way of the plugin that puts it together
    for on in [json!({"type": "projects.project", "id": p}), json!({"type": "tasks.task", "id": t}), json!({"type": "pages.page", "id": page})] {
        assert_eq!(w.call(&al, "exports.make", json!({"on": on})).unwrap_err().reason.as_deref(), Some("kernel.rejected"), "{on}");
        assert_eq!(w.call(&who("eve"), "exports.make", json!({"on": on})).unwrap_err().category, Category::NotFound, "{on}");
    }
}

/// More tasks than a page holds; `TASKS=n` tries another number.
#[test]
fn a_project_of_several_pages_of_tasks_is_exported_whole() {
    let n: usize = std::env::var("TASKS").ok().and_then(|n| n.parse().ok()).unwrap_or(700);
    let w = World::plain(&folder().join("madar.db").display().to_string(), &[("@madar/quota", json!({"max_tasks": 5000}))]);
    let al = who("alice");
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Big"})));
    for k in 0..n {
        let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": format!("t{k}")})));
        if k % 100 == 0 {
            w.ok(&al, "discussion.add", json!({"project": p, "task": t, "body": "c"}));
        }
    }
    w.settle();
    let got = w.ok(&al, "export.project", json!({"project": p}));
    assert_eq!((got["tasks"].as_array().unwrap().len(), got["comments"].as_array().unwrap().len()), (n, n.div_ceil(100)));
}
