// SPDX-License-Identifier: Apache-2.0
//! `discussion`: comments on Madar's tasks and pages. The comments themselves are kept by `@nuah/comments`, which knows neither: this
//! plugin tells it who may read and write on a task (the point `comments.item`; pages answer for themselves), and lets a project ask for
//! its own by task, page and block.
//!
//! Until 0.6.0 the comments were kept here. `@madar/comments-move` hands them over when Madar starts.

use crate::util::*;
use crate::content::links;
use nuah_kernel::*;
use serde_json::{json, Value};

/// Where comments were kept until 0.6.0. Nothing is written here any more.
pub const COMMENTS: &str = "discussion.comments";
/// How many comments, each with its answers, are handed over in one step.
const STEP: usize = 50;

/// Comments belong to a task or to a page: `("task", id)` or `("page", id)`.
fn target(i: &Value) -> Result<(&'static str, String)> {
    match (i.get("task").and_then(|t| t.as_str()), i.get("page").and_then(|t| t.as_str())) {
        (Some(t), None) => Ok(("task", t.to_string())),
        (None, Some(p)) => Ok(("page", p.to_string())),
        _ => Err(Error::invalid("task", "give either a task or a page")),
    }
}

fn kind_of(field: &str) -> &'static str {
    if field == "task" { "tasks.task" } else { "pages.page" }
}

/// The project the comments on a task or page belong to, as whoever keeps it says: none for one this person cannot see, one of no
/// project, or one whose comments are switched off.
fn project_of(tx: &mut Tx, on: &Value) -> Result<Option<String>> {
    Ok(tx.extension_call("comments.item", json!({"on": on}))?["about"]["project"].as_str().map(String::from))
}

/// The task or page in this project, as `@nuah/comments` names it.
fn asked(tx: &mut Tx, i: &Value) -> Result<Value> {
    let (field, id) = target(i)?;
    let on = json!({"type": kind_of(field), "id": id});
    if project_of(tx, &on)?.as_deref() != i["project"].as_str() {
        return Err(Error::not_found(field));
    }
    Ok(on)
}

/// What a keeper of a project's items tells `@nuah/comments` about one of them: who may do what is what they may do in the project. It is
/// asked through an Operation of a project, so a Space that does not use comments says no here too.
pub fn item(project: &str, field: &str, id: &Value, rights: Result<Value>) -> Result<Value> {
    match rights {
        Ok(r) => Ok(json!({"audience": Audience::scope("projects.members", project), "can": r["can"], "about": {"project": project, field: id}})),
        Err(e) if matches!(e.category, Category::NotFound | Category::Denied | Category::Unsupported) || e.reason.as_deref() == Some("spaces.feature_off") => Ok(Value::Null),
        Err(e) => Err(e),
    }
}

/// A comment as a project sees it.
fn view(project: &Value, c: &Value) -> Value {
    let id = |field: &str| if text(&c["on"], "type") == kind_of(field) { c["on"]["id"].clone() } else { Value::Null };
    let mut v = c.clone();
    v["project"] = project.clone();
    v["task"] = id("task");
    v["page"] = id("page");
    v["block"] = c["place"].clone();
    for k in ["on", "place"] {
        v.as_object_mut().expect("a comment").remove(k);
    }
    v
}

/// The reasons keep the names a project's callers know.
fn ours(e: Error) -> Error {
    match e.reason.as_deref() {
        Some("comments.bad_parent") => Error::reason(Category::Invalid, "discussion.bad_parent", "Replies go to a top-level comment of the same task or page"),
        Some("comments.not_yours") => Error::reason(Category::Denied, "discussion.not_yours", "Only the author or the project owner can remove a comment"),
        _ => e,
    }
}

pub struct Discussion;

const DISCUSSION_FILES: &[(&str, &[u8])] = include!("../browser/discussion/files.rs");

impl Plugin for Discussion {
    /// What it points at that the schema cannot mark.
    fn references(&self, collection: &str, body: &Value) -> Vec<Reference> {
        let mut out = vec![];
        if collection == COMMENTS {
            for k in ["body"] {
                links::of_text(&body[k], &mut out);
            }
        }
        out
    }
    fn browser_files(&self) -> &'static [(&'static str, &'static [u8])] {
        DISCUSSION_FILES
    }
    fn manifest(&self) -> Manifest {
        let pr = json!({"type":"string"});
        let mine = json!({"type":"projects.project","id":"project"});
        manifest_stoppable(json!({
            "id": "@madar/discussion", "version": "0.6.0", "name": "Discussion", "namespaces": ["discussion"],
            "description": "Comments on tasks and pages with threads (one level of replies), and updates",
            "provides": [{"extension_point": "comments.item"}, {"extension_point": "timeline.source", "optional": true}, {"extension_point": "editor.element", "optional": true, "data": {"kinds": []}}],
            "requires": {"plugins": ["@madar/projects", "@madar/tasks", "@nuah/comments"], "extension_points": ["comments.item@^1"],
                "capabilities": ["emit", "call:@madar/projects:projects.get",
                    "call:@nuah/comments:comments.add", "call:@nuah/comments:comments.list", "call:@nuah/comments:comments.counts", "call:@nuah/comments:comments.remove", "call:@nuah/comments:comments.import"]},
            // comments on a block, as a margin action, when an editor is on (ADR 0094)
            "browser": {"editor.element": "index.js"},
            "data": {"schema": schema(include_str!("../schema/discussion.json")), "reads": {"tasks.tasks": ["project"]}},
            "permissions": {"discussion.move": {"description": "Hand the comments kept here over to @nuah/comments", "default": ["plugin:@madar/comments-move"]}},
            "events": {"discussion.removed": {}},
            "operations": {
                "discussion.add": {"kind": "command", "description": "Write a comment or an update on a task", "permission": "projects.write", "resource": mine,
                    "reasons": {"discussion.bad_parent": "Replies go to a top-level comment of the same task"},
                    "input": {"type":"object","required":["project","body"],"properties":{"project":pr,"task":pr,"page":pr,"block":{"type":"string","minLength":1,"maxLength":40},"body":{"type":["string","object"]},"kind":{"enum":["comment","update"]},"parent":{"type":["string","null"]}},"additionalProperties":false},
                    "output": {"type":"object","required":["id","body"]}},
                "discussion.list": {"kind": "query", "description": "The comments on a task or page; roots only with roots=true, or the replies of one thread with parent", "permission": "projects.read", "resource": mine,
                    "input": {"type":"object","required":["project"],"properties":{"project":pr,"task":pr,"page":pr,"block":{"type":"string","minLength":1,"maxLength":40},"roots":{"type":"boolean"},"parent":pr,"before":{"type":"integer"},"after":{"type":"string","maxLength":200,"description":"`next` of the page before"},"limit":{"type":"integer","minimum":1,"maximum":500}},"additionalProperties":false},
                    "output": {"type":"object","required":["comments"],"properties":{"comments":{"type":"array"},"next":{"type":["string","null"]}}}},
                "discussion.block_counts": {"kind": "query", "description": "How many threads each block of a page has", "permission": "projects.read", "resource": mine,
                    "input": {"type":"object","required":["project","page"],"properties":{"project":pr,"page":pr},"additionalProperties":false},
                    "output": {"type":"object","required":["counts"]}},
                "discussion.remove": {"kind": "command", "output": {"type":"object"}, "description": "Remove a comment (its author or the project's owner)", "permission": "projects.write", "resource": mine,
                    "reasons": {"discussion.not_yours": "Only the author or the project owner can remove a comment"},
                    "input": {"type":"object","required":["project","id"],"properties":{"project":pr,"id":pr},"additionalProperties":false}},
                "discussion.rights": {"kind": "query", "description": "What you may do with the comments of a project (asked before any comment is read or written)", "permission": "projects.read", "resource": mine,
                    "input": {"type":"object","required":["project"],"properties":{"project":pr},"additionalProperties":false},
                    "output": {"type":"object","required":["can"],"properties":{"can":{"type":"array","items":{"type":"string","enum":["write","manage"]}}}}},
                "discussion.move": {"kind": "command", "description": "Hand some of the comments kept here over to @nuah/comments, as they are; asked again until none is left", "permission": "discussion.move",
                    "input": {"type":"object","additionalProperties":false}, "output": {"type":"object","required":["moved","left"],"properties":{"moved":{"type":"integer"},"left":{"type":"integer"}}}}
            }
        }), "discussion.")
    }

    fn bind(&self, b: &mut Bindings) {
        b.op("discussion.add", |tx, i| {
            let on = asked(tx, &i)?;
            let mut ask = json!({"on": on, "body": i["body"], "kind": i["kind"].as_str().unwrap_or("comment"), "parent": i["parent"]});
            if let Some(b) = i["block"].as_str() {
                if text(&on, "type") != "pages.page" {
                    return Err(Error::invalid("block", "a block belongs to a page"));
                }
                ask["place"] = json!(b);
            }
            let c = tx.call("comments.add", ask).map_err(ours)?;
            tx.metrics().inc("madar_comments_added_total", &[], 1.0);
            Ok(view(&i["project"], &c))
        });
        b.op("discussion.list", |tx, i| {
            let mut ask = json!({"on": asked(tx, &i)?});
            for (theirs, ours) in [("roots", "roots"), ("parent", "parent"), ("place", "block"), ("before", "before"), ("after", "after"), ("limit", "limit")] {
                if !i[ours].is_null() {
                    ask[theirs] = i[ours].clone();
                }
            }
            let got = tx.call("comments.list", ask)?;
            Ok(json!({"comments": got["comments"].as_array().into_iter().flatten().map(|c| view(&i["project"], c)).collect::<Vec<_>>(), "next": got["next"]}))
        });
        b.op("discussion.block_counts", |tx, i| {
            let on = asked(tx, &i)?;
            tx.call("comments.counts", json!({"on": on}))
        });
        b.op("discussion.remove", |tx, i| {
            let gone = tx.call("comments.remove", json!({"id": i["id"]})).map_err(ours)?;
            // one of another project is not one of this project: refusing undoes the removal
            if project_of(tx, &gone["on"])?.as_deref() != i["project"].as_str() {
                return Err(Error::not_found("comment"));
            }
            Ok(json!({}))
        });
        b.op("discussion.rights", |tx, i| {
            let can = tx.call("projects.get", json!({"project": i["project"]}))?["can"].clone();
            let may = |p: &str| can.as_array().is_some_and(|c| c.iter().any(|x| x == p));
            let can: Vec<&str> = [("projects.write", "write"), ("projects.manage", "manage")].iter().filter(|(p, _)| may(p)).map(|(_, c)| *c).collect();
            Ok(json!({"can": can}))
        });
        b.provide("comments.item", |tx, i| {
            let on = &i["on"];
            if text(on, "type") != "tasks.task" {
                return Ok(Value::Null);
            }
            let Some(project) = tx.get("tasks.tasks", text(on, "id"))?.and_then(|d| d.body["project"].as_str().map(String::from)) else { return Ok(Value::Null) };
            let rights = tx.call("discussion.rights", json!({"project": project}));
            item(&project, "task", &on["id"], rights)
        });
        // The timeline asks every source for its newest items before a moment (ADR 0024).
        b.provide("timeline.source", |tx, i| {
            let on = json!({"type": i["target"]["type"], "id": i["target"]["id"]});
            if project_of(tx, &on)?.as_deref() != i["project"].as_str() {
                return Ok(json!({"items": []}));
            }
            let mut ask = json!({"on": on, "roots": true, "newest": true, "limit": i["limit"].as_u64().unwrap_or(30)});
            for k in ["before", "tie"] {
                if !i[k].is_null() {
                    ask[k] = i[k].clone();
                }
            }
            let got = tx.call("comments.list", ask)?;
            Ok(json!({"items": got["comments"].as_array().into_iter().flatten().map(|c| json!({"at": c["at"], "source": "discussion", "kind": c["kind"], "block": c["place"], "id": c["id"], "actor": c["author"],
                "actor_display": c["author_display"], "body": c["body"], "reply_count": c["reply_count"], "participants": c["participants"]})).collect::<Vec<_>>()}))
        });
        b.op("discussion.move", |tx, _| {
            let mut going = tx.query(COMMENTS, &Query::new().eq("parent", Value::Null).limit(STEP))?.items;
            for r in going.clone() {
                going.extend(all(tx, COMMENTS, Query::new().eq("parent", r.id.as_str()))?);
            }
            if going.is_empty() {
                // an answer whose comment is gone stands by itself
                going = tx.query(COMMENTS, &Query::new().limit(STEP))?.items;
                going.iter_mut().for_each(|d| d.body["parent"] = Value::Null);
            }
            let as_told: Vec<Value> = going.iter().map(handed_over).collect::<Result<_>>()?;
            for some in as_told.chunks(1000) {
                tx.call("comments.import", json!({"comments": some}))?;
            }
            for (d, c) in going.iter().zip(&as_told) {
                tx.delete(COMMENTS, &d.id)?;
                if d.body["body"].is_object() {
                    // what its text shows is held by the comment in its new place from now on
                    let to = serde_json::from_value(c["audience"].clone()).map_err(|e| Error::internal(e.to_string()))?;
                    tx.emit("discussion.removed", to, json!({"project": d.body["project"], "comment": d.id, "cascade": true, "refs": {"from": {"type": "discussion.comment", "id": d.id}, "title": "", "to": []}}))?;
                }
            }
            Ok(json!({"moved": going.len(), "left": tx.count(COMMENTS, &[])?}))
        });
    }
}

/// A comment kept here, as `@nuah/comments` takes it.
fn handed_over(d: &Doc) -> Result<Value> {
    let b = &d.body;
    let (field, id) = target(b).map_err(|_| Error::internal(format!("the comment {} is on nothing", d.id)))?;
    let project = text(b, "project");
    let mut c = json!({"id": d.id, "on": {"type": kind_of(field), "id": id}, "place": b["block"], "about": {"project": project, field: id}, "audience": Audience::scope("projects.members", project)});
    for k in ["kind", "parent", "body", "author", "author_display", "at", "reply_count", "last_reply_at", "participants"] {
        if !b[k].is_null() {
            c[k] = b[k].clone();
        }
    }
    Ok(c)
}

/// Hands the comments Madar kept until 0.6.0 over to `@nuah/comments` when Madar starts, before anyone can open it. It has nothing to do
/// afterwards, and goes once no older instance is left to bring up to date.
pub struct CommentsMove;

struct Moving(String);
impl Service for Moving {
    fn stop(self: Box<Self>) {}
    fn health_probe(&self) -> Option<HealthProbe> {
        let why = self.0.clone();
        Some(std::sync::Arc::new(move || (false, why.clone())))
    }
}

impl Plugin for CommentsMove {
    fn manifest(&self) -> Manifest {
        manifest(json!({
            "id": "@madar/comments-move", "version": "0.1.0", "name": "Comments of older versions", "namespaces": ["comments-move"],
            "description": "Brings the comments of an older Madar to where they are kept now",
            "requires": {"capabilities": ["serve"]},
            "imports": {"older": {"plugin": "@madar/discussion", "version": ">=0.6, <1", "operations": ["discussion.move"], "optional": true}}
        }))
    }
    fn serve(&self, ctx: ServiceContext) -> Result<Option<Box<dyn Service>>> {
        if !ctx.core.plugin_ids().iter().any(|p| p == "@madar/discussion") {
            return Ok(None);
        }
        let mut moved = 0;
        loop {
            match ctx.core.call_as_self("discussion.move", json!({})) {
                Ok(r) => {
                    moved += r["moved"].as_u64().unwrap_or(0);
                    if r["left"] == 0 {
                        break;
                    }
                }
                // what was not handed over is still where it was, and the next start goes on
                Err(e) => {
                    let why = format!("the comments of an older version were not all moved: {}", e.message);
                    ctx.core.log(telemetry::Level::Error, "@madar/comments-move", "comments.move_failed", json!({"moved": moved, "error": e.message}));
                    return Ok(Some(Box::new(Moving(why))));
                }
            }
        }
        if moved > 0 {
            ctx.core.log(telemetry::Level::Info, "@madar/comments-move", "comments.moved", json!({"moved": moved}));
        }
        Ok(None)
    }
}
