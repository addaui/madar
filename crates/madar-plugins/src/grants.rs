// SPDX-License-Identifier: Apache-2.0
//! What each plugin may do beyond its own work, written down one by one. The Core refuses what is missing here, and a test refuses what
//! no plugin asks for, so a plugin that starts to need more is noticed by whoever reads this file.

use nuah_kernel::*;
use std::collections::BTreeMap;

pub const PROJECTS: &str = "@madar/projects";
const TASKS: &str = "@madar/tasks";
pub const PAGES: &str = "@madar/pages";
const DISCUSSION: &str = "@madar/discussion";
pub const SPACES: &str = "@madar/spaces";
pub const FILES: &str = "@madar/files";
pub const SEARCH: &str = "@madar/search";
pub const ENTITIES: &str = "@nuah/entities";
pub const ACCESS: &str = "@nuah/access";
pub const COMMENTS: &str = "@nuah/comments";
pub const COMMENTS_MOVE: &str = "@madar/comments-move";
pub const HISTORY: &str = "@nuah/history";
pub const ACTIVITY: &str = "@nuah/activity";
pub const EXPORTS: &str = "@nuah/export";
pub const HISTORY_MOVE: &str = "@madar/history-move";
pub const SHARING: &str = "@nuah/sharing";
pub const SHARES_MOVE: &str = "@madar/shares-move";
const SHARES: &str = "@madar/shares";

/// Capabilities of the Core itself.
const OWN: &[(&str, &[&str])] = &[
    (PROJECTS, &["emit"]), (TASKS, &["emit"]), (DISCUSSION, &["emit"]), (COMMENTS, &["emit"]), (COMMENTS_MOVE, &["serve"]), (HISTORY_MOVE, &["serve"]), (PAGES, &["emit"]), (SPACES, &["emit"]), (SHARES, &["emit"]), (SHARING, &["emit"]), (FILES, &["emit"]), (SHARES_MOVE, &["serve"]), ("@madar/notify-inbox", &["emit"]),
    ("@nuah/prefs", &["emit"]), ("@nuah/appearance", &["emit"]), ("@nuah/fonts", &["net"]),
    ("@nuah/schedule", &["serve", "delegate"]), ("@nuah/triggers", &["serve", "delegate"]),
];

/// Who calls which Operations of whom, always as the person who is asking.
const CALLS: &[(&str, &str, &[&str])] = &[
    (TASKS, PROJECTS, &["projects.get", "projects.list", "projects.members"]),
    (TASKS, SPACES, &["spaces.list"]),
    (DISCUSSION, PROJECTS, &["projects.get"]),
    (PAGES, DISCUSSION, &["discussion.rights"]),
    (PAGES, "@madar/export", &["export.rights"]),
    (DISCUSSION, COMMENTS, &["comments.add", "comments.list", "comments.counts", "comments.remove", "comments.import"]),
    (COMMENTS_MOVE, DISCUSSION, &["discussion.move"]),
    ("@madar/audit", HISTORY, &["history.list", "history.import"]),
    (HISTORY_MOVE, "@madar/audit", &["audit.move"]),
    (PAGES, PROJECTS, &["projects.get", "projects.list"]),
    (PAGES, SPACES, &["spaces.list"]),
    (PAGES, "@nuah/editor", &["editor.elements"]),
    // whether a feature is on in the Space a project is in
    (PROJECTS, SPACES, &["spaces.check"]),
    ("@madar/files", PROJECTS, &["projects.get"]),
    (SHARES, PAGES, &["knowledge.get", "pages.get"]),
    (SHARES, SHARING, &["sharing.options", "sharing.acknowledge", "sharing.unacknowledge", "sharing.create", "sharing.list", "sharing.update", "sharing.publish", "sharing.releases", "sharing.status", "sharing.revoke",
        "sharing.open", "sharing.open_signed", "sharing.file", "sharing.file_signed", "sharing.import"]),
    (SHARES_MOVE, SHARES, &["shares.move"]),
    (SHARES, "@nuah/editor", &["editor.elements"]),
    (SHARES, "@nuah/fonts", &["fonts.families"]),
    ("@madar/refs", "@nuah/entities", &["entities.backlinks"]),
    (SEARCH, ENTITIES, &["entities.find"]),
    ("@madar/timeline", ACTIVITY, &["activity.feed"]),
    ("@madar/export", PROJECTS, &["projects.get"]),
    ("@madar/export", EXPORTS, &["exports.make"]),
    // who may do what with an item, before anything of it is given
    (COMMENTS, ACCESS, &["access.may"]),
    (HISTORY, ACCESS, &["access.may"]),
    (SHARING, ACCESS, &["access.may"]),
    (EXPORTS, ACCESS, &["access.may"]),
    // what a schedule or a rule may do for its person, and no more
    ("@nuah/actions", "@madar/notify", &["notify.me"]),
    ("@nuah/actions", TASKS, &["tasks.create"]),
    ("@nuah/schedule", "@nuah/actions", &["actions.check", "actions.run"]),
    ("@nuah/triggers", "@nuah/actions", &["actions.check", "actions.run", "actions.note"]),
];

/// Who hears which Events of whom.
const HEARS: &[(&str, &str, &[&str])] = &[
    (TASKS, PROJECTS, &["projects.deleted", "projects.unshared"]),
    (PAGES, PROJECTS, &["projects.deleted"]),
    // comments go with what they are on
    (COMMENTS, TASKS, &["tasks.removed"]),
    (COMMENTS, PAGES, &["pages.removed"]),
    // a Space that is gone takes its site along
    (SHARING, SPACES, &["spaces.deleted"]),
    ("@madar/notify", TASKS, &["tasks.assigned", "tasks.completed"]),
    // what a person may have a rule for
    ("@nuah/triggers", TASKS, &["tasks.assigned", "tasks.completed"]),
    ("@nuah/triggers", PAGES, &["pages.created"]),
    ("@nuah/triggers", COMMENTS, &["comments.added"]),
    // where files are used: every Event that carries references
    ("@madar/files", PROJECTS, &["projects.deleted"]),
    ("@madar/files", TASKS, &["tasks.created", "tasks.recurred", "tasks.updated", "tasks.removed"]),
    ("@madar/files", PAGES, &["pages.created", "pages.updated", "pages.removed", "pages.style.saved", "pages.style.removed"]),
    ("@madar/files", COMMENTS, &["comments.added", "comments.imported", "comments.removed"]),
    ("@madar/files", DISCUSSION, &["discussion.removed"]),
    ("@madar/files", SHARING, &["sharing.released", "sharing.dropped"]),
    ("@madar/files", SHARES, &["shares.dropped"]),
    // the index: every Event that announces an entity or references
    ("@nuah/entities", TASKS, &["tasks.created", "tasks.recurred", "tasks.updated", "tasks.moved", "tasks.removed"]),
    ("@nuah/entities", PAGES, &["pages.created", "pages.updated", "pages.moved", "pages.removed", "pages.style.saved", "pages.style.removed"]),
    ("@nuah/entities", COMMENTS, &["comments.added", "comments.imported", "comments.removed"]),
    ("@nuah/entities", DISCUSSION, &["discussion.removed"]),
    (ENTITIES, FILES, &["files.announced", "files.removed"]),
    // the history of a project: everything that happens in one
    (HISTORY, PROJECTS, &["projects.created", "projects.updated", "projects.deleted", "projects.shared", "projects.unshared"]),
    (HISTORY, TASKS, &["tasks.created", "tasks.recurred", "tasks.updated", "tasks.moved", "tasks.removed", "tasks.assigned", "tasks.completed", "tasks.label_created", "tasks.label_removed"]),
    (HISTORY, PAGES, &["pages.created", "pages.updated", "pages.moved", "pages.removed", "pages.style.saved", "pages.style.removed"]),
    (HISTORY, COMMENTS, &["comments.added", "comments.removed"]),
];

/// What a Space can switch off: the Operations that must not run before Projects has asked Spaces whether the feature is on there. The
/// plugins say the same themselves (`spaces.feature`); here the operator agrees to it, and a test holds the two together.
pub const SPACE_GUARDED: &[(&str, &[&str])] = &[
    (TASKS, &["tasks.create", "tasks.get", "tasks.labels.create", "tasks.labels.list", "tasks.labels.remove", "tasks.list", "tasks.move", "tasks.query", "tasks.remove", "tasks.stats", "tasks.update"]),
    (DISCUSSION, &["discussion.add", "discussion.block_counts", "discussion.list", "discussion.remove", "discussion.rights"]),
    (PAGES, &["knowledge.blocks", "knowledge.blocks.delete", "knowledge.blocks.insert", "knowledge.blocks.move", "knowledge.blocks.update", "knowledge.body.pull", "knowledge.body.push", "knowledge.create", "knowledge.delete", "knowledge.get", "knowledge.list", "knowledge.move", "knowledge.presence", "knowledge.restore", "knowledge.search",
        "knowledge.set_task", "knowledge.tags", "knowledge.update", "knowledge.version", "knowledge.version_name", "knowledge.versions"]),
    ("@madar/audit", &["audit.list", "audit.rights"]),
    ("@madar/export", &["export.project", "export.rights"]),
    ("@madar/timeline", &["timeline.feed"]),
];

/// Who may look at a call of another plugin before it runs, and refuse it: the fields it sees.
fn stops(owner: &str, op: &str, reads: &str) -> String {
    format!("hook:before:{owner}:{op}:reads={reads};veto")
}

pub fn grants() -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (who, what) in OWN {
        out.entry(who.to_string()).or_default().extend(what.iter().map(|w| w.to_string()));
    }
    for (kind, table) in [("call", CALLS), ("event", HEARS)] {
        for (who, of, names) in table {
            out.entry(who.to_string()).or_default().extend(names.iter().map(|n| format!("{kind}:{of}:{n}")));
        }
    }
    for (of, ops) in SPACE_GUARDED {
        out.entry(PROJECTS.into()).or_default().extend(ops.iter().map(|op| stops(of, op, "project")));
    }
    out.entry(TASKS.into()).or_default().push(stops(PROJECTS, "projects.update", "project,statuses"));
    out
}

/// Who holds a permission no role has by itself.
pub fn permissions() -> BTreeMap<String, Vec<String>> {
    BTreeMap::from([
        // who may look at a project may read what is said there
        ("comments.read".to_string(), ["admin", "member", "viewer"].map(String::from).to_vec()),
        ("comments.import".to_string(), vec![format!("plugin:{COMMENTS_MOVE}")]),
        // whose history it is decides who reads it
        ("history.read".to_string(), ["admin", "member", "viewer"].map(String::from).to_vec()),
        ("activity.read".to_string(), ["admin", "member", "viewer"].map(String::from).to_vec()),
        ("sharing.import".to_string(), vec![format!("plugin:{SHARES_MOVE}")]),
        ("exports.read".to_string(), ["admin", "member", "viewer"].map(String::from).to_vec()),
        ("history.import".to_string(), vec![format!("plugin:{HISTORY_MOVE}")]),
    ])
}

/// The work that stops, instead of running unchecked, when nobody asks whether a feature is on. An instance remembers what it was told
/// last: a change to this list raises the revision, or the next version does not start on an older instance.
pub fn protections() -> BTreeMap<String, Protection> {
    let operations = SPACE_GUARDED.iter().flat_map(|(_, ops)| ops.iter().map(|op| op.to_string())).collect();
    BTreeMap::from([("space-features".to_string(), Protection { revision: 3, operations, stage: Stage::Before, providers: vec![PROJECTS.into()], retired: false })])
}

/// Who has to answer when a point is asked: a Space is not deleted while the plugin that knows its projects is off.
pub fn points() -> BTreeMap<String, PointChoice> {
    BTreeMap::from([("spaces.holding".to_string(), PointChoice { on_failure: None, needs: vec![PROJECTS.into()] })])
}
