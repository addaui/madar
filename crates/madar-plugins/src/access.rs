// SPDX-License-Identifier: Apache-2.0
//! Who may do what with Madar's own items, for the shared question of `@nuah/access` (the point `access.item`). Each plugin answers for the
//! items it keeps; what they have in common is here, since nearly all of it is what somebody may do in a project.
//!
//! A person's right is meant. That a Space switched something off is no right: comments, history, links and exports each hear of that at a
//! point of their own.

use crate::projects;
use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};
use std::collections::HashMap;

/// What somebody may do in a project they may see.
#[derive(Clone, Copy)]
pub struct InProject {
    pub change: bool,
    pub manage: bool,
}

/// The person a question is about: whoever calls, or somebody who is not there.
pub struct Person {
    pub subject: String,
    absent: bool,
    known: HashMap<String, Option<InProject>>,
}

impl Person {
    /// Many items of a question are in one project: it is looked up once.
    pub fn in_project(&mut self, tx: &mut Tx, project: &str) -> Result<Option<InProject>> {
        if let Some(known) = self.known.get(project) {
            return Ok(*known);
        }
        let can = if self.absent {
            projects::grants_of(tx, project, &self.subject)?
        } else {
            // through the Operation, so that somebody whose role on this instance only lets them look may only look
            let got = or_nothing(tx.call("projects.get", json!({"project": project})))?;
            (!got.is_null()).then(|| ids_of(&got["can"]))
        };
        let may = |can: &[String], p: &str| can.iter().any(|c| c == p);
        let level = can.filter(|c| may(c, "projects.read")).map(|c| InProject { change: may(&c, "projects.write"), manage: may(&c, "projects.manage") });
        self.known.insert(project.into(), level);
        Ok(level)
    }
}

/// An item they may see, what else they may do with it, and what it belongs to.
pub fn seen(more: &[(&str, bool)], within: Option<(&str, &str)>) -> Value {
    let mut can = vec!["see"];
    can.extend(more.iter().filter(|(_, yes)| *yes).map(|(what, _)| *what));
    let mut out = json!({"can": can});
    if let Some((kind, id)) = within {
        out["in"] = json!({"type": kind, "id": id});
    }
    out
}

/// Answers for the items of one kind: `one` says it of the item with this id, null when it is missing or not for this person.
pub fn keep(b: &mut Bindings, kind: &'static str, one: fn(&mut Tx, &mut Person, &str) -> Result<Value>) {
    b.provide("access.item", move |tx, i| {
        let items = i["items"].as_array().cloned().unwrap_or_default();
        if items.iter().any(|x| text(x, "type") != kind) {
            return Ok(Value::Null);
        }
        let absent = i["who"].as_str().map(String::from);
        let mut person = Person { absent: absent.is_some(), subject: absent.unwrap_or_else(|| tx.who().subject.clone()), known: HashMap::new() };
        let said = items.iter().map(|x| one(tx, &mut person, text(x, "id"))).collect::<Result<Vec<_>>>()?;
        Ok(json!({"items": said}))
    });
}
