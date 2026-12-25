// SPDX-License-Identifier: Apache-2.0
//! The product description the shell needs, the `http` Projection with Madar's own route (file downloads) and the
//! plugin that publishes the web Face. Nothing here edits Nuah.

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use nuah_http::{blocking, credential, ApiError, Http};
use nuah_kernel::{CallRequest, Catalog, Core, Error, Manifest, Plugin, Profile};
use serde_json::json;
use std::sync::Arc;

/// An uploaded file. Images show inline; everything else downloads. A file never runs as a page.
async fn file(State(core): State<Core>, Path(id): Path<String>, headers: HeaderMap) -> Result<Response, ApiError> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let req = CallRequest { credential: credential(&headers), op: "files.download".into(), input: json!({"id": id}), key: None, contract: None };
    let out = blocking(move || core.call(req)).await??.output;
    let bytes = STANDARD.decode(out["data"].as_str().unwrap_or("")).map_err(|_| Error::internal("stored file is not valid base64"))?;
    let ty = out["type"].as_str().unwrap_or("application/octet-stream").to_string();
    let name: String = out["name"].as_str().unwrap_or("file").chars().filter(|c| c.is_ascii_alphanumeric() || " ._-".contains(*c)).collect();
    let inline = ty.starts_with("image/");
    let disposition = format!("{}; filename=\"{}\"", if inline { "inline" } else { "attachment" }, name);
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_str(&ty).unwrap_or(HeaderValue::from_static("application/octet-stream"))),
            (header::CONTENT_DISPOSITION, HeaderValue::from_str(&disposition).unwrap_or(HeaderValue::from_static("attachment"))),
            (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600")),
            (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'")),
        ],
        bytes,
    )
        .into_response())
}

/// A file of a shared page (ADR 0084): `/share-files/<share>/<file>`, with `?pin=` for a share that has one. The share must use the file. Tried without
/// a credential first; a share for people who are signed in is tried again with the person's own.
async fn shared_file(State(core): State<Core>, Path((share, file)): Path<(String, String)>, axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>, headers: HeaderMap) -> Result<Response, ApiError> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut input = json!({"id": share, "file": file});
    if let Some(pin) = q.get("pin") {
        input["pin"] = json!(pin);
    }
    let first = CallRequest { credential: None, op: "shares.file".into(), input: input.clone(), key: None, contract: None };
    let (c1, i1) = (core.clone(), first);
    let out = match blocking(move || c1.call(i1)).await? {
        Ok(r) => r.output,
        Err(e) if e.reason.as_deref() == Some("shares.sign_in") || e.reason.as_deref() == Some("shares.not_for_you") => {
            let again = CallRequest { credential: credential(&headers), op: "shares.file_signed".into(), input, key: None, contract: None };
            blocking(move || core.call(again)).await??.output
        }
        Err(e) => return Err(e.into()),
    };
    let bytes = STANDARD.decode(out["data"].as_str().unwrap_or("")).map_err(|_| Error::internal("stored file is not valid base64"))?;
    let ty = out["type"].as_str().unwrap_or("application/octet-stream").to_string();
    let inline = ty.starts_with("image/");
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_str(&ty).unwrap_or(HeaderValue::from_static("application/octet-stream"))),
            (header::CONTENT_DISPOSITION, HeaderValue::from_static(if inline { "inline" } else { "attachment" })),
            (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=60")),
            (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'")),
        ],
        bytes,
    )
        .into_response())
}

/// Madar's extra routes for the `http` Projection: file downloads and the files of shared pages. Everything else is an Operation.
pub fn routes() -> impl Fn(Core) -> Router + Send + Sync + 'static {
    // /mcp: agents with a person's API key (ADR 0101); it answers 404 while @nuah/mcp is switched off
    move |core| Router::new().route("/files/{id}", get(file).with_state(core.clone())).route("/share-files/{share}/{file}", get(shared_file).with_state(core.clone())).merge(nuah_mcp::routes(core))
}

/// The look options the web app draws; the rest are not offered in it, and a saved value of theirs is kept. `web/src/app/used.test.ts` holds this
/// against what the app reads, and each was looked at in a browser.
const DRAWS: &[&str] = &[
    "primary", "accent", "bg", "text", "side", "surface", "sunk", "muted", "line", "warn", "ok", "contrast",
    "layout", "r", "rcard", "rbtn", "rchip", "bw", "depth", "alpha",
    "dpct", "gap", "frame", "fs", "font", "head",
    "sig.r_tint", "sig.r_harmony",
];

/// The materials that look different here: `hairline` draws what `flat` does, as the web app does not read the card shadow that tells them apart.
const MATERIALS: &[&str] = &["flat", "clay", "glass", "elite", "brutal", "terminal"];

/// What the web app can show, so that a change can tell what it cannot: its editor point and the look options it draws.
fn offers() -> serde_json::Value {
    let mut settings: serde_json::Map<_, _> = DRAWS.iter().map(|k| (k.to_string(), json!(true))).collect();
    settings.insert("material".into(), json!(MATERIALS));
    json!({"areas": ["product"], "openers": false, "points": ["face.editor"], "settings": settings})
}

/// The plugin that publishes Madar's web app, the React Face (`./faces/madar/web-react`), built from `web/` (ADR 0058). It is shown at `/`
/// and opens shared pages at `/share`. The first, vanilla Face was retired; it is kept at the tag `web-frozen-vanilla`.
pub struct WebReact;

impl Plugin for WebReact {
    fn manifest(&self) -> Manifest {
        serde_json::from_value(json!({
            "id": "@madar/web-react", "version": "0.2.0", "name": "Web (React)", "runtime": "data",
            "description": "Madar's web app rebuilt on React 19, published as the Face `web-react`, shown at /faces/web-react/",
            "namespaces": ["face"],
            "requires": {"plugins": ["@nuah/http"], "extension_points": ["face.editor@^1"]},
            // the page's editor: whichever plugin provides it, never named here (ADR 0095)
            "defines": {"extension_points": {"face.editor": {"policy": "single", "browser": true, "version": "1.0.0", "input": {"type": "object"},
                "description": "The editor this Face mounts: a Browser module whose default export is {version, mount(place, hooks)}"}}},
            "face": "web-react",
            "offers": offers()
        }))
        .unwrap()
    }
}

/// Madar's plugins, the `http` Projection with Madar's routes, and the plugins that publish Faces.
pub fn full_catalog() -> Catalog {
    let mut c = crate::catalog();
    c.0.push(Arc::new(Http::new().with_routes(routes())));
    c.0.push(Arc::new(WebReact));
    c.0.push(Arc::new(nuah_console::Console));
    // what the console shows of the instance itself: its map and parts, and what is stored
    c.0.push(Arc::new(nuah_console::Inspect));
    c.0.push(Arc::new(nuah_console::Storage));
    c
}

/// Without a backup folder nothing is saved before an upgrade, and an older version cannot read upgraded data. Says where, if it had to choose.
fn save_copies(p: &mut Profile) -> Option<String> {
    if !p.enabled.iter().any(|e| e == "@nuah/db-sqlite") {
        return None;
    }
    let sqlite = p.settings.get_mut("@nuah/db-sqlite")?;
    let path = sqlite["path"].as_str().filter(|x| *x != ":memory:")?;
    if !sqlite["backup_dir"].is_null() {
        return None;
    }
    let dir = std::path::Path::new(path).with_file_name("backups").display().to_string();
    sqlite["backup_dir"] = json!(dir);
    Some(dir)
}

/// What Madar kept itself until 0.6.0 and a plugin for any product keeps now.
struct TakenOver {
    /// The part of Madar that did it, the plugin that does now, and the one that hands over what was kept, if anything was.
    was: &'static str,
    now: &'static [&'static str],
    /// Of what the old one was granted, what it has no use for.
    done_with: fn(&str) -> bool,
    note: &'static str,
}

const TAKEN_OVER: [TakenOver; 5] = [
    TakenOver {
        was: "@madar/discussion",
        now: &[crate::grants::COMMENTS, crate::grants::COMMENTS_MOVE],
        done_with: |g| g.starts_with("event:") || g.contains("knowledge.get") || g.contains("tasks.get"),
        note: "comments are kept by @nuah/comments now; the ones written before are moved there at this start",
    },
    TakenOver {
        was: "@madar/audit",
        now: &[crate::grants::HISTORY, crate::grants::HISTORY_MOVE],
        done_with: |g| g.starts_with("event:"),
        note: "the history is kept by @nuah/history now; what was recorded before is moved there at this start",
    },
    TakenOver {
        was: "@madar/timeline",
        now: &[crate::grants::ACTIVITY],
        done_with: |g| g.contains("projects.get"),
        note: "the timeline is put together by @nuah/activity now",
    },
    TakenOver {
        was: "@madar/shares",
        now: &[crate::grants::SHARING, crate::grants::SHARES_MOVE],
        done_with: |g| g.starts_with("event:"),
        note: "shared links are kept by @nuah/sharing now; the ones made before are moved there at this start and open as they did",
    },
    TakenOver {
        was: "@madar/export",
        now: &[crate::grants::EXPORTS],
        done_with: |g| g.contains("tasks.list") || g.contains("tasks.labels.list") || g.contains("discussion.list"),
        note: "an export is put together by @nuah/export now",
    },
];

/// Gives a configuration of before the plugins that took something over, once: what is switched off or taken away later stays so. Where the
/// part itself is off, its plugins stay off too, and what they may do is written down for when it is switched on.
fn taken_over(p: &mut Profile, t: &TakenOver) -> Vec<String> {
    use crate::grants::{grants, protections};
    let on = p.enabled.iter().any(|e| e == t.was);
    if on {
        p.enabled.extend(t.now.iter().map(|x| x.to_string()));
    }
    let names = |g: &str, who: &str| g.contains(&format!(":{who}:"));
    for (who, needed) in grants() {
        let ours = t.now.contains(&who.as_str());
        if !ours && !p.enabled.contains(&who) && !p.grants.contains_key(&who) {
            continue;
        }
        let had = p.grants.remove(&who).unwrap_or_default();
        let extra: Vec<String> = had.iter().filter(|g| !needed.contains(g) && !(g.starts_with("event:") && names(g, t.was)) && !(who == t.was && (t.done_with)(g))).cloned().collect();
        let mut now: Vec<String> = needed.into_iter().filter(|g| had.contains(g) || ours || names(g, t.now[0]) || names(g, t.was)).collect();
        now.extend(extra);
        p.grants.insert(who, now);
    }
    for (name, protection) in protections() {
        // what a Space can switch off has more Operations; a guard that was taken away stays away
        if let Some(have) = p.protections.get_mut(&name) {
            *have = protection;
        }
    }
    if on { vec![t.note.to_string()] } else { vec![] }
}

/// Until 0.6.0 search asked Projects and Spaces itself, and files told nobody of themselves. Known by what search was granted then, so what is
/// taken away later stays away.
fn one_search(p: &mut Profile) -> Vec<String> {
    use crate::grants::{grants, ENTITIES, FILES, SEARCH};
    const THEN: [&str; 3] = ["call:@nuah/entities:entities.search", "call:@madar/projects:projects.list", "call:@madar/spaces:spaces.list"];
    let now = grants();
    match p.grants.get_mut(SEARCH) {
        Some(had) if had.iter().any(|g| g == THEN[0]) => {
            had.retain(|g| !THEN.contains(&g.as_str()));
            had.extend(now[SEARCH].iter().cloned());
        }
        _ => return vec![],
    }
    for (who, new) in [(FILES, "emit"), (ENTITIES, "event:@madar/files:")] {
        if let Some(has) = p.grants.get_mut(who) {
            let more: Vec<String> = now[who].iter().filter(|g| g.starts_with(new) && !has.contains(g)).cloned().collect();
            has.extend(more);
        }
    }
    vec!["a search asks each plugin about its own items now, and finds files by their name".to_string()]
}

/// Until 0.6.0 Spaces knew projects: they looked after what is switched off in one, and deleted those of a Space. Projects do both now. What
/// Spaces were given for it goes over as it is, so what a person had taken away stays away.
fn guard_moved(p: &mut Profile) -> Option<String> {
    use crate::grants::{points, protections, PROJECTS, SPACES};
    let old = |g: &String| g.starts_with("hook:before:") || g.starts_with(&format!("call:{PROJECTS}:"));
    let (moved, kept): (Vec<String>, Vec<String>) = p.grants.get(SPACES)?.iter().cloned().partition(old);
    if moved.is_empty() {
        return None;
    }
    p.grants.insert(SPACES.into(), kept);
    let to = p.grants.entry(PROJECTS.into()).or_default();
    for g in moved.into_iter().filter(|g| g.starts_with("hook:")).chain([format!("call:{SPACES}:spaces.check")]) {
        if !to.contains(&g) {
            to.push(g);
        }
    }
    for (name, protection) in protections() {
        if let Some(have) = p.protections.get_mut(&name) {
            *have = protection;
        }
    }
    let on = p.enabled.iter().any(|e| e == SPACES);
    if on {
        for (point, choice) in points() {
            p.points.entry(point).or_insert(choice);
        }
    }
    on.then(|| "what is switched off in a Space is looked after by @madar/projects now, instead of @madar/spaces".to_string())
}

/// Comments, history, links and exports ask `@nuah/access` who may do what, and none of them runs without it: whoever has one of them has it too.
/// Pages answer for theirs, and look up what somebody may do in a project for it.
fn one_question(p: &mut Profile) -> Option<String> {
    use crate::grants::{ACCESS, COMMENTS, EXPORTS, HISTORY, PAGES, PROJECTS, SHARING};
    let look_up = format!("call:{PROJECTS}:projects.get");
    if let Some(has) = p.grants.get_mut(PAGES).filter(|has| !has.contains(&look_up)) {
        has.push(look_up);
    }
    let on = |who: &str| p.enabled.iter().any(|e| e == who);
    if on(ACCESS) || ![COMMENTS, HISTORY, SHARING, EXPORTS].into_iter().any(on) {
        return None;
    }
    p.enabled.push(ACCESS.into());
    Some(format!("who may do what with an item is one question for all plugins now, asked through {ACCESS}"))
}

/// Madar as the shell sees it.
pub struct Madar;

impl nuah_shell::Product for Madar {
    fn name(&self) -> &str {
        "madar"
    }
    fn catalog(&self) -> Catalog {
        full_catalog()
    }
    /// The editor became @nuah/editor and its basic elements @nuah/editor-basic (ADR 0094): instances set up before move to them.
    /// What this build is made from (ADR 0100): Madar's version and commit (recorded by `build.rs`), and the Nuah and nuah-plugins
    /// tags and commits its `Cargo.lock` pins.
    fn about(&self) -> serde_json::Value {
        let components = nuah_shell::components_from_lock(include_str!("../../../Cargo.lock"), &[("Nuah", "nuah-kernel"), ("Nuah plugins", "nuah-prefs")]);
        serde_json::json!({"name": "madar", "version": env!("CARGO_PKG_VERSION"), "commit": env!("MADAR_COMMIT"), "components": components})
    }
    fn replaced(&self) -> Vec<(String, String)> {
        // plugins that moved to nuah-plugins under @nuah (ADR 0094, ADR 0099): an instance's Profile follows them when it starts
        vec![
            ("@madar/editor".into(), "@nuah/editor".into()), ("@madar/editor-basic".into(), "@nuah/editor-basic".into()),
            ("@madar/features".into(), "@nuah/features".into()), ("@madar/previews".into(), "@nuah/previews".into()),
        ]
    }
    /// What setup starts from: Madar on SQLite in the home directory, with the web app and the console. No
    /// accounts: the first administrator is asked for during setup.
    fn starting_point(&self, home: &std::path::Path) -> Profile {
        let db = home.join("madar.db");
        let mut p = crate::profile_server(&db.to_string_lossy(), json!([]));
        save_copies(&mut p);
        p.enabled.extend(["@nuah/http", "@madar/web-react", "@nuah/console", "@nuah/features", "@nuah/inspect", "@nuah/storage"].map(String::from));
        p.grants.insert("@nuah/http".into(), vec!["serve".into()]);
        // the app is the React Face, at `/`; `/share/<id>` opens the same Face in its reader (ADR 0084)
        let http = p.settings.entry("@nuah/http".into()).or_insert_with(|| json!({}));
        http["root"] = json!("web-react");
        http["face_paths"] = json!({"/share": "web-react"});
        // the console changes the identity file (administrators only) and asks the shell to restart
        p.grants.insert("@nuah/console".into(), vec!["shell".into()]);
        p.grants.insert("@nuah/inspect".into(), vec!["inspect".into()]);
        p.grants.insert("@nuah/storage".into(), vec!["storage".into()]);
        // the Owner switches feature plugins from the app's settings (ADR 0080); the plugin refuses every platform plugin itself
        p.grants.insert("@nuah/features".into(), vec!["shell".into()]);
        p
    }
    /// A Profile of Madar 0.3.0 gives a plugin `call`: any Operation of any other. Now each is written down, and so is what a plugin hears
    /// and may stop, which was open to all of them. Only that old form is changed, so what a person takes away later stays away.
    fn upgrade_profile(&self, p: &mut Profile) -> Vec<String> {
        // asked first: what follows writes down what every plugin may do
        let new: Vec<&TakenOver> = TAKEN_OVER.iter().filter(|t| !p.enabled.iter().any(|e| e == t.now[0]) && !p.grants.contains_key(t.now[0])).collect();
        let mut notes = asked_one_by_one(p);
        for t in new {
            notes.extend(taken_over(p, t));
        }
        notes.extend(one_search(p));
        notes.extend(guard_moved(p));
        notes.extend(one_question(p));
        // who holds a permission may be said only of a plugin that is on, so one that is switched on later gets this then
        let catalog: Vec<Manifest> = crate::catalog().0.iter().map(|x| x.manifest()).collect();
        for (name, roles) in crate::grants::permissions() {
            // whose permission it is, by the plugin's own word: its id need not say
            let of = catalog.iter().find(|m| m.permissions.contains_key(&name)).map(|m| m.id.as_str());
            if TAKEN_OVER.iter().any(|t| of == Some(t.now[0]) && p.enabled.iter().any(|e| e == t.now[0])) {
                p.permissions.entry(name).or_insert(roles);
            }
        }
        // who may share was said of Madar's part; asked for directly, the plugin that keeps the links must be no wider
        if p.enabled.iter().any(|e| e == crate::grants::SHARING) {
            for what in ["create", "read", "allow"] {
                if let Some(roles) = p.permissions.get(&format!("shares.{what}")).cloned() {
                    p.permissions.entry(format!("sharing.{what}")).or_insert(roles);
                }
            }
        }
        notes
    }
    fn bootstrap(&self) -> Option<Box<dyn nuah_shell::Bootstrap>> {
        Some(Box::new(nuah_setup_web::SetupWeb::new()))
    }
}

/// Until 0.4.0 a plugin was granted `call` for everything; since then what each may do is written down.
fn asked_one_by_one(p: &mut Profile) -> Vec<String> {
    let ours: Vec<String> = full_catalog().0.iter().map(|x| x.manifest().id).collect();
    if !p.grants.iter().any(|(id, g)| ours.contains(id) && g.iter().any(|x| x == "call")) {
        return vec![];
    }
    let mut notes = vec!["what each plugin may do is written down one by one, instead of `call` for everything".to_string()];
    for (_, g) in p.grants.iter_mut().filter(|(id, _)| ours.contains(id)) {
        g.retain(|x| x != "call");
    }
    for (id, needed) in crate::grants::grants() {
        let has = p.grants.entry(id.clone()).or_default();
        for g in needed.into_iter().filter(|g| !has.contains(g)).collect::<Vec<_>>() {
            if !["call:", "event:", "hook:"].iter().any(|k| g.starts_with(k)) {
                notes.push(format!("{id} has a permission it did not have before: {g}"));
            }
            has.push(g);
        }
    }
    for (name, protection) in crate::grants::protections() {
        p.protections.entry(name).or_insert(protection);
    }
    if p.enabled.iter().any(|e| e == crate::grants::SPACES) {
        p.points.extend(crate::grants::points());
    }
    if let Some(dir) = save_copies(p) {
        notes.push(format!("a copy of the database is saved in {dir} before an upgrade changes it"));
    }
    notes
}
