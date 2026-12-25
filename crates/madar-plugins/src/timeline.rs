// SPDX-License-Identifier: Apache-2.0
//! `timeline`: what happened to a task or a page and what was said on it, newest first, asked for through its project (ADR 0024). The feed
//! itself is made by `@nuah/activity`, which knows neither: every plugin with something to tell answers there, and decides who may see it.

use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};

/// A line as a project sees it, with the names its callers know; nothing for one that says it is of another project.
fn view(project: &str, x: &Value) -> Option<Value> {
    if x["about"]["project"].as_str().or(x["in"]["id"].as_str()).is_some_and(|p| p != project) {
        return None;
    }
    let mut v = x.clone();
    let o = v.as_object_mut()?;
    let place = o.remove("place");
    for k in ["on", "in", "about"] {
        o.remove(k);
    }
    match text(x, "source") {
        "comments" => {
            o.insert("source".into(), json!("discussion"));
            o.insert("block".into(), place.unwrap_or(Value::Null));
        }
        "history" => {
            o.insert("source".into(), json!("audit"));
        }
        _ => {}
    }
    Some(v)
}

pub struct Timeline;
impl Plugin for Timeline {
    fn manifest(&self) -> Manifest {
        manifest_switchable(json!({
            "id": "@madar/timeline", "version": "0.2.0", "name": "Timeline", "namespaces": ["timeline"],
            "description": "One feed about a task or page: comments, updates and (for owners) history, newest first",
            "requires": {"plugins": ["@madar/projects", "@nuah/activity"], "capabilities": ["call:@nuah/activity:activity.feed"]},
            "operations": {
                "timeline.feed": {"kind": "query", "description": "The newest items about a task or page; pass `next` as `before` for older ones (a time works too)",
                    "permission": "projects.read", "resource": {"type":"projects.project","id":"project"},
                    "input": {"type":"object","required":["project","target"],"properties":{"project":{"type":"string"},
                        "target":{"type":"object","required":["type","id"],"properties":{"type":{"enum":["tasks.task","pages.page"]},"id":{"type":"string"}},"additionalProperties":false},
                        "before":{"type":["integer","string"],"maxLength":200},"limit":{"type":"integer","minimum":1,"maximum":100}},"additionalProperties":false},
                    "output": {"type":"object","required":["items"]}}
            }
        }), "timeline.", "Timeline", 10)
    }
    fn bind(&self, b: &mut Bindings) {
        bind_switchable(b);
        b.op("timeline.feed", |tx, i| {
            let project = text(&i, "project");
            let mut ask = json!({"on": i["target"], "in": {"type": "projects.project", "id": project}});
            for k in ["before", "limit"] {
                if !i[k].is_null() {
                    ask[k] = i[k].clone();
                }
            }
            let got = match tx.call("activity.feed", ask) {
                // the project may be read, and there is nothing to tell
                Err(e) if e.category == Category::NotFound => return Ok(json!({"items": [], "next": null})),
                got => got?,
            };
            Ok(json!({"items": got["items"].as_array().into_iter().flatten().filter_map(|x| view(project, x)).collect::<Vec<_>>(), "next": got["next"]}))
        });
    }
}
