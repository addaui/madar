// SPDX-License-Identifier: Apache-2.0
//! `spaces` ([ADR 0083], building [ADR 0049]): a Space is a group of people with roles, who share what is kept in it. This plugin owns the
//! Spaces and who is in them, and answers for the resource `spaces.space` and the Scope `spaces.members`. It does not know what is kept in
//! one: whoever keeps something there answers the point `spaces.holding`, and a plugin that can be switched off in a Space says so in
//! `spaces.feature`. Whoever knows which Space a piece of work is in asks `spaces.check` before it runs.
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

/// What keeps things in a Space says how many, and removes them.
const HOLDING: &str = "spaces.holding";
/// What can be switched off in a Space ([ADR 0082]).
///
/// [ADR 0082]: https://docs.addaui.com/nuah/adr/0082-a-space-uses-only-the-feature-plugins-its-admin-switches-on-from-those-the-instance-allows-people-keep-only-preferences/
const FEATURE: &str = "spaces.feature";

struct Feature {
    id: String,
    name: String,
    operations: Vec<String>,
    /// The instance lets Spaces use it: the setting `allowed_features` names it, or is empty.
    allowed: bool,
}

fn features(tx: &mut Tx) -> Result<Vec<Feature>> {
    let list = ids_of(&tx.settings()["allowed_features"]);
    let said = tx.provided(FEATURE)?;
    Ok(said.iter().map(|p| &p["data"]).filter(|d| d.is_object()).map(|d| Feature {
        id: text(d, "id").into(),
        name: text(d, "name").into(),
        operations: ids_of(&d["operations"]),
        allowed: list.is_empty() || list.iter().any(|x| x == text(d, "id")),
    }).collect())
}

/// Does a stored Space use it? By its own list, or because its admin never chose.
fn uses(space: &Doc, f: &Feature) -> bool {
    f.allowed && space.body["features"].as_array().is_none_or(|l| l.iter().any(|x| *x == json!(f.id)))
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

/// The caller's Spaces that switched a feature off, as `spaces.list` tells it. For lists across Spaces: those name no Space to check.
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
            "spaces.not_empty": "It still holds something. Move that elsewhere, or delete the Space together with it",
            "spaces.too_many": "You have reached the number of Spaces one person may create",
            "spaces.no_such_person": "Nobody signs in under that username"
        });
        manifest(json!({
            "id": "@madar/spaces", "version": "0.4.0", "name": "Spaces", "namespaces": ["spaces"],
            "description": "Spaces: groups of people with roles, and what they share there; every person also has their own",
            "requires": {"capabilities": ["emit"], "extension_points": [HOLDING]},
            "provides": [{"extension_point": "access.item", "optional": true, "data": {"types": ["spaces.space"]}}, {"extension_point": "sharing.item", "optional": true, "data": {"types": ["spaces.space"], "ends": [{"kind": "spaces.deleted", "type": "spaces.space", "path": "space"}]}}],
            "defines": {"extension_points": {
                HOLDING: {"policy": "many", "on_failure": "stop",
                    "description": "Whoever keeps things in a Space. `count` says how many are there; `clear` removes them, as the person who asks, and says how many are left. Nobody's silence counts as nothing: a Space is deleted only when all have answered.",
                    "input": {"type":"object","required":["do","space"],"properties":{"do":{"enum":["count","clear"]},"space":{"type":"string"}},"additionalProperties":false},
                    "output": {"type":"object","required":["count"],"properties":{"count":{"type":"integer","minimum":0},"what":{"type":"string","maxLength":60,"description":"What they are called, for this many"}},"additionalProperties":false}},
                FEATURE: {"policy": "many",
                    "description": "A plugin that can be switched off in a Space, and which of its Operations are refused there. Whoever knows the Space of such a call asks `spaces.check` first.",
                    "data": {"type":"object","required":["id","name","operations"],"properties":{"id":{"type":"string","minLength":1,"maxLength":200,"description":"The plugin"},"name":{"type":"string","minLength":1,"maxLength":60},
                        "operations":{"type":"array","minItems":1,"items":{"type":"string"}}},"additionalProperties":false},
                    "input": {"type":"object"}, "output": {"type":"object"}}
            }},
            "settings_schema": {"type": "object", "additionalProperties": false, "properties": {
                "max_per_person": {"type": "integer", "minimum": 1, "maximum": 1000, "default": 20, "title": "Spaces one person may create", "x-tier": "owner", "x-apply": "live",
                    "description": "How many Spaces each person may start. Spaces others invited them to do not count."},
                "allowed_features": {"type": "array", "items": {"type": "string", "minLength": 1, "maxLength": 200},
                    "title": "Features a Space may use", "x-tier": "owner", "x-apply": "live",
                    "description": "The plugins, by id, that a Space admin can switch on or off for the Space. Leave empty to allow all that can be switched."}}},
            "data": {"schema": schema(include_str!("../schema/spaces.json"))},
            "permissions": {
                "spaces.create": {"description": "Start a Space", "default": ["admin", "member"]},
                "spaces.read": {"description": "See a Space and who is in it", "default": ["admin", "member", "viewer"]},
                "spaces.write": {"description": "Add to what a Space holds, and change it", "default": ["admin", "member"]},
                "spaces.manage": {"description": "Rename, share and delete a Space", "default": ["admin", "member"]}
            },
            "resources": ["spaces.space"], "scopes": ["spaces.members"],
            "events": {"spaces.created": {}, "spaces.updated": {}, "spaces.deleted": {}, "spaces.shared": {}, "spaces.unshared": {}},
            "operations": {
                "spaces.list": {"kind": "query", "description": "Your Spaces: your own first, then the ones you are in, with your role", "output": crate::schemas::spaces()},
                "spaces.create": {"kind": "command", "permission": "spaces.create", "description": "Start a Space; you become its admin", "reasons": reasons,
                    "input": {"type":"object","required":["name"],"properties":{"name":name},"additionalProperties":false}, "output": crate::schemas::space()},
                "spaces.rename": {"kind": "command", "permission": "spaces.manage", "resource": {"type":"spaces.space","id":"space"}, "description": "Rename a Space",
                    "input": {"type":"object","required":["space","name"],"properties":{"space":{"type":"string"},"name":name},"additionalProperties":false}, "output": crate::schemas::space()},
                "spaces.delete": {"kind": "command", "permission": "spaces.manage", "resource": {"type":"spaces.space","id":"space"}, "description": "Delete a Space. While it holds anything the call is refused and says how much; with `cascade` that is deleted too.", "reasons": reasons,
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
                "spaces.check": {"kind": "query", "description": "Whether an Operation may be used in a Space you are in: refused when it belongs to something switched off there", "reasons": {"spaces.feature_off": "This feature is switched off in the Space"},
                    "input": {"type":"object","required":["space","operation"],"properties":{"space":{"type":"string"},"operation":{"type":"string","minLength":1,"maxLength":200}},"additionalProperties":false}, "output": crate::schemas::done()},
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
            Ok(match text(&i, "ask") {
                "stands" => json!({"common": true}),
                "about" => json!({"title": d.body["name"], "one": true, "common": true}),
                _ => Value::Null,
            })
        });
        crate::access::keep(b, "spaces.space", |tx, person, id| {
            Ok(match role_in_tx(tx, id, &person.subject)?.as_deref() {
                Some("admin") => crate::access::seen(&[("change", true), ("share", true), ("manage", true)], None),
                Some(role) => crate::access::seen(&[("change", role == "member")], None),
                None => Value::Null,
            })
        });

        b.op("spaces.list", |tx, _| {
            let me = tx.who().subject.clone();
            let mut out = vec![json!({"id": PERSONAL, "name": "My Space", "builtin": true, "role": "admin"})];
            let mut mine = vec![];
            let features = features(tx)?;
            for m in all(tx, SPACE_MEMBERS, Query::new().eq("subject", me.as_str()))? {
                if let Some(s) = tx.get(SPACES, text(&m.body, "space"))? {
                    let off: Vec<&str> = features.iter().filter(|f| !uses(&s, f)).map(|f| f.id.as_str()).collect();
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
            if let Some(held) = held(tx, "count", id)? {
                if i["cascade"] != true {
                    return Err(not_empty(&held));
                }
                if let Some(left) = self::held(tx, "clear", id)? {
                    return Err(not_empty(&left));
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
            let known = features(tx)?;
            let mut chosen: Vec<String> = ids_of(&i["features"]);
            chosen.sort();
            chosen.dedup();
            if let Some(bad) = chosen.iter().find(|c| !known.iter().any(|f| f.allowed && f.id == **c)) {
                return Err(Error::invalid("features", &format!("{bad} is not a feature this instance lets Spaces use")));
            }
            // a plugin that is away was not on the list the admin chose from: what was chosen for it before holds
            chosen.extend(ids_of(&s.body["features"]).into_iter().filter(|x| !known.iter().any(|f| f.id == *x)));
            let mut body = s.body.clone();
            body["features"] = json!(chosen);
            tx.put(SPACES, id, body, Expect::Rev(s.rev))?;
            tx.emit("spaces.updated", Audience::scope("spaces.members", id), json!({"space": id, "features": chosen}))?;
            features_of(tx, id)
        });
        b.op("spaces.check", |tx, i| {
            let (id, op) = (text(&i, "space"), text(&i, "operation"));
            if id == PERSONAL {
                return Ok(json!({}));
            }
            // a stranger is told of no Space, and so of no switch in one
            let me = tx.who().subject.clone();
            let (Some(_), Some(s)) = (role_in_tx(tx, id, &me)?, tx.get(SPACES, id)?) else { return Err(Error::not_found("space")) };
            match features(tx)?.iter().find(|f| f.operations.iter().any(|o| o == op) && !uses(&s, f)) {
                Some(f) => Err(Error::reason(Category::Denied, "spaces.feature_off", &format!("{} is switched off in this Space", f.name))),
                None => Ok(json!({})),
            }
        });
        b.op("spaces.leave", |tx, i| {
            let me = tx.who().subject.clone();
            remove(tx, text(&i, "space"), &me)
        });
    }
}

fn features_of(tx: &mut Tx, id: &str) -> Result<Value> {
    let s = tx.get(SPACES, id)?.ok_or_else(|| Error::not_found("space"))?;
    let list: Vec<Value> = features(tx)?.iter().map(|f| json!({"id": f.id, "name": f.name, "allowed": f.allowed, "enabled": uses(&s, f)})).collect();
    Ok(json!({"features": list}))
}

/// What the plugins that keep things in this Space still have there, in words; `None` when it is empty.
fn held(tx: &mut Tx, what: &str, space: &str) -> Result<Option<String>> {
    let said = tx.extension_call(HOLDING, json!({"do": what, "space": space}))?;
    let words: Vec<String> = said.as_array().into_iter().flatten().map(|a| &a["output"]).filter(|o| o["count"] != 0).map(|o| format!("{} {}", o["count"], o["what"].as_str().unwrap_or("things"))).collect();
    Ok((!words.is_empty()).then(|| words.join(" and ")))
}

fn not_empty(held: &str) -> Error {
    Error::reason(Category::Conflict, "spaces.not_empty", &format!("It holds {held}. Move them elsewhere, or delete the Space together with them."))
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
