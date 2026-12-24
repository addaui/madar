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

/// Comments moved out of `@madar/discussion` into a plugin of their own. A Profile that has never named it gets it, with what it and its
/// neighbours may do; one that names it, on or off, is left as it is.
fn comments_moved(p: &mut Profile) -> Vec<String> {
    use crate::grants::{grants, permissions, COMMENTS, COMMENTS_MOVE};
    const OLD: &str = "@madar/discussion";
    if !p.enabled.iter().any(|e| e == OLD) {
        return vec![];
    }
    p.enabled.extend([COMMENTS, COMMENTS_MOVE].map(String::from));
    for (who, needed) in grants() {
        let new = |g: &String| [COMMENTS, COMMENTS_MOVE].contains(&who.as_str()) || g.contains(&format!(":{COMMENTS}:")) || g.contains(&format!(":{OLD}:"));
        if !p.enabled.contains(&who) && !p.grants.contains_key(&who) {
            continue;
        }
        let had = p.grants.remove(&who).unwrap_or_default();
        let extra: Vec<String> = had.iter().filter(|g| !needed.contains(g) && !g.starts_with(&format!("event:{OLD}:"))).cloned().collect();
        let mut now: Vec<String> = needed.into_iter().filter(|g| had.contains(g) || new(g)).collect();
        now.extend(extra);
        p.grants.insert(who, now);
    }
    p.grants.entry(OLD.into()).or_default().retain(|g| !g.starts_with("event:") && !g.contains("knowledge.get") && !g.contains("tasks.get"));
    for (name, protection) in crate::grants::protections() {
        // what a Space can switch off has one more Operation; a guard that was taken away stays away
        if let Some(have) = p.protections.get_mut(&name) {
            *have = protection;
        }
    }
    for (name, roles) in permissions() {
        p.permissions.entry(name).or_insert(roles);
    }
    vec![format!("comments are kept by {COMMENTS} now; the ones written before are moved there at this start")]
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
        use crate::grants::COMMENTS;
        let knows_comments = p.enabled.iter().any(|e| e == COMMENTS) || p.grants.contains_key(COMMENTS);
        let mut notes = asked_one_by_one(p);
        if !knows_comments {
            notes.extend(comments_moved(p));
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
    if let Some(dir) = save_copies(p) {
        notes.push(format!("a copy of the database is saved in {dir} before an upgrade changes it"));
    }
    notes
}
