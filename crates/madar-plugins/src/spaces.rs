// SPDX-License-Identifier: Apache-2.0
//! `spaces` ([ADR 0083], building [ADR 0049]): a Space is a group of projects with members and roles. A project is in exactly one
//! Space and takes its members from it. This plugin owns the Spaces and who is in them, and answers for the resource `spaces.space` and
//! the Scope `spaces.members`; `projects` reads its collections to work out a person's access to a project.
//!
//! Every person also has the **personal Space**, id `default`. It is not stored: it has one member, its person, and cannot be renamed,
//! shared or deleted.
//!
//! [ADR 0049]: https://docs.addaui.com/nuah/adr/0049-a-space-is-the-shared-unit-with-members-and-projects-inherit-them-it-replaces-workspaces/
//! [ADR 0083]: https://docs.addaui.com/nuah/adr/0083-the-space-is-built-as-a-plugin-with-three-roles-the-personal-space-is-implicit-and-projects-take-their-members-from-it/

use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};

pub const SPACES: &str = "spaces.spaces";
pub const SPACE_MEMBERS: &str = "spaces.members";
/// The id of every person's own Space.
pub const PERSONAL: &str = "default";
/// How many Spaces one person may create when the setting `max_per_person` is not set.
pub const MAX_SPACES: u64 = 20;

/// The features a Space can switch ([ADR 0082]): the plugin, the prefix of its operations that name a project, and what people call it. Only features that
/// work through project operations are listed, because those are what the Core can refuse in a Space; block-level features come later.
///
/// [ADR 0082]: https://docs.addaui.com/nuah/adr/0082-a-space-uses-only-the-feature-plugins-its-admin-switches-on-from-those-the-instance-allows-people-keep-only-preferences/
pub const SCOPED: &[(&str, &str, &str)] = &[
    ("@madar/tasks", "tasks", "Tasks"),
    ("@madar/discussion", "discussion", "Comments"),
    ("@madar/pages", "knowledge", "Pages of a project"),
    ("@madar/audit", "audit", "History"),
    ("@madar/export", "export", "Export"),
    ("@madar/timeline", "timeline", "Timeline"),
];

/// The features the instance lets Spaces use: the setting `allowed_features`, or all of them when it is empty.
fn allowed(settings: &Value) -> Vec<&'static str> {
    let list: Vec<&str> = settings.get("allowed_features").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    SCOPED.iter().map(|(id, _, _)| *id).filter(|id| list.is_empty() || list.contains(id)).collect()
}

/// Which features a stored Space uses: its own list, or every allowed one when the admin never chose.
fn enabled(space: &Doc, settings: &Value) -> Vec<String> {
    let allowed = allowed(settings);
    match space.body.get("features").and_then(|f| f.as_array()) {
        Some(list) => list.iter().filter_map(|x| x.as_str()).filter(|x| allowed.contains(x)).map(String::from).collect(),
        None => allowed.iter().map(|s| s.to_string()).collect(),
    }
}

pub fn member_id(space: &str, subject: &str) -> String {
    format!("{space}:{subject}")
}

/// The role a person holds in a stored Space: `admin`, `member` or `viewer`; `None` when they are not in it or it does not exist.
fn role_with(get: &dyn Fn(&str, &str) -> Result<Option<Doc>>, space: &str, subject: &str) -> Result<Option<String>> {
    if get(SPACES, space)?.is_none_or(|d| d.deleted) {
        return Ok(None);
    }
    Ok(get(SPACE_MEMBERS, &member_id(space, subject))?.filter(|d| !d.deleted).map(|d| text(&d.body, "access_level").to_string()))
}

/// [`role_with`] for the read-only handle a resource or Scope gets.
pub fn role_in(db: &dyn DbRead, space: &str, subject: &str) -> Result<Option<String>> {
    role_with(&|c, i| db.get(c, i), space, subject)
}

/// [`role_with`] for an Operation.
pub fn role_in_tx(tx: &Tx, space: &str, subject: &str) -> Result<Option<String>> {
    role_with(&|c, i| tx.get(c, i), space, subject)
}

/// What a project's level is for a Space role: the Space's admin owns the project, a member edits it, a viewer reads it.
pub fn level_for(role: &str) -> &'static str {
    match role {
        "admin" => "owner",
        "member" => "editor",
        _ => "viewer",
    }
}

fn grants(role: &str) -> Vec<String> {
    let all: &[&str] = match role {
        "admin" => &["spaces.read", "spaces.write", "spaces.manage"],
        "member" => &["spaces.read", "spaces.write"],
        _ => &["spaces.read"],
    };
    all.iter().map(|s| s.to_string()).collect()
}

/// Is this Space a stored one the caller is in, with this role at least? (For the operations that name a Space as an input.)
fn require_role(tx: &Tx, space: &str, wants: &[&str]) -> Result<()> {
    let me = tx.who().subject.clone();
    match tx.get(SPACE_MEMBERS, &member_id(space, &me))? {
        Some(m) if tx.get(SPACES, space)?.is_some() && wants.contains(&text(&m.body, "access_level")) => Ok(()),
        Some(_) => Err(Error::denied("spaces.manage")),
        None => Err(Error::not_found("space")),
    }
}

fn admins(tx: &Tx, space: &str) -> Result<usize> {
    Ok(all(tx, SPACE_MEMBERS, Query::new().eq("space", space).eq("access_level", "admin"))?.len())
}

/// The caller's Spaces that switched a feature off, as `spaces.list` tells it. For lists that cross projects: the Core guards an Operation
/// that names a project, and these name none.
pub fn without(tx: &mut Tx, feature: &str) -> Result<std::collections::BTreeSet<String>> {
    let mine = tx.call("spaces.list", json!({}))?;
    Ok(mine["spaces"].as_array().into_iter().flatten().filter(|s| ids_of(&s["off"]).iter().any(|f| f == feature)).map(|s| text(s, "id").to_string()).collect())
}

pub struct Spaces;

impl Plugin for Spaces {
    fn manifest(&self) -> Manifest {
        let name = json!({"type":"string","minLength":1,"maxLength":60});
        let role = json!({"enum":["admin","member","viewer"]});
        let space = json!({"type":"object","required":["space"],"properties":{"space":{"type":"string"}},"additionalProperties":false});
        let reasons = json!({
            "spaces.last_admin": "A Space keeps at least one admin; make someone else an admin first",
            "spaces.not_empty": "It still holds projects. Move them elsewhere, or delete the Space together with them",
            "spaces.too_many": "You have reached the number of Spaces one person may create",
            "spaces.no_such_person": "Nobody signs in under that username"
        });
        manifest(json!({
            "id": "@madar/spaces", "version": "0.3.0", "name": "Spaces", "namespaces": ["spaces"],
            "description": "Spaces: groups of projects with members and roles; every person also has their own",
            // Spaces and projects need each other: a project is in a Space, and which one it is in says whose rules hold (`data.reads` below)
            "requires": {"plugins": ["@madar/projects"], "capabilities": ["emit"]},
            "provides": [{"extension_point": "sharing.item", "optional": true, "data": {"types": ["spaces.space"], "ends": [{"kind": "spaces.deleted", "type": "spaces.space", "path": "space"}]}}],
            // deleting a Space with everything in it
            "imports": {"projects": {"plugin": "@madar/projects", "version": ">=0.3, <1", "operations": ["projects.delete"], "optional": true}},
            "settings_schema": {"type": "object", "additionalProperties": false, "properties": {
                "max_per_person": {"type": "integer", "minimum": 1, "maximum": 1000, "default": 20, "title": "Spaces one person may create", "x-tier": "owner", "x-apply": "live",
                    "description": "How many Spaces each person may start. Spaces others invited them to do not count."},
                "allowed_features": {"type": "array", "items": {"enum": ["@madar/tasks", "@madar/discussion", "@madar/pages", "@madar/audit", "@madar/export", "@madar/timeline"]},
                    "title": "Features a Space may use", "x-tier": "owner", "x-apply": "live",
                    "description": "A Space admin can switch these on or off for the Space. Leave empty to allow all of them."}}},
            "data": {"schema": schema(include_str!("../schema/spaces.json")), "reads": {"projects.projects": ["space"]}},
            "permissions": {
                "spaces.create": {"description": "Start a Space", "default": ["admin", "member"]},
                "spaces.read": {"description": "See a Space and who is in it", "default": ["admin", "member", "viewer"]},
                "spaces.write": {"description": "Create and edit projects in a Space", "default": ["admin", "member"]},
                "spaces.manage": {"description": "Rename, share and delete a Space", "default": ["admin", "member"]}
            },
            "hooks": [{"stage": "before", "on": "tasks.*", "handler": "spaces.guard", "access": {"reads": ["project"], "veto": true}, "reasons": {"spaces.feature_off": "This feature is switched off in the Space"}},
                {"stage": "before", "on": "discussion.*", "handler": "spaces.guard", "access": {"reads": ["project"], "veto": true}, "reasons": {"spaces.feature_off": "This feature is switched off in the Space"}},
                {"stage": "before", "on": "knowledge.*", "handler": "spaces.guard", "access": {"reads": ["project"], "veto": true}, "reasons": {"spaces.feature_off": "This feature is switched off in the Space"}},
                {"stage": "before", "on": "audit.*", "handler": "spaces.guard", "access": {"reads": ["project"], "veto": true}, "reasons": {"spaces.feature_off": "This feature is switched off in the Space"}},
                {"stage": "before", "on": "export.*", "handler": "spaces.guard", "access": {"reads": ["project"], "veto": true}, "reasons": {"spaces.feature_off": "This feature is switched off in the Space"}},
                {"stage": "before", "on": "timeline.*", "handler": "spaces.guard", "access": {"reads": ["project"], "veto": true}, "reasons": {"spaces.feature_off": "This feature is switched off in the Space"}}],
            "resources": ["spaces.space"], "scopes": ["spaces.members"],
            "events": {"spaces.created": {}, "spaces.updated": {}, "spaces.deleted": {}, "spaces.shared": {}, "spaces.unshared": {}},
            "operations": {
                "spaces.list": {"kind": "query", "description": "Your Spaces: your own first, then the ones you are in, with your role", "output": crate::schemas::spaces()},
                "spaces.create": {"kind": "command", "permission": "spaces.create", "description": "Start a Space; you become its admin", "reasons": reasons,
                    "input": {"type":"object","required":["name"],"properties":{"name":name},"additionalProperties":false}, "output": crate::schemas::space()},
                "spaces.rename": {"kind": "command", "permission": "spaces.manage", "resource": {"type":"spaces.space","id":"space"}, "description": "Rename a Space",
                    "input": {"type":"object","required":["space","name"],"properties":{"space":{"type":"string"},"name":name},"additionalProperties":false}, "output": crate::schemas::space()},
                "spaces.delete": {"kind": "command", "permission": "spaces.manage", "resource": {"type":"spaces.space","id":"space"}, "description": "Delete a Space. While it holds projects the call is refused and says how many; with `cascade` it deletes them and everything in them too.", "reasons": reasons,
                    "input": {"type":"object","required":["space"],"properties":{"space":{"type":"string"},"cascade":{"type":"boolean"}},"additionalProperties":false}, "output": crate::schemas::done()},
                "spaces.members": {"kind": "query", "permission": "spaces.read", "resource": {"type":"spaces.space","id":"space"}, "description": "Who is in a Space, and their role",
                    "input": space, "output": crate::schemas::space_members()},
                "spaces.share": {"kind": "command", "permission": "spaces.manage", "resource": {"type":"spaces.space","id":"space"}, "description": "Add someone to a Space, or change their role", "reasons": reasons,
                    "input": {"type":"object","required":["space","role"],"properties":{"space":{"type":"string"},"username":{"type":"string","minLength":1,"maxLength":200,"description":"The username the person signs in with"},"subject":{"type":"string","minLength":1,"maxLength":200,"description":"Their stable id, when you already have it"},"role":role},"additionalProperties":false},
                    "output": crate::schemas::done()},
                "spaces.unshare": {"kind": "command", "permission": "spaces.manage", "resource": {"type":"spaces.space","id":"space"}, "description": "Take someone out of a Space", "reasons": reasons,
                    "input": {"type":"object","required":["space","subject"],"properties":{"space":{"type":"string"},"subject":{"type":"string"}},"additionalProperties":false}, "output": crate::schemas::done()},
                "spaces.features": {"kind": "query", "permission": "spaces.read", "resource": {"type":"spaces.space","id":"space"}, "description": "The features a Space can switch, with whether the instance allows each and whether the Space uses it",
                    "input": space, "output": crate::schemas::space_features()},
                "spaces.set_features": {"kind": "command", "permission": "spaces.manage", "resource": {"type":"spaces.space","id":"space"}, "description": "Choose which of the allowed features the Space uses (an admin's call; it applies to every member)", "reasons": reasons,
                    "input": {"type":"object","required":["space","features"],"properties":{"space":{"type":"string"},"features":{"type":"array","items":{"type":"string"}}},"additionalProperties":false}, "output": crate::schemas::space_features()},
                "spaces.leave": {"kind": "command", "permission": "spaces.read", "resource": {"type":"spaces.space","id":"space"}, "description": "Leave a Space", "reasons": reasons,
                    "input": space, "output": crate::schemas::done()}
            }
        }))
    }

    fn bind(&self, b: &mut Bindings) {
        b.resource("spaces.space", |db, who, id| {
            if id == PERSONAL {
                return Ok(None);
            }
            Ok(role_in(db, id, &who.subject)?.map(|r| grants(&r)))
        });
        b.scope("spaces.members", |db, id, subject| Ok(role_in(db, id, subject)?.is_some()));

        // A Space as a website. It belongs to the Space and its admins, not to who made it, so it stays when that person leaves. What it
        // shows are pages, and who keeps those answers for them.
        b.provide("sharing.item", |tx, i| {
            let space = text(&i["on"], "id");
            if text(&i["on"], "type") != "spaces.space" {
                return Ok(Value::Null);
            }
            let Some(d) = tx.get(SPACES, space)? else { return Ok(Value::Null) };
            Ok(match (text(&i, "ask"), role_in_tx(tx, space, text(&i, "by"))?.as_deref()) {
                ("stands", _) => json!({}),
                ("may", Some("admin")) => json!({"title": d.body["name"], "can": ["share", "manage", "see"], "one": true}),
                ("may", Some(_)) => json!({"title": d.body["name"], "can": ["see"]}),
                _ => Value::Null,
            })
        });

        b.op("spaces.list", |tx, _| {
            let me = tx.who().subject.clone();
            let mut out = vec![json!({"id": PERSONAL, "name": "My Space", "builtin": true, "role": "admin"})];
            let mut mine = vec![];
            let settings = tx.settings();
            for m in all(tx, SPACE_MEMBERS, Query::new().eq("subject", me.as_str()))? {
                if let Some(s) = tx.get(SPACES, text(&m.body, "space"))? {
                    let on = enabled(&s, &settings);
                    let off: Vec<&str> = SCOPED.iter().map(|(f, _, _)| *f).filter(|f| !on.iter().any(|o| o == f)).collect();
                    mine.push(json!({"id": s.id, "name": s.body["name"], "builtin": false, "role": m.body["access_level"], "off": off}));
                }
            }
            mine.sort_by(|a, b| text(a, "name").to_lowercase().cmp(&text(b, "name").to_lowercase()));
            out.extend(mine);
            Ok(json!({"spaces": out}))
        });
        b.op("spaces.create", |tx, i| {
            let me = tx.who().subject.clone();
            let limit = tx.settings().get("max_per_person").and_then(|v| v.as_u64()).unwrap_or(MAX_SPACES);
            if tx.count(SPACES, &[Cond { field: "created_by".into(), op: Cmp::Eq, value: json!(me) }])? >= limit {
                return Err(Error::reason(Category::Invalid, "spaces.too_many", "You have reached the number of Spaces one person may create"));
            }
            let s = tx.create(SPACES, json!({"name": i["name"], "created_by": me}))?;
            tx.put(SPACE_MEMBERS, &member_id(&s.id, &me), json!({"space": s.id, "subject": me, "access_level": "admin", "display": tx.who().display}), Expect::Absent)?;
            tx.emit("spaces.created", Audience::scope("spaces.members", &s.id), json!({"space": s.id, "name": s.body["name"]}))?;
            Ok(json!({"id": s.id, "name": s.body["name"], "builtin": false, "role": "admin"}))
        });
        b.op("spaces.rename", |tx, i| {
            let id = text(&i, "space");
            require_role(tx, id, &["admin"])?;
            let s = tx.get(SPACES, id)?.ok_or_else(|| Error::not_found("space"))?;
            let mut body = s.body.clone();
            body["name"] = i["name"].clone();
            tx.put(SPACES, id, body.clone(), Expect::Rev(s.rev))?;
            tx.emit("spaces.updated", Audience::scope("spaces.members", id), json!({"space": id, "name": body["name"]}))?;
            Ok(json!({"id": id, "name": body["name"], "builtin": false, "role": "admin"}))
        });
        b.op("spaces.delete", |tx, i| {
            let id = text(&i, "space");
            require_role(tx, id, &["admin"])?;
            let held = all(tx, "projects.projects", Query::new().eq("space", id))?;
            if !held.is_empty() {
                if i["cascade"] != true {
                    return Err(Error::reason(Category::Conflict, "spaces.not_empty", &format!("It holds {} project{}. Move them elsewhere, or delete the Space together with them.", held.len(), if held.len() == 1 { "" } else { "s" })));
                }
                // the admin of a Space owns its projects, so the ordinary delete (with its cleanup) is allowed
                for p in held {
                    tx.import("projects", "projects.delete", json!({"project": p.id}))?;
                }
            }
            let members = all(tx, SPACE_MEMBERS, Query::new().eq("space", id))?;
            // the members are removed in this very request, so each is told directly instead of through the Scope
            for m in members {
                tx.emit("spaces.deleted", Audience::subject(text(&m.body, "subject")), json!({"space": id}))?;
                tx.delete(SPACE_MEMBERS, &m.id)?;
            }
            tx.delete(SPACES, id)?;
            Ok(json!({}))
        });
        b.op("spaces.members", |tx, i| {
            let id = text(&i, "space");
            let rows = all(tx, SPACE_MEMBERS, Query::new().eq("space", id).asc("subject"))?;
            let rows: Vec<Value> = rows.iter().map(|d| json!({"subject": d.body["subject"], "role": d.body["access_level"], "display": d.body["display"]})).collect();
            Ok(json!({"members": rows}))
        });
        b.op("spaces.share", |tx, i| {
            let (id, role) = (text(&i, "space"), text(&i, "role"));
            require_role(tx, id, &["admin"])?;
            let (who, display) = match (i["username"].as_str(), i["subject"].as_str()) {
                (Some(name), _) => {
                    let p = tx.find_person(name)?.ok_or_else(|| Error::reason(Category::NotFound, "spaces.no_such_person", "Nobody signs in under that username"))?;
                    (p.subject, Some(p.display))
                }
                (None, Some(subject)) => (subject.to_string(), None),
                (None, None) => return Err(Error::invalid("username", "give the username of the person, or their subject")),
            };
            let mid = member_id(id, &who);
            let existing = tx.get(SPACE_MEMBERS, &mid)?;
            if existing.as_ref().is_some_and(|d| text(&d.body, "access_level") == "admin") && role != "admin" && admins(tx, id)? <= 1 {
                return Err(Error::reason(Category::Conflict, "spaces.last_admin", "A Space keeps at least one admin; make someone else an admin first"));
            }
            let expect = existing.as_ref().map(|d| Expect::Rev(d.rev)).unwrap_or(Expect::Absent);
            let display = display.or_else(|| existing.as_ref().and_then(|d| d.body["display"].as_str().map(String::from)));
            tx.put(SPACE_MEMBERS, &mid, json!({"space": id, "subject": who, "access_level": role, "display": display}), expect)?;
            tx.emit("spaces.shared", Audience::scope("spaces.members", id), json!({"space": id, "subject": who, "role": role, "by": tx.who().subject}))?;
            Ok(json!({}))
        });
        b.op("spaces.unshare", |tx, i| {
            let id = text(&i, "space");
            require_role(tx, id, &["admin"])?;
            remove(tx, id, text(&i, "subject"))
        });
        b.op("spaces.features", |tx, i| features_of(tx, text(&i, "space")));
        b.op("spaces.set_features", |tx, i| {
            let id = text(&i, "space");
            require_role(tx, id, &["admin"])?;
            let s = tx.get(SPACES, id)?.ok_or_else(|| Error::not_found("space"))?;
            let ok = allowed(&tx.settings());
            let mut chosen: Vec<String> = i["features"].as_array().cloned().unwrap_or_default().iter().filter_map(|x| x.as_str().map(String::from)).collect();
            chosen.sort();
            chosen.dedup();
            if let Some(bad) = chosen.iter().find(|c| !ok.contains(&c.as_str())) {
                return Err(Error::invalid("features", &format!("{bad} is not a feature this instance lets Spaces use")));
            }
            let mut body = s.body.clone();
            body["features"] = json!(chosen);
            tx.put(SPACES, id, body, Expect::Rev(s.rev))?;
            tx.emit("spaces.updated", Audience::scope("spaces.members", id), json!({"space": id, "features": chosen}))?;
            features_of(tx, id)
        });
        // A project operation of a feature the project's Space does not use is refused (ADR 0082). Only a member of the Space is told: anyone else gets
        // what they would have got anyway, so the refusal cannot show them that a project or a Space exists.
        b.before("spaces.guard", |tx, op, input| {
            let Some(project) = input.get("project").and_then(|p| p.as_str()) else { return Ok(()) };
            let Some((plugin, _, label)) = SCOPED.iter().find(|(_, prefix, _)| op.strip_prefix(prefix).is_some_and(|r| r.starts_with('.'))) else { return Ok(()) };
            let Some(p) = tx.get("projects.projects", project)? else { return Ok(()) };
            let space = p.body.get("space").and_then(|s| s.as_str()).unwrap_or(PERSONAL);
            if space == PERSONAL {
                return Ok(());
            }
            let me = tx.who().subject.clone();
            if role_in_tx(tx, space, &me)?.is_none() {
                return Ok(());
            }
            let Some(s) = tx.get(SPACES, space)? else { return Ok(()) };
            if enabled(&s, &tx.settings()).iter().any(|e| e == plugin) {
                return Ok(());
            }
            Err(Error::reason(Category::Denied, "spaces.feature_off", &format!("{label} is switched off in this Space")))
        });
        b.op("spaces.leave", |tx, i| {
            let me = tx.who().subject.clone();
            remove(tx, text(&i, "space"), &me)
        });
    }
}

fn features_of(tx: &mut Tx, id: &str) -> Result<Value> {
    let s = tx.get(SPACES, id)?.ok_or_else(|| Error::not_found("space"))?;
    let settings = tx.settings();
    let (ok, on) = (allowed(&settings), enabled(&s, &settings));
    Ok(json!({"features": SCOPED.iter().map(|(plugin, _, label)| json!({"id": plugin, "name": label, "allowed": ok.contains(plugin), "enabled": on.iter().any(|e| e == plugin)})).collect::<Vec<_>>()}))
}

fn remove(tx: &mut Tx, space: &str, subject: &str) -> Result<Value> {
    let mid = member_id(space, subject);
    let Some(m) = tx.get(SPACE_MEMBERS, &mid)? else { return Err(Error::not_found("member")) };
    if text(&m.body, "access_level") == "admin" && admins(tx, space)? <= 1 {
        return Err(Error::reason(Category::Conflict, "spaces.last_admin", "A Space keeps at least one admin; make someone else an admin first"));
    }
    tx.delete(SPACE_MEMBERS, &mid)?;
    let data = json!({"space": space, "subject": subject, "by": tx.who().subject});
    tx.emit("spaces.unshared", Audience::subject(subject), data.clone())?;
    tx.emit("spaces.unshared", Audience::scope("spaces.members", space), data)?;
    Ok(json!({}))
}
