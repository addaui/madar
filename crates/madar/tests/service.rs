// SPDX-License-Identifier: Apache-2.0
//! The `http` plugin as a service (ADR 0031): it starts with the Core, stops with it, frees its port,
//! never hangs on an open Pulse stream, and the host program stops cleanly on SIGTERM.

use madar_plugins::Madar;
use nuah_adapters::AuthPassword;
use nuah_shell::Product;
use nuah_kernel::{Core, Distribution, Profile, Services};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn accounts() -> Value {
    json!([{"username": "alice", "password_hash": AuthPassword::hash_password("pw"), "roles": ["member"]}])
}

/// What an identity file for a server says: the plugins it lists run, and nothing else.
fn server_profile(port: u16) -> Profile {
    let mut profile = madar_plugins::profile_server(":memory:", accounts());
    profile.enabled.push("@nuah/http".into());
    profile.grants.insert("@nuah/http".into(), vec!["serve".into()]);
    profile.settings.insert("@nuah/http".into(), json!({"listen": format!("127.0.0.1:{port}")}));
    profile
}

fn start(port: u16) -> Result<(Core, Services), String> {
    let core = Core::start(&Distribution { name: "madar".into(), catalog: Madar.catalog(), profile: server_profile(port) }).map_err(|p| format!("{p:?}"))?;
    let services = core.start_services().map_err(|e| e.message)?;
    Ok((core, services))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(5))).build().into()
}

#[test]
fn the_http_plugin_serves_while_the_core_runs_and_frees_its_port_when_it_stops() {
    let port = free_port();
    let (_core, services) = start(port).unwrap();
    assert!(services.running().contains(&"@nuah/http"));
    let ok = agent().get(&format!("http://127.0.0.1:{port}/healthz")).call().unwrap();
    assert_eq!(ok.status().as_u16(), 200);
    services.stop();
    assert!(agent().get(&format!("http://127.0.0.1:{port}/healthz")).call().is_err(), "the port is closed after stop");
    // and the same port can be taken again
    let (_c, again) = start(port).unwrap();
    again.stop();
}

#[test]
fn a_busy_port_is_a_start_failure_not_a_hang() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let e = start(port).err().expect("must fail");
    assert!(e.contains("cannot listen"), "{e}");
}

#[test]
fn stopping_does_not_wait_for_an_open_pulse_stream() {
    let port = free_port();
    let (_core, services) = start(port).unwrap();
    let base = format!("http://127.0.0.1:{port}");
    let signed = agent()
        .post(&format!("{base}/link/call/auth.sign_in"))
        .header("Content-Type", "application/json")
        .header("X-Nuah-Face", "test")
        .send(json!({"username": "alice", "password": "pw"}).to_string())
        .unwrap()
        .body_mut()
        .read_json::<Value>()
        .unwrap();
    let token = signed["output"]["token"].as_str().unwrap().to_string();
    let stream = ureq::Agent::from(ureq::Agent::config_builder().timeout_global(None).build()).get(&format!("{base}/pulse")).header("Authorization", &format!("Bearer {token}")).call().unwrap();
    assert_eq!(stream.status().as_u16(), 200);
    let t0 = Instant::now();
    services.stop();
    assert!(t0.elapsed() < Duration::from_secs(4), "stop took {:?} with a stream open", t0.elapsed());
    drop(stream);
}

#[cfg(unix)]
#[test]
fn the_host_program_stops_cleanly_on_sigterm() {
    let dir = std::env::temp_dir().join(format!("madar-host-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    // the identity file lists what runs, and the accounts it starts with
    let mut profile = madar_plugins::profile_server(dir.join("m.db").to_str().unwrap(), accounts());
    profile.enabled.push("@nuah/http".into());
    profile.grants.insert("@nuah/http".into(), vec!["serve".into()]);
    profile.settings.insert("@nuah/http".into(), json!({"listen": format!("127.0.0.1:{port}")}));
    std::fs::write(dir.join("nuah.json"), serde_json::to_string_pretty(&profile).unwrap()).unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_madar"))
        .args(["serve"])
        .env("NUAH_HOME", &dir)
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let up = Instant::now();
    while agent().get(&format!("http://127.0.0.1:{port}/healthz")).call().is_err() {
        // a debug build takes seconds to read its own large program file
        assert!(up.elapsed() < Duration::from_secs(40), "the host never came up");
        std::thread::sleep(Duration::from_millis(100));
    }
    std::process::Command::new("kill").args(["-TERM", &child.id().to_string()]).status().unwrap();
    let t0 = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        assert!(t0.elapsed() < Duration::from_secs(8), "the host ignored SIGTERM");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "{status:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn madar_writes_its_log_to_a_file_and_prometheus_can_scrape_it() {
    let (port, metrics_port) = (free_port(), free_port());
    let dir = std::env::temp_dir().join(format!("madar-telemetry-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("madar.log");
    let mut profile = server_profile(port);
    // metrics and the log file are plugins the file lists, with their own settings
    profile.enabled.extend(["@nuah/metric-prometheus", "@nuah/log-file"].map(String::from));
    profile.grants.insert("@nuah/metric-prometheus".into(), vec!["serve".into()]);
    profile.settings.insert("@nuah/metric-prometheus".into(), json!({"listen": format!("127.0.0.1:{metrics_port}")}));
    profile.settings.insert("@nuah/log-file".into(), json!({"path": log.display().to_string()}));
    profile.telemetry.level = Some("debug".into());
    let core = Core::start(&Distribution { name: "madar".into(), catalog: Madar.catalog(), profile }).unwrap_or_else(|p| panic!("{p:#?}"));
    let services = core.start_services().unwrap();
    let signed = agent()
        .post(&format!("http://127.0.0.1:{port}/link/call/auth.sign_in"))
        .header("Content-Type", "application/json")
        .header("X-Nuah-Face", "test")
        .send(json!({"username": "alice", "password": "pw"}).to_string())
        .unwrap();
    assert_eq!(signed.status().as_u16(), 200);
    let me = nuah_kernel::Identity::new("alice", "alice", &["member"]);
    let project = core.call_as(&me, "projects.create", json!({"name": "Home"}), None).unwrap().output;
    core.call_as(&me, "tasks.create", json!({"project": project["id"], "title": "one"}), None).unwrap();
    let scrape = agent().get(&format!("http://127.0.0.1:{metrics_port}/metrics")).call().unwrap().body_mut().read_to_string().unwrap();
    assert!(scrape.contains("nuah_operations_total{operation=\"auth.sign_in\",outcome=\"ok\"} 1"), "{scrape}");
    assert!(scrape.contains("madar_tasks_created_total 1\n"), "Madar's own counter is scraped too: {scrape}");
    services.stop();
    let text = std::fs::read_to_string(&log).unwrap();
    let keys: Vec<String> = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| v["key"].as_str().map(String::from)).collect();
    for want in ["core.started", "http.listening", "metrics.listening", "operation.ok", "core.stopped"] {
        assert!(keys.iter().any(|k| k == want), "the file has no `{want}` record: {keys:?}");
    }
    assert!(!text.contains("\"pw\""), "a password never reaches the log");
    let _ = std::fs::remove_dir_all(&dir);
}
