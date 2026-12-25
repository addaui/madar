// SPDX-License-Identifier: Apache-2.0
//! `shares` ([ADR 0084]): a page, or the pages of a Space, shown to people who do not use the app, under the names Madar has for it. The
//! links are kept by `@nuah/sharing`, which knows neither: `@madar/pages` and `@madar/spaces` tell it who may share them and what a
//! reader sees (the point `sharing.item`). Here is only what a page or a site needs around it: `/share/<id>`, a Space's subdomain, the
//! elements and fonts to draw a page with.
//!
//! Until 0.6.0 the links were kept here. `@madar/shares-move` hands them over when Madar starts.
//!
//! [ADR 0084]: https://docs.addaui.com/nuah/adr/0084-pages-and-spaces-are-shared-through-releases-with-an-audience-one-face-reads-them-at-share-paths-and-subdomains/

use crate::content::links;
use crate::shared;
use crate::util::*;
use nuah_kernel::*;
use serde_json::{json, Value};

/// Where the links were kept until 0.6.0. Nothing is written here any more.
pub const SHARES: &str = "shares.shares";
pub const RELEASES: &str = "shares.releases";
pub const SNAPS: &str = "shares.snapshots";
pub const CONFIG: &str = "shares.config";

const AUDIENCES: [&str; 4] = ["anyone", "pin", "accounts", "people"];
const PAGE: &str = "pages.page";
const SPACE: &str = "spaces.space";
/// What is asked of `@nuah/sharing`.
const SHARING: [&str; 15] = ["options", "acknowledge", "unacknowledge", "create", "list", "update", "publish", "releases", "status", "revoke", "open", "open_signed", "file", "file_signed", "import"];

/// The reasons keep the names, and the words, that Madar's callers know. `item` is what they asked to share.
fn ours(item: &'static str) -> impl Fn(Error) -> Error {
    move |e| {
        let Some(reason) = e.reason.as_deref().and_then(|r| r.strip_prefix("sharing.")) else {
            return match e.params["what"].as_str() {
                Some("link") => Error::not_found("share"),
                Some("part") => Error::not_found("page"),
                Some("item") => Error::not_found(item),
                _ => e,
            };
        };
        let (reason, message) = match reason {
            "bad_name" => ("bad_subdomain", e.message.as_str()),
            "name_taken" => ("subdomain_taken", e.message.as_str()),
            "exists" => ("exists", "This Space already has a site"),
            "too_big" => ("too_big", "A share holds at most 2,000 pages"),
            same => (same, e.message.as_str()),
        };
        // the seconds to wait come along
        Error::reason(e.category, &format!("shares.{reason}"), message).with_params(e.params.clone())
    }
}

/// A link as Madar's own screens know it.
fn view(l: &Value) -> Value {
    let (kind, id, o) = (text(&l["on"], "type"), &l["on"]["id"], &l["options"]);
    let of = |k: &str| if kind == k { id.clone() } else { Value::Null };
    json!({"id": l["id"], "kind": if kind == SPACE { "space" } else { "page" }, "title": l["title"], "audience": l["audience"], "mode": l["mode"], "release": l["release"],
        "include_children": kind == SPACE || o["children"] == true, "page": of(PAGE), "project": o["project"], "space": of(SPACE), "subdomain": l["name"],
        "created_at": l["created_at"], "created_by": l["created_by"], "people": l["people"], "pin": l["pin"]})
}

/// The links of an item, or one link, that this person knows of.
fn known(tx: &mut Tx, ask: Value) -> Result<Vec<Value>> {
    Ok(tx.call("sharing.list", ask)?["links"].as_array().cloned().unwrap_or_default())
}

/// What of a request `@nuah/sharing` takes under the same name.
fn passed(i: &Value, mut ask: Value) -> Value {
    for k in ["audience", "pin", "people", "mode"] {
        if let Some(v) = i.get(k) {
            ask[k] = v.clone();
        }
    }
    ask
}

fn reader(i: &Value, renamed: &[(&str, &str)]) -> Value {
    let mut ask = json!({});
    for (theirs, ours) in [("id", "id"), ("name", "subdomain"), ("pin", "pin")].iter().chain(renamed) {
        if let Some(v) = i.get(*ours) {
            ask[*theirs] = v.clone();
        }
    }
    ask
}

/// What a reader gets: the tree, and one page with its body.
fn open(tx: &mut Tx, i: &Value, op: &str) -> Result<Value> {
    let got = tx.call(op, reader(i, &[("part", "page")])).map_err(ours("page"))?;
    let kind = match text(&got["link"], "type") {
        PAGE => "page",
        SPACE => "space",
        // something else is shared here, and not under this address
        _ => return Err(Error::not_found("share")),
    };
    let flat = |p: &Value| {
        let mut v = p["about"].clone();
        v["id"] = p["id"].clone();
        v
    };
    let tree: Vec<Value> = got["parts"].as_array().into_iter().flatten().map(flat).collect();
    if tree.is_empty() && kind == "page" {
        return Err(Error::not_found("share"));
    }
    let part = &got["part"];
    let page = if part.is_null() { Value::Null } else { json!({"id": part["id"], "title": part["about"]["title"], "icon": part["about"]["icon"], "folder": part["about"]["folder"], "body": part["data"]["body"], "settings": part["data"]["settings"]}) };
    // the font the page chose, with its faces, so a reader who is not signed in can draw it (ADR 0090); a page of a deployment with no font plugin has none
    let family = page["settings"]["font"].as_str().map(|f| match f { "serif" => "fraunces", "mono" => "jetbrains-mono", other => other }.to_string());
    let fonts = family.and_then(|f| tx.import("fonts", "fonts.families", json!({"ids": [f]})).ok()).map(|o| o["families"].clone()).unwrap_or_else(|| json!([]));
    let l = &got["link"];
    let mut share = json!({"id": l["id"], "kind": kind, "title": l["title"], "audience": l["audience"], "mode": l["mode"]});
    if let Some(pass) = l.get("pass") {
        share["pass"] = pass.clone();
    }
    Ok(json!({"share": share, "tree": tree, "page": page, "elements": elements_of(tx), "fonts": fonts}))
}

/// What the editor needs to draw a shared page's elements (a reader has no sign-in to ask for them with): the kinds and Runners.
fn elements_of(tx: &mut Tx) -> Value {
    tx.import("editor", "editor.elements", json!({})).unwrap_or_else(|_| json!({"kinds": [], "runners": []}))
}

/// One uploaded file of a shared page, only when the shared pages use it.
fn file(tx: &mut Tx, i: &Value, op: &str) -> Result<Value> {
    let mut ask = reader(i, &[]);
    ask["item"] = json!({"type": "files.file", "id": i["file"]});
    tx.call(op, ask).map_err(ours("file"))
}

/// Hands over the next piece of what was kept here: first the word of an administrator, then link by link, each release by itself. A link
/// opens in its new place once all of it is there.
fn hand_over(tx: &mut Tx) -> Result<Value> {
    if let Some(c) = tx.query(CONFIG, &Query::new().limit(1))?.items.into_iter().next() {
        tx.call("sharing.import", json!({"exposure": c.body}))?;
        tx.delete(CONFIG, &c.id)?;
    }
    let Some(s) = tx.query(SHARES, &Query::new().limit(1))?.items.into_iter().next() else { return Ok(json!({"moved": 0, "left": 0})) };
    let b = &s.body;
    let of_space = text(b, "kind") == "space";
    let on = if of_space { json!({"type": SPACE, "id": b["space"]}) } else { json!({"type": PAGE, "id": b["page"]}) };
    let options = if of_space { json!({}) } else { json!({"project": b["project"], "children": b["include_children"]}) };
    let mut link = json!({"id": s.id, "on": on, "options": options, "name": b["subdomain"], "people": b["people"].as_array().cloned().unwrap_or_default()});
    for k in ["title", "audience", "pin", "mode", "release", "created_by", "created_at"] {
        link[k] = b[k].clone();
    }
    let Some(r) = tx.query(RELEASES, &Query::new().eq("share", s.id.as_str()).asc("number").limit(1))?.items.into_iter().next() else {
        link["done"] = json!(true);
        tx.call("sharing.import", json!({"links": [link]}))?;
        tx.delete(SHARES, &s.id)?;
        return Ok(json!({"moved": 1, "left": tx.count(SHARES, &[])?}));
    };
    let snaps = all(tx, SNAPS, Query::new().eq("rel", r.id.as_str()))?;
    let items: Vec<Value> = snaps.iter().map(|d| d.body["item"].clone()).collect();
    let home = items.iter().find(|it| !of_space && it["parent"].is_null()).map(|it| it["page"].clone());
    let mut release = shared::copy_of(&items, json!(home));
    let places = release["about"]["places"].clone();
    for (theirs, ours) in [("link", "share"), ("number", "number"), ("at", "at"), ("by", "by")] {
        release[theirs] = r.body[ours].clone();
    }
    tx.call("sharing.import", json!({"links": [link], "releases": [release]}))?;
    for d in &snaps {
        tx.delete(SNAPS, &d.id)?;
    }
    tx.delete(RELEASES, &r.id)?;
    // told after the new place has said that it shows the same files
    tx.emit("shares.dropped", Audience::subject(text(b, "created_by")), json!({"share": s.id, "release": r.body["number"], "places": places}))?;
    Ok(json!({"moved": 0, "left": tx.count(SHARES, &[])?}))
}

pub struct Shares;

impl Plugin for Shares {
    /// What it points at that the schema cannot mark.
    fn references(&self, collection: &str, body: &Value) -> Vec<Reference> {
        let mut out = vec![];
        if collection == SNAPS {
            // the page as it was, and where it stood
            links::of_event("pages.page", &body["item"], &mut out);
        }
        out
    }
    fn manifest(&self) -> Manifest {
        let audience = json!({"enum": AUDIENCES});
        let mode = json!({"enum": ["pinned", "live"]});
        let people = json!({"type":"array","maxItems":50,"items":{"type":"string","minLength":1,"maxLength":200},"description":"The usernames people sign in with"});
        let pin = json!({"type":"string","minLength":8,"maxLength":64,"x-secret":true});
        let id = json!({"type":"object","required":["id"],"properties":{"id":{"type":"string"}},"additionalProperties":false});
        let reasons = json!({
            "shares.no_accounts": "This instance has no accounts to sign in to; use a PIN instead",
            "shares.no_sign_in": "This instance has no sign-in, so sharing must be allowed by an administrator first",
            "shares.no_such_person": "Nobody signs in under that name",
            "shares.bad_subdomain": "Use 3 to 40 lowercase letters, digits and hyphens; some names are kept",
            "shares.subdomain_taken": "Another site already uses that name",
            "shares.exists": "This Space already has a site",
            "shares.too_big": "A share holds at most 2,000 pages"
        });
        let read_reasons = json!({
            "shares.pin_required": "This needs a PIN", "shares.bad_pin": "That PIN is not right", "shares.too_many_tries": "Too many wrong tries on this link; `retry_after` says how many seconds to wait",
            "shares.sign_in": "Sign in to read this", "shares.too_big": "A share holds at most 2,000 pages", "shares.not_for_you": "This was not shared with you"
        });
        let open_in = json!({"type":"object","properties":{"id":{"type":"string"},"subdomain":{"type":"string","maxLength":40},"page":{"type":"string"},"pin":{"type":"string","maxLength":64,"x-secret":true}},"additionalProperties":false});
        let file_in = json!({"type":"object","required":["file"],"properties":{"id":{"type":"string"},"subdomain":{"type":"string","maxLength":40},"file":{"type":"string"},"pin":{"type":"string","maxLength":64,"x-secret":true}},"additionalProperties":false});
        let mut calls: Vec<String> = SHARING.iter().map(|op| format!("call:@nuah/sharing:sharing.{op}")).collect();
        calls.extend(["emit", "call:@madar/pages:knowledge.get", "call:@madar/pages:pages.get"].map(String::from));
        manifest(json!({
            "id": "@madar/shares", "version": "0.3.0", "name": "Sharing", "namespaces": ["shares"],
            "description": "Share a page, or a Space as a website, with anyone, people with a PIN, or people with an account; pinned to a release or kept live",
            "requires": {"plugins": ["@madar/pages", "@madar/spaces", "@nuah/sharing"], "capabilities": calls},
            "imports": {"editor": {"plugin": "@nuah/editor", "version": ">=0.1, <1", "operations": ["editor.elements"], "optional": true}, "fonts": {"plugin": "@nuah/fonts", "version": ">=0.1, <1", "operations": ["fonts.families"], "optional": true}},
            "settings_schema": {"type": "object", "additionalProperties": false, "properties": {
                "base_domain": {"type": "string", "maxLength": 100, "title": "Base domain for Space sites", "x-tier": "owner", "x-apply": "live",
                    "description": "A Space site is shown at <name>.<this domain>. The operator points *.<this domain> at the server and allows it in the web server's host names."}}},
            "data": {"schema": schema(include_str!("../schema/shares.json"))},
            "permissions": {"shares.create": {"description": "Share pages and manage your shares", "default": ["admin", "member"]},
                            "shares.read": {"description": "Read what was shared with the people who are signed in", "default": ["admin", "member", "viewer"]},
                            "shares.allow": {"description": "Allow or stop sharing from an instance that has no sign-in", "default": ["admin"]},
                            "shares.move": {"description": "Hand the links kept here over to @nuah/sharing", "default": ["plugin:@madar/shares-move"]}},
            "events": {"shares.dropped": {}},
            "operations": {
                "shares.options": {"kind": "query", "permission": "shares.create", "description": "What this instance can offer: whether people have accounts, and the base domain of Space sites", "output": crate::schemas::share_options()},
                "shares.acknowledge": {"kind": "command", "permission": "shares.allow", "description": "An Admin allows sharing from an instance with no sign-in, knowing that anyone who can open its address can use the whole app", "output": crate::schemas::done()},
                "shares.unacknowledge": {"kind": "command", "permission": "shares.allow", "description": "Stop allowing it; what was shared answers 'not found' until it is allowed again or sign-in is on", "output": crate::schemas::done()},
                "shares.list": {"kind": "query", "permission": "shares.create", "description": "The shares of a page you shared, or of a Space you administer",
                    "input": {"type":"object","properties":{"page":{"type":"string"},"space":{"type":"string"}},"additionalProperties":false}, "output": crate::schemas::shares()},
                "shares.create_page": {"kind": "command", "permission": "shares.create", "description": "Share a page you can read, with or without the pages under it", "reasons": reasons,
                    "input": {"type":"object","required":["page"],"properties":{"page":{"type":"string"},"project":{"type":"string"},"audience":audience,"pin":pin,"people":people,"mode":mode,"include_children":{"type":"boolean"}},"additionalProperties":false},
                    "output": crate::schemas::share()},
                "shares.create_space": {"kind": "command", "permission": "shares.create", "description": "Make a Space a website at a subdomain (a Space admin)", "reasons": reasons,
                    "input": {"type":"object","required":["space","subdomain"],"properties":{"space":{"type":"string"},"subdomain":{"type":"string","maxLength":40},"audience":audience,"pin":pin,"people":people,"mode":mode},"additionalProperties":false},
                    "output": crate::schemas::share()},
                "shares.update": {"kind": "command", "permission": "shares.create", "description": "Change who may read a share, whether it is pinned or live, or what it includes", "reasons": reasons,
                    "input": {"type":"object","required":["id"],"properties":{"id":{"type":"string"},"audience":audience,"pin":pin,"people":people,"mode":mode,"include_children":{"type":"boolean"},"subdomain":{"type":"string","maxLength":40}},"additionalProperties":false},
                    "output": crate::schemas::share()},
                "shares.publish": {"kind": "command", "permission": "shares.create", "description": "Pin a share to a new release made now, or to an earlier release", "reasons": {"shares.too_big": "A share holds at most 2,000 pages"}, "input": {"type":"object","required":["id"],"properties":{"id":{"type":"string"},"release":{"type":"integer","minimum":1}},"additionalProperties":false},
                    "output": crate::schemas::share()},
                "shares.revoke": {"kind": "command", "permission": "shares.create", "description": "Stop sharing: the link and its releases are gone", "input": id, "output": crate::schemas::done()},
                "shares.releases": {"kind": "query", "permission": "shares.create", "description": "The releases of a share, newest first", "input": id, "output": crate::schemas::share_releases()},
                "shares.space": {"kind": "query", "permission": "spaces.read", "resource": {"type":"spaces.space","id":"space"}, "description": "A Space's site and whether what it shows is the Space as it is now",
                    "input": {"type":"object","required":["space"],"properties":{"space":{"type":"string"}},"additionalProperties":false}, "output": crate::schemas::share_site()},
                "shares.open": {"kind": "query", "public": true, "description": "What a reader sees of a share that needs no account", "reasons": read_reasons, "input": open_in, "output": crate::schemas::share_opened()},
                "shares.open_signed": {"kind": "query", "permission": "shares.read", "description": "What a signed-in reader sees of a share", "reasons": read_reasons, "input": open_in, "output": crate::schemas::share_opened()},
                "shares.file": {"kind": "query", "public": true, "description": "A file of a shared page, with its type (the server turns this into /share-files/...)", "reasons": read_reasons, "input": file_in, "output": crate::schemas::share_file()},
                "shares.file_signed": {"kind": "query", "permission": "shares.read", "description": "A file of a shared page, for a signed-in reader", "reasons": read_reasons, "input": file_in, "output": crate::schemas::share_file()},
                "shares.move": {"kind": "command", "permission": "shares.move", "description": "Hand one release, or one link whose releases have all gone, over to @nuah/sharing as it is; asked again until none is left",
                    "input": {"type":"object","additionalProperties":false}, "output": {"type":"object","required":["moved","left"],"properties":{"moved":{"type":"integer"},"left":{"type":"integer"}}}}
            }
        }))
    }

    fn bind(&self, b: &mut Bindings) {
        b.op("shares.options", |tx, _| {
            let o = tx.call("sharing.options", json!({}))?;
            let domain = tx.settings().get("base_domain").cloned().filter(|v| v.as_str().is_some_and(|s| !s.is_empty()));
            Ok(json!({"accounts": o["accounts"], "public_ok": o["public_ok"], "acknowledged": o["acknowledged"], "can_allow": tx.who().roles.iter().any(|r| r == "admin"), "base_domain": domain}))
        });
        b.op("shares.acknowledge", |tx, _| tx.call("sharing.acknowledge", json!({})));
        b.op("shares.unacknowledge", |tx, _| tx.call("sharing.unacknowledge", json!({})));
        b.op("shares.list", |tx, i| {
            let me = tx.who().subject.clone();
            let mut found = vec![];
            if let Some(p) = i["page"].as_str() {
                found = known(tx, json!({"on": {"type": PAGE, "id": p}}))?;
                found.retain(|l| l["created_by"] == me.as_str());
            } else if let Some(s) = i["space"].as_str() {
                found = known(tx, json!({"on": {"type": SPACE, "id": s}}))?;
                found.retain(|l| l["manage"] == true);
            }
            Ok(json!({"shares": found.iter().map(view).collect::<Vec<_>>()}))
        });
        b.op("shares.create_page", |tx, i| {
            let page = text(&i, "page");
            if tx.call("sharing.options", json!({}))?["public_ok"] == true {
                // asked for the person first: a page they cannot read is refused in the words pages have for it
                match i["project"].as_str() {
                    Some(p) => tx.call("knowledge.get", json!({"project": p, "id": page}))?,
                    None => tx.call("pages.get", json!({"id": page}))?,
                };
            }
            let ask = json!({"on": {"type": PAGE, "id": page}, "options": {"project": i["project"], "children": i["include_children"] == true}});
            Ok(view(&tx.call("sharing.create", passed(&i, ask)).map_err(ours("page"))?))
        });
        b.op("shares.create_space", |tx, i| {
            let ask = json!({"on": {"type": SPACE, "id": i["space"]}, "name": i["subdomain"]});
            Ok(view(&tx.call("sharing.create", passed(&i, ask)).map_err(ours("space"))?))
        });
        b.op("shares.update", |tx, i| {
            let mut ask = passed(&i, json!({"id": i["id"]}));
            // only a page has pages under it, and only a site has a name
            let is_space = known(tx, json!({"id": i["id"]}))?.first().is_some_and(|l| text(&l["on"], "type") == SPACE);
            if let (false, Some(c)) = (is_space, i.get("include_children")) {
                ask["options"] = json!({"children": c});
            }
            if let (true, Some(s)) = (is_space, i.get("subdomain")) {
                ask["name"] = s.clone();
            }
            Ok(view(&tx.call("sharing.update", ask).map_err(ours("page"))?))
        });
        b.op("shares.publish", |tx, i| Ok(view(&tx.call("sharing.publish", i).map_err(ours("page"))?)));
        b.op("shares.revoke", |tx, i| tx.call("sharing.revoke", i).map_err(ours("page")));
        b.op("shares.releases", |tx, i| tx.call("sharing.releases", i).map_err(ours("page")));
        b.op("shares.space", |tx, i| {
            let Some(l) = known(tx, json!({"on": {"type": SPACE, "id": i["space"]}}))?.into_iter().next() else { return Ok(json!({"share": null, "status": null})) };
            let status = tx.call("sharing.status", json!({"id": l["id"]})).map_err(ours("space"))?;
            Ok(json!({"share": view(&l), "status": status, "admin": l["manage"]}))
        });
        b.op("shares.open", |tx, i| open(tx, &i, "sharing.open"));
        b.op("shares.open_signed", |tx, i| open(tx, &i, "sharing.open_signed"));
        b.op("shares.file", |tx, i| file(tx, &i, "sharing.file"));
        b.op("shares.file_signed", |tx, i| file(tx, &i, "sharing.file_signed"));
        b.op("shares.move", |tx, _| hand_over(tx));
    }
}
