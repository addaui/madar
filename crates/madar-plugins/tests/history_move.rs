// SPDX-License-Identifier: Apache-2.0
//! Until 0.6.0 Madar kept its history itself. The first start of a later version hands it over to `@nuah/history`: every entry is there
//! afterwards as it was, the timeline of a task or a page too, and a second start finds nothing to do.

mod support;
use serde_json::{json, Value};
use support::{inventory::Store, story::*};

/// Puts the history of a file back to where 0.6.0 kept it, as it wrote it.
fn as_0_6_0(path: &str) {
    let sql = "
        UPDATE docs SET collection='audit.entries', body=json_remove(json_set(body, '$.project', substr(json_extract(body,'$.in'), instr(json_extract(body,'$.in'),':')+1)), '$.in', '$.on') WHERE collection='history.entries' AND deleted=0;
        DELETE FROM docs WHERE collection='history.entries';";
    rusqlite::Connection::open(path).unwrap().execute_batch(sql).unwrap();
}

#[test]
fn all_history_of_0_6_0_is_still_there_and_moves_once() {
    let path = folder().join("madar.db").display().to_string();
    let (al, bo) = (who("alice"), who("bob"));
    let w = World::plain(&path, &[]);
    let p = id(&w.ok(&al, "projects.create", json!({"name": "Wiki"})));
    w.ok(&al, "projects.share", json!({"project": p, "subject": "bob", "level": "editor"}));
    let t = id(&w.ok(&al, "tasks.create", json!({"project": p, "title": "Fix"})));
    let page = id(&w.ok(&al, "knowledge.create", json!({"project": p, "title": "Plan", "body": doc(vec![para("a", "x")])})));
    let label = id(&w.ok(&al, "tasks.labels.create", json!({"project": p, "name": "Red"})));
    w.ok(&al, "tasks.labels.remove", json!({"project": p, "id": label}));
    // more than one step holds
    for n in 0..230 {
        w.ok(&bo, "tasks.update", json!({"project": p, "id": t, "title": format!("Fix {n}")}));
    }
    w.ok(&bo, "discussion.add", json!({"project": p, "task": t, "body": "Look"}));
    w.ok(&bo, "knowledge.update", json!({"project": p, "id": page, "body": doc(vec![para("a", "y")])}));
    w.settle();
    let seen = |w: &World| -> Vec<Value> {
        let mut out = vec![w.ok(&al, "audit.list", json!({"project": p, "limit": 500})), w.ok(&al, "audit.list", json!({"project": p, "limit": 20, "after": 10}))];
        for target in [json!({"type": "tasks.task", "id": t}), json!({"type": "pages.page", "id": page})] {
            let mut ask = json!({"project": p, "target": target, "limit": 100});
            loop {
                let got = w.ok(&al, "timeline.feed", ask.clone());
                ask["before"] = got["next"].clone();
                out.push(got);
                if ask["before"].is_null() {
                    break;
                }
            }
        }
        out
    };
    let before = seen(&w);
    let kinds = before[0].to_string();
    for k in ["projects.created", "projects.shared", "tasks.created", "tasks.updated", "tasks.label_created", "tasks.label_removed", "comments.added", "pages.created", "pages.updated"] {
        assert!(kinds.contains(k), "{k}");
    }
    drop(w);
    as_0_6_0(&path);
    // a comment's entry as 0.6.0 named it, on the task and on nothing at all
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(&format!("
        UPDATE docs SET body=json_set(body,'$.kind','discussion.added','$.data',json('{{\"project\":\"{p}\",\"task\":\"{t}\",\"comment\":{{\"id\":\"c\"}}}}')) WHERE collection='audit.entries' AND json_extract(body,'$.kind')='comments.added';
        UPDATE docs SET body=json_remove(json_set(body,'$.kind','discussion.removed'),'$.data') WHERE collection='audit.entries' AND json_extract(body,'$.kind')='tasks.label_removed';")).unwrap();
    drop(c);
    let kept = Store::open(&path).live("audit.entries").count();
    assert!(kept > 200, "{kept}");

    for start in ["first", "second"] {
        let w = World::plain(&path, &[]);
        let services = w.core.start_services().unwrap();
        w.settle();
        let s = Store::open(&path);
        assert_eq!((s.live("audit.entries").count(), s.live("history.entries").count()), (0, kept), "{start}");
        let on = |kind: &str| s.live("history.entries").find(|(_, r)| r.body["kind"] == kind).unwrap().1.body["on"].clone();
        assert_eq!((on("discussion.added"), on("discussion.removed"), on("tasks.label_created")), (json!(format!("tasks.task:{t}")), json!(format!("projects.project:{p}")), json!(format!("tasks.label:{label}"))), "{start}");
        let after = seen(&w);
        assert_eq!(after.len(), before.len(), "{start}");
        assert_eq!(after[2..], before[2..], "{start}: the timelines");
        let other = |v: &Value| v["entries"].as_array().unwrap().iter().filter(|e| !["comments.added", "discussion.added", "tasks.label_removed", "discussion.removed"].contains(&e["kind"].as_str().unwrap())).cloned().collect::<Vec<_>>();
        assert_eq!(other(&after[0]), other(&before[0]), "{start}");
        services.stop();
        drop(w);
    }
    // work goes on where it was: one more change of the page within the same ten minutes is still the same entry
    let w = World::plain(&path, &[]);
    w.ok(&bo, "knowledge.update", json!({"project": p, "id": page, "body": doc(vec![para("a", "z")])}));
    w.ok(&al, "tasks.create", json!({"project": p, "title": "New"}));
    w.settle();
    assert_eq!(Store::open(&path).live("history.entries").count(), kept + 1);
    // and a project that is deleted takes its history along
    w.ok(&al, "projects.delete", json!({"project": p}));
    w.settle();
    assert_eq!(Store::open(&path).live("history.entries").count(), 0);
}
