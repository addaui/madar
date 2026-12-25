// SPDX-License-Identifier: Apache-2.0
//! The configuration of an instance set up by Madar 0.3.0 (`fixtures/upgrade/nuah-0.3.0.json`, written by its own setup): this version brings
//! it up to date by itself, says what it changed, and leaves alone what a person chose.

use madar_plugins::*;
use nuah_kernel::*;
use nuah_shell::Product;
use serde_json::{json, Value};

fn old() -> Profile {
    let v: Value = serde_json::from_str(include_str!("fixtures/upgrade/nuah-0.3.0.json")).unwrap();
    setup::profile_from_json(&v).unwrap()
}
/// What the file would hold.
fn saved(p: &Profile) -> Value {
    serde_json::to_value(p).unwrap()
}
fn problems(p: &Profile) -> Vec<String> {
    Core::check_for_setup(&Distribution { name: "madar".into(), catalog: full_catalog(), profile: p.clone() }).into_iter().map(|x| x.message).collect()
}
fn upgraded(mut p: Profile) -> (Profile, Vec<String>) {
    let notes = Madar.upgrade_profile(&mut p);
    (p, notes)
}

#[test]
fn a_configuration_of_0_3_0_is_brought_up_to_date() {
    assert!(!problems(&old()).is_empty(), "as it is, this version refuses it");
    let (p, notes) = upgraded(old());
    assert_eq!(problems(&p), Vec::<String>::new());
    assert_eq!(p.protections, grants::protections(), "work a Space can switch off is guarded, as in a new instance");
    for (who, what) in grants::grants() {
        assert_eq!(p.grants.get(&who), Some(&what), "{who} may do what it may in a new instance");
    }
    assert!(notes.iter().any(|n| n.contains("@madar/shares") && n.contains("emit")), "a right that is new is named: {notes:?}");
}

#[test]
fn an_upgraded_instance_keeps_a_copy_of_the_database_beside_it() {
    let (p, notes) = upgraded(old());
    assert_eq!(p.settings["@nuah/db-sqlite"], json!({"path": "/data/madar.db", "backup_dir": "/data/backups"}));
    assert!(notes.iter().any(|n| n.contains("/data/backups")), "{notes:?}");
}

/// A copy is something the SQLite plugin saves: with PostgreSQL there is none, and saying so would be a false comfort.
#[test]
fn no_copy_is_promised_when_the_data_is_in_another_database() {
    let mut p = old();
    p.enabled.retain(|e| e != "@nuah/db-sqlite");
    p.enabled.push("@nuah/db-postgres".into());
    let before = p.settings.get("@nuah/db-sqlite").cloned();
    let (p, notes) = upgraded(p);
    assert!(!notes.iter().any(|n| n.contains("copy of the database")), "{notes:?}");
    assert_eq!(p.settings.get("@nuah/db-sqlite").cloned(), before);
}

#[test]
fn a_new_instance_keeps_a_copy_too() {
    let p = Madar.starting_point(std::path::Path::new("/data"));
    assert_eq!(p.settings["@nuah/db-sqlite"], json!({"path": "/data/madar.db", "backup_dir": "/data/backups"}));
}

#[test]
fn it_happens_once() {
    let (p, _) = upgraded(old());
    let (again, notes) = upgraded(p.clone());
    assert_eq!((saved(&again), notes), (saved(&p), vec![]));
}

/// A person who takes something away from an instance of this version is not overruled at the next start.
#[test]
fn what_was_chosen_in_this_version_is_left_alone() {
    let mut p = Madar.starting_point(std::path::Path::new("/data"));
    p.grants.get_mut("@madar/shares").unwrap().retain(|g| g != "emit");
    p.settings.insert("@nuah/db-sqlite".into(), json!({"path": "/data/madar.db"}));
    p.protections.clear();
    let (same, notes) = upgraded(p.clone());
    assert_eq!((saved(&same), notes), (saved(&p), vec![]));
}

#[test]
fn what_a_person_chose_in_0_3_0_is_kept() {
    let mut p = old();
    p.enabled.retain(|e| e != "@madar/shares" && e != "@madar/quota");
    p.enabled.push("@acme/own".into());
    p.grants.insert("@acme/own".into(), vec!["call".into(), "net".into()]);
    p.settings.insert("@nuah/db-sqlite".into(), json!({"path": "/data/madar.db", "backup_dir": "/elsewhere"}));
    p.settings.insert("@madar/quota".into(), json!({"max_tasks": 7}));
    p.permissions.insert("tasks.write".into(), vec!["admin".into()]);
    let (q, notes) = upgraded(p.clone());
    assert!(!notes.is_empty());
    // comments, history and the timeline have plugins of their own since, which ask one more who may do what; nothing else is switched on, and nothing chosen is changed
    p.enabled.extend([grants::COMMENTS, grants::COMMENTS_MOVE, grants::HISTORY, grants::HISTORY_MOVE, grants::ACTIVITY, grants::EXPORTS, grants::ACCESS].map(String::from));
    // sharing was off, so nothing is said of the plugin that keeps the links
    p.permissions.extend(grants::permissions().into_iter().filter(|(k, _)| !k.starts_with("sharing.")));
    assert_eq!((&q.enabled, &q.settings, &q.permissions), (&p.enabled, &p.settings, &p.permissions));
    assert_eq!(q.grants["@acme/own"], vec!["call", "net"], "what a plugin of somebody else may do is for the operator to say");
    assert_eq!((&q.grants["@nuah/console"], &q.grants["@nuah/http"]), (&vec!["shell".to_string()], &vec!["serve".to_string()]));
    assert!(q.grants["@nuah/fonts"].contains(&"net".to_string()));
}

/// The features a person can switch off, each off in the old file.
#[test]
fn it_starts_with_any_one_feature_switched_off() {
    let mut wrong = vec![];
    for off in ["@madar/quota", "@madar/shares", "@madar/search", "@madar/refs", "@madar/export", "@madar/audit", "@madar/notify", "@madar/timeline", "@madar/task-block", "@nuah/emoji", "@nuah/mermaid", "@nuah/features"] {
        let mut p = old();
        p.enabled.retain(|e| e != off);
        // such a file never started: another plugin that is on needs this one, by its name or for a point it defines
        let before: Vec<String> = problems(&p).into_iter().filter(|m| m.contains("needs") || m.contains("requires") || m.contains("uses the extension point")).collect();
        let after = problems(&upgraded(p).0);
        if !after.is_empty() && before.is_empty() {
            wrong.push(format!("{off}: {after:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// 0.4.0 reviewed `@madar/web-react` as 0.1.0 and it declares more now: without a higher version an installation of 0.4.0 does not start.
#[test]
fn the_web_app_says_a_new_version_since_what_it_declares_changed() {
    let m = full_catalog().0.iter().map(|p| p.manifest()).find(|m| m.id == "@madar/web-react").unwrap();
    assert_ne!(m.version.to_string(), "0.1.0");
}

/// A new Madar shows its administrator what it is made of and what it stores: the console's map, its inspection and its storage page.
/// Each is a plugin like any other, so an instance that is already there keeps what it chose and may switch them on.
#[test]
fn a_new_madar_can_be_looked_into() {
    let p = Madar.starting_point(std::path::Path::new("/data"));
    for (id, grant) in [("@nuah/inspect", "inspect"), ("@nuah/storage", "storage")] {
        assert!(p.enabled.iter().any(|e| e == id), "{id} is on");
        assert_eq!(p.grants.get(id), Some(&vec![grant.to_string()]));
        let plugin = Madar.catalog().0.iter().map(|x| x.manifest()).find(|m| m.id == id).expect("it is in the program");
        // only the administrator sees the whole of it
        assert!(plugin.permissions.iter().any(|(_, d)| d.default == ["admin"]));
    }
}
