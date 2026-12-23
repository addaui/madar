// SPDX-License-Identifier: Apache-2.0
//! A small made-up workspace, written through Madar's own operations on a clock the test sets, so it holds the data real use leaves behind:
//! people who were let in and shut out, edits by two people at once, older versions, releases, deleted things. All of it is invented.

use madar_plugins::*;
use nuah_adapters::{AuthPassword, FixedClock, TestClock, TestIds};
use nuah_kernel::*;
use nuah_live::{b64, loro::ExportMode, new_doc, unb64, write_json, TextStyles};
use serde_json::{json, Value};
use std::sync::Arc;

pub const START: i64 = 1_700_000_000_000; // 14 November 2023, 22:13:20 UTC
/// Made up for these tests and used nowhere else.
pub const PASSWORD: &str = "made-up-passw0rd";
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

pub struct World {
    pub core: Core,
    pub clock: Arc<FixedClock>,
}

/// A picture whose bytes differ from every other's: the same pixel with its name after the end.
pub fn picture(name: &str) -> String {
    let mut b = unb64("png", PIXEL).unwrap();
    b.extend(name.as_bytes());
    b64(&b)
}
pub fn para(id: &str, t: &str) -> Value {
    json!({"type": "paragraph", "attrs": {"blockId": id}, "content": [{"type": "text", "text": t}]})
}
pub fn image(id: &str, file: &str) -> Value {
    json!({"type": "image", "attrs": {"blockId": id, "src": format!("/files/{file}"), "alt": ""}})
}
pub fn doc(content: Vec<Value>) -> Value {
    json!({"type": "doc", "content": content})
}
pub fn id(v: &Value) -> String {
    v["id"].as_str().expect("an id").to_string()
}

/// A new empty folder for one test's files.
pub fn folder() -> std::path::PathBuf {
    use std::sync::atomic::*;
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("madar-check-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Someone on an instance that takes the caller's word for who they are.
pub fn who(n: &str) -> Identity {
    Identity::new(n, n, &["member"])
}

impl World {
    /// An instance without accounts, where sharing was allowed: quick to start, for the checks that need many things and few people.
    pub fn plain(path: &str, settings: &[(&str, Value)]) -> World {
        let mut p = profile_test(settings);
        p.enabled.retain(|e| e != "@nuah/db-memory");
        p.enabled.push("@nuah/db-sqlite".into());
        p.settings.insert("@nuah/db-sqlite".into(), json!({"path": path}));
        let clock = FixedClock::at(START);
        let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock.clone())), Arc::new(TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"));
        let w = World { core, clock };
        w.ok(&Identity::new("root", "root", &["member", "admin"]), "shares.acknowledge", json!({}));
        w
    }
    /// Opens a file with password accounts. `fresh` ids and accounts only when the story is first written.
    pub fn open(path: &str, at: i64, fresh: bool) -> World {
        let accounts: Vec<Value> = if fresh {
            [("alice", "member"), ("bob", "member"), ("carol", "member"), ("dave", "member"), ("vera", "viewer"), ("mallory", "member")].iter()
                .map(|(n, r)| json!({"username": n, "password_hash": AuthPassword::hash_password(PASSWORD), "roles": [r]})).collect()
        } else { vec![] };
        let mut p = profile_server(path, json!(accounts));
        p.enabled.retain(|e| e != "@nuah/clock-system" && !(fresh && e == "@nuah/ids-random") && e != "@nuah/log-console");
        p.enabled.push("@nuah/clock-fixed".into());
        // what is removed is deleted for good at once, as every release up to 0.3.0 did, so one story describes them all
        p.settings.insert("@madar/files".into(), json!({"keep_removed_days": 0}));
        if fresh {
            p.enabled.push("@nuah/ids-sequential".into());
        }
        let clock = FixedClock::at(at);
        let core = Core::start(&distribution_with(p, vec![Arc::new(TestClock(clock.clone())), Arc::new(TestIds)])).unwrap_or_else(|e| panic!("{e:#?}"));
        World { core, clock }
    }
    pub fn sign_in(&self, name: &str) -> Identity {
        let out = self.core.call_as(&Identity::new("", "", &[]), "auth.sign_in", json!({"username": name, "password": PASSWORD}), None).unwrap_or_else(|e| panic!("{name}: {e}")).output;
        serde_json::from_value(out["who"].clone()).unwrap()
    }
    pub fn call(&self, who: &Identity, op: &str, input: Value) -> Result<Value> {
        self.core.call_as(who, op, input, None).map(|r| r.output)
    }
    /// A call that must work; a second passes after it, so nothing shares a time unless the test wants that.
    pub fn ok(&self, who: &Identity, op: &str, input: Value) -> Value {
        let out = self.call(who, op, input.clone()).unwrap_or_else(|e| panic!("{op} {input} failed: {e}"));
        self.clock.advance(1000);
        out
    }
    /// The public operations, as a stranger's browser calls them.
    pub fn public(&self, op: &str, input: Value) -> Result<Value> {
        self.core.call(CallRequest { credential: None, op: op.into(), input, key: None, contract: None }).map(|r| r.output)
    }
    pub fn settle(&self) {
        for _ in 0..100 {
            if self.core.drain_listeners().unwrap() == 0 {
                return;
            }
        }
        panic!("the listeners never came to rest");
    }
    /// One person's browser with a page open: gives the update for an edit made without having seen anyone else's.
    fn offline_edit(&self, who: &Identity, at: &Value, peer: u64, to: &Value) -> String {
        let got = self.call(who, "knowledge.body.pull", at.clone()).unwrap();
        let d = new_doc(&TextStyles::default());
        d.set_peer_id(peer).unwrap();
        d.import(&unb64("u", got["update"].as_str().unwrap()).unwrap()).unwrap();
        let before = d.oplog_vv();
        write_json(&d, to).unwrap();
        b64(&d.export(ExportMode::updates(&before)).unwrap())
    }
}

pub fn write(path: &str) {
    let w = World::open(path, START, true);
    let [al, bo, ca, da, ve] = ["alice", "bob", "carol", "dave", "vera"].map(|n| w.sign_in(n));
    let up = |name: &str, project: Option<&str>| {
        let mut i = json!({"name": name, "data": picture(name)});
        if let Some(p) = project { i["project"] = json!(p); }
        id(&w.ok(&al, "files.upload", i))
    };

    // a Space three people were let into, and one shut out again
    let crew = id(&w.ok(&al, "spaces.create", json!({"name": "Crew"})));
    for (n, r) in [("bob", "admin"), ("dave", "member"), ("carol", "member")] {
        w.ok(&al, "spaces.share", json!({"space": crew, "username": n, "role": r}));
    }
    w.ok(&al, "spaces.unshare", json!({"space": crew, "subject": ca.subject}));

    let attrs = json!([{"key": "estimate", "label": "Estimate", "type": "number"}]);
    let alpha = id(&w.ok(&al, "projects.create", json!({"name": "Alpha", "attributes": attrs})));
    for (n, l) in [("bob", "editor"), ("vera", "viewer"), ("carol", "editor")] {
        w.ok(&al, "projects.share", json!({"project": alpha, "username": n, "level": l}));
    }
    let beta = id(&w.ok(&da, "projects.create", json!({"name": "Beta", "space": crew})));
    w.ok(&da, "tasks.create", json!({"project": beta, "title": "Order chairs"}));

    // tasks
    let urgent = id(&w.ok(&al, "tasks.labels.create", json!({"project": alpha, "name": "urgent", "color": "#ff0000"})));
    let plan = id(&w.ok(&al, "tasks.create", json!({"project": alpha, "title": "Write plan", "assignee": bo.subject, "labels": [urgent], "due": "2023-12-01", "priority": 7, "custom": {"estimate": 5}, "description": doc(vec![para("d", "Two pages at most")])})));
    w.ok(&bo, "tasks.create", json!({"project": alpha, "title": "Draft outline", "parent": plan}));
    let old = id(&w.ok(&al, "tasks.create", json!({"project": alpha, "title": "Old idea"})));
    w.ok(&al, "tasks.update", json!({"project": alpha, "id": old, "archived": true}));
    let wrong = id(&w.ok(&bo, "tasks.create", json!({"project": alpha, "title": "Made by mistake"})));
    w.ok(&bo, "tasks.remove", json!({"project": alpha, "id": wrong}));
    let weekly = id(&w.ok(&al, "tasks.create", json!({"project": alpha, "title": "Weekly review", "due": "2023-11-20", "repeat": {"every": 1, "unit": "week"}})));
    w.ok(&bo, "tasks.update", json!({"project": alpha, "id": weekly, "status": "done"}));
    let hers = id(&w.ok(&al, "tasks.create", json!({"project": alpha, "title": "Ask carol", "assignee": ca.subject})));
    w.settle();
    w.ok(&al, "projects.unshare", json!({"project": alpha, "subject": ca.subject}));
    w.settle();
    let _ = hers;

    // comments: a thread, two written in the same millisecond, and one taken back
    let first = id(&w.ok(&al, "discussion.add", json!({"project": alpha, "task": plan, "body": "Who starts?"})));
    w.ok(&bo, "discussion.add", json!({"project": alpha, "task": plan, "body": "I do", "parent": first}));
    for (p, t) in [(&al, "Same moment, alice"), (&bo, "Same moment, bob")] {
        w.call(p, "discussion.add", json!({"project": alpha, "task": plan, "body": t})).unwrap();
    }
    w.clock.advance(1000);
    let oops = id(&w.ok(&bo, "discussion.add", json!({"project": alpha, "task": plan, "body": "Wrong task"})));
    w.ok(&bo, "discussion.remove", json!({"project": alpha, "id": oops}));

    // a page whose first picture lives on only in an older version and an older release
    let (pic1, pic2) = (up("first.png", Some(&alpha)), up("second.png", Some(&alpha)));
    let v1 = doc(vec![para("a", "The first design"), image("i", &pic1)]);
    let design = id(&w.ok(&al, "knowledge.create", json!({"project": alpha, "title": "Design", "body": v1})));
    let at = json!({"project": alpha, "id": design});
    w.ok(&al, "knowledge.update", json!({"project": alpha, "id": design, "tags": ["draft", "ui"]}));
    w.ok(&al, "knowledge.create", json!({"project": alpha, "title": "Colours", "parent": design, "body": doc(vec![para("a", "Blue and grey")])}));
    w.ok(&bo, "discussion.add", json!({"project": alpha, "page": design, "block": "a", "body": "Looks good"}));
    w.settle();
    let pinned = id(&w.ok(&al, "shares.create_page", json!({"project": alpha, "page": design, "include_children": true})));
    w.clock.advance(11 * 60_000);
    let v2 = doc(vec![para("a", "The second design"), image("i", &pic2)]);
    w.ok(&al, "knowledge.update", json!({"project": alpha, "id": design, "body": v2}));
    let v = w.ok(&al, "knowledge.versions", at.clone())["versions"][0]["id"].clone();
    w.ok(&al, "knowledge.version_name", json!({"project": alpha, "id": design, "version": v, "name": "Before the change"}));
    w.clock.advance(11 * 60_000);
    // alice and bob type into the same line without having seen each other's change
    let ua = w.offline_edit(&al, &at, 101, &doc(vec![para("a", "The second big design"), image("i", &pic2)]));
    let ub = w.offline_edit(&bo, &at, 202, &doc(vec![para("a", "The second design!"), image("i", &pic2)]));
    for (p, u) in [(&al, ua), (&bo, ub)] {
        w.ok(p, "knowledge.body.push", json!({"project": alpha, "id": design, "update": u, "client": p.display}));
    }
    w.settle();
    w.ok(&al, "shares.publish", json!({"id": pinned}));
    w.ok(&al, "shares.publish", json!({"id": pinned, "release": 1}));
    let bad = id(&w.ok(&bo, "knowledge.create", json!({"project": alpha, "title": "Not needed", "body": doc(vec![para("a", "x")])})));
    w.ok(&bo, "knowledge.delete", json!({"project": alpha, "id": bad}));

    // alice's own things
    let (sky, leaf) = (up("sky.png", None), up("leaf.png", None));
    let diary = id(&w.ok(&al, "pages.create", json!({"title": "Diary", "body": doc(vec![para("a", "يوم جميل"), para("b", "A good day")])})));
    w.ok(&al, "pages.update", json!({"id": diary, "settings": {"bg_image": format!("/files/{sky}")}}));
    w.ok(&al, "pages.style_save", json!({"name": "Autumn", "settings": {"bg_image": format!("/files/{leaf}")}}));

    // other ways to share, one of them ended
    w.ok(&al, "shares.create_page", json!({"page": diary, "mode": "live", "audience": "pin", "pin": "12345678"}));
    w.ok(&al, "shares.create_page", json!({"page": diary, "audience": "people", "people": ["bob"]}));
    let ended = id(&w.ok(&al, "shares.create_page", json!({"page": diary})));
    w.ok(&al, "shares.revoke", json!({"id": ended}));
    w.ok(&da, "knowledge.create", json!({"project": beta, "title": "Welcome", "body": doc(vec![para("a", "Hello crew")])}));
    w.ok(&bo, "shares.create_space", json!({"space": crew, "subdomain": "crew-site"}));

    // a project that is gone, with what was in it
    let gone = id(&w.ok(&al, "projects.create", json!({"name": "Cancelled"})));
    w.ok(&al, "tasks.create", json!({"project": gone, "title": "Never done"}));
    up("lost.png", Some(&gone));
    w.settle();
    w.ok(&al, "projects.delete", json!({"project": gone}));
    w.settle();
    // alice has read her messages, bob has not
    w.ok(&al, "inbox.read", json!({}));
    w.settle();
    let _ = ve;
}
