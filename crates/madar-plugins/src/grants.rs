// SPDX-License-Identifier: Apache-2.0
//! What each plugin may do beyond its own work, written down one by one. The Core refuses what is missing here, and a test refuses what
//! no plugin asks for, so a plugin that starts to need more is noticed by whoever reads this file.

use nuah_kernel::*;
use std::collections::BTreeMap;

const PROJECTS: &str = "@madar/projects";
const TASKS: &str = "@madar/tasks";
const PAGES: &str = "@madar/pages";
const DISCUSSION: &str = "@madar/discussion";
const SPACES: &str = "@madar/spaces";

/// Capabilities of the Core itself.
const OWN: &[(&str, &[&str])] = &[
    (PROJECTS, &["emit"]), (TASKS, &["emit"]), (DISCUSSION, &["emit"]), (PAGES, &["emit"]), (SPACES, &["emit"]), ("@madar/shares", &["emit"]), ("@madar/notify-inbox", &["emit"]),
    ("@nuah/prefs", &["emit"]), ("@nuah/appearance", &["emit"]), ("@nuah/fonts", &["net"]),
    ("@nuah/schedule", &["serve", "delegate"]), ("@nuah/triggers", &["serve", "delegate"]),
];

/// Who calls which Operations of whom, always as the person who is asking.
const CALLS: &[(&str, &str, &[&str])] = &[
    (TASKS, PROJECTS, &["projects.get", "projects.list", "projects.members"]),
    (TASKS, SPACES, &["spaces.list"]),
    (DISCUSSION, PROJECTS, &["projects.get"]),
    (DISCUSSION, TASKS, &["tasks.get"]),
    (DISCUSSION, PAGES, &["knowledge.get"]),
    (PAGES, PROJECTS, &["projects.list"]),
    (PAGES, SPACES, &["spaces.list"]),
    (PAGES, "@nuah/editor", &["editor.elements"]),
    // a Space deleted with everything in it
    (SPACES, PROJECTS, &["projects.delete"]),
    ("@madar/files", PROJECTS, &["projects.get"]),
    ("@madar/shares", PAGES, &["knowledge.get", "pages.get"]),
    ("@madar/shares", "@nuah/editor", &["editor.elements"]),
    ("@madar/shares", "@nuah/fonts", &["fonts.families"]),
    ("@madar/refs", "@nuah/entities", &["entities.backlinks"]),
    ("@madar/search", "@nuah/entities", &["entities.search"]),
    ("@madar/search", PROJECTS, &["projects.list"]),
    ("@madar/search", SPACES, &["spaces.list"]),
    ("@madar/timeline", PROJECTS, &["projects.get"]),
    ("@madar/export", PROJECTS, &["projects.get"]),
    ("@madar/export", TASKS, &["tasks.list", "tasks.labels.list"]),
    ("@madar/export", DISCUSSION, &["discussion.list"]),
    // what a schedule or a rule may do for its person, and no more
    ("@nuah/actions", "@madar/notify", &["notify.me"]),
    ("@nuah/actions", TASKS, &["tasks.create"]),
    ("@nuah/schedule", "@nuah/actions", &["actions.check", "actions.run"]),
    ("@nuah/triggers", "@nuah/actions", &["actions.check", "actions.run", "actions.note"]),
];

/// Who hears which Events of whom.
const HEARS: &[(&str, &str, &[&str])] = &[
    (TASKS, PROJECTS, &["projects.deleted", "projects.unshared"]),
    (DISCUSSION, PROJECTS, &["projects.deleted"]),
    (PAGES, PROJECTS, &["projects.deleted"]),
    (DISCUSSION, TASKS, &["tasks.removed"]),
    (DISCUSSION, PAGES, &["pages.removed"]),
    ("@madar/shares", SPACES, &["spaces.deleted"]),
    ("@madar/notify", TASKS, &["tasks.assigned", "tasks.completed"]),
    // what a person may have a rule for
    ("@nuah/triggers", TASKS, &["tasks.assigned", "tasks.completed"]),
    ("@nuah/triggers", PAGES, &["pages.created"]),
    ("@nuah/triggers", DISCUSSION, &["discussion.added"]),
    // where files are used: every Event that carries references
    ("@madar/files", PROJECTS, &["projects.deleted"]),
    ("@madar/files", TASKS, &["tasks.created", "tasks.recurred", "tasks.updated", "tasks.removed"]),
    ("@madar/files", PAGES, &["pages.created", "pages.updated", "pages.removed", "pages.style.saved", "pages.style.removed"]),
    ("@madar/files", DISCUSSION, &["discussion.added", "discussion.removed"]),
    ("@madar/files", "@madar/shares", &["shares.released", "shares.dropped"]),
    // the index: every Event that announces an entity or references
    ("@nuah/entities", TASKS, &["tasks.created", "tasks.recurred", "tasks.updated", "tasks.moved", "tasks.removed"]),
    ("@nuah/entities", PAGES, &["pages.created", "pages.updated", "pages.moved", "pages.removed", "pages.style.saved", "pages.style.removed"]),
    ("@nuah/entities", DISCUSSION, &["discussion.added", "discussion.removed"]),
    ("@nuah/entities", "@madar/shares", &["shares.released", "shares.dropped"]),
    // the history of a project: everything that happens in one
    ("@madar/audit", PROJECTS, &["projects.created", "projects.updated", "projects.deleted", "projects.shared", "projects.unshared"]),
    ("@madar/audit", TASKS, &["tasks.created", "tasks.recurred", "tasks.updated", "tasks.moved", "tasks.removed", "tasks.assigned", "tasks.completed", "tasks.label_created", "tasks.label_removed"]),
    ("@madar/audit", PAGES, &["pages.created", "pages.updated", "pages.moved", "pages.removed", "pages.style.saved", "pages.style.removed"]),
    ("@madar/audit", DISCUSSION, &["discussion.added", "discussion.removed"]),
];

/// What a Space can switch off: the Operations that must not run before Spaces has said the feature is on there.
pub const SPACE_GUARDED: &[(&str, &[&str])] = &[
    (TASKS, &["tasks.create", "tasks.get", "tasks.labels.create", "tasks.labels.list", "tasks.labels.remove", "tasks.list", "tasks.move", "tasks.query", "tasks.remove", "tasks.stats", "tasks.update"]),
    (DISCUSSION, &["discussion.add", "discussion.block_counts", "discussion.list", "discussion.remove"]),
    (PAGES, &["knowledge.blocks", "knowledge.blocks.delete", "knowledge.blocks.insert", "knowledge.blocks.move", "knowledge.blocks.update", "knowledge.body.pull", "knowledge.body.push", "knowledge.create", "knowledge.delete", "knowledge.get", "knowledge.list", "knowledge.move", "knowledge.presence", "knowledge.restore", "knowledge.search",
        "knowledge.set_task", "knowledge.tags", "knowledge.update", "knowledge.version", "knowledge.version_name", "knowledge.versions"]),
    ("@madar/audit", &["audit.list"]),
    ("@madar/export", &["export.project"]),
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
        out.entry(SPACES.into()).or_default().extend(ops.iter().map(|op| stops(of, op, "project")));
    }
    out.entry(TASKS.into()).or_default().push(stops(PROJECTS, "projects.update", "project,statuses"));
    out
}

/// The work that stops, instead of running unchecked, when Spaces cannot say whether a feature is on.
pub fn protections() -> BTreeMap<String, Protection> {
    let operations = SPACE_GUARDED.iter().flat_map(|(_, ops)| ops.iter().map(|op| op.to_string())).collect();
    BTreeMap::from([("space-features".to_string(), Protection { revision: 1, operations, stage: Stage::Before, providers: vec![SPACES.into()], retired: false })])
}
