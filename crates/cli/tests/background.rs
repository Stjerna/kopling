//! The background server: runs start it or reuse it, and exit.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::process::Output;
use std::time::{Duration, Instant};

use common::{Fixture, Server, commit_all};

/// Stops the fixture's background server when the test ends, pass or fail.
struct Stopper<'a>(&'a Fixture);

impl Drop for Stopper<'_> {
    fn drop(&mut self) {
        let _ = self.0.run(&["stop"]);
    }
}

fn fixture() -> Fixture {
    Fixture::with(&[("lib.rs", "pub fn helper() {}\n")])
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

/// The link a run printed.
fn link(out: &Output) -> String {
    let text = stdout(out);
    text.lines()
        .find_map(|line| line.strip_prefix("Server running at "))
        .unwrap_or_else(|| panic!("no link in {text:?}"))
        .to_string()
}

/// Waits until `check` holds, for up to 15 seconds.
fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting: {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_run_exits_and_the_next_one_reuses_the_server() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    let first = Server::at(&link(&fixture.run(&["--no-open", "--no-lsp"])));
    let second = Server::at(&link(&fixture.run(&["--no-open", "--no-lsp"])));
    assert_eq!(first.port, second.port);
    assert_eq!(
        first.get("/api/server").json()["pid"],
        second.get("/api/server").json()["pid"]
    );
}

#[test]
fn the_tab_opens_on_the_range_from_the_command_line() {
    let fixture = fixture();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    commit_all(&fixture.repo, "second");
    let _stop = Stopper(&fixture);
    let server = Server::at(&link(&fixture.run(&["--no-open", "--no-lsp", "-l", "1"])));
    let repo = common::encode(&fixture.root().to_string_lossy());
    let info = server.get(&format!("/api/repo?repo={repo}")).json();
    assert_eq!(info["range"]["kind"], "last_commits", "{info}");
    assert_eq!(info["range"]["n"], 1, "{info}");
}

#[test]
fn stop_stops_it_and_status_says_so() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    link(&fixture.run(&["--no-open", "--no-lsp"]));
    assert!(stdout(&fixture.run(&["status"])).contains("Background server running at"));
    assert!(stdout(&fixture.run(&["stop"])).contains("Stopped the background server."));
    assert!(stdout(&fixture.run(&["status"])).contains("No background server is running."));
    assert!(stdout(&fixture.run(&["stop"])).contains("No background server is running."));
}

#[test]
fn restart_keeps_the_port_and_takes_new_settings() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    let old = Server::at(&link(&fixture.run(&["--no-open", "--no-lsp"])));
    let old_pid = old.get("/api/server").json()["pid"].clone();
    fixture.settings(r#"{"port":0,"lsp":false,"lsp_timeout":77}"#);
    let out = stdout(&fixture.run(&["restart"]));
    assert!(out.contains("Restarted the background server at"), "{out}");
    let file = fixture.state_dir().join("server.json");
    let info: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(info["port"], old.port, "{info}");
    assert_eq!(info["lsp_timeout_secs"], 77, "{info}");
    assert_ne!(info["pid"], old_pid, "{info}");
}

#[test]
fn restart_starts_one_when_none_runs() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    fixture.settings(r#"{"port":0,"lsp":false}"#);
    let out = stdout(&fixture.run(&["restart"]));
    assert!(out.contains("Restarted the background server at"), "{out}");
    assert!(stdout(&fixture.run(&["status"])).contains("Background server running at"));
}

#[test]
fn it_stops_by_itself_with_no_tab_open() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    let out = fixture
        .command(&["--no-open", "--no-lsp"])
        .env("KOPLING_IDLE_SECS", "1")
        .output()
        .unwrap();
    link(&out);
    eventually("the server to stop", || {
        stdout(&fixture.run(&["status"])).contains("No background server is running.")
    });
}

#[test]
fn by_default_it_keeps_running_with_no_tab_open() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    link(&fixture.run(&["--no-open", "--no-lsp"]));
    std::thread::sleep(Duration::from_secs(3));
    let status = stdout(&fixture.run(&["status"]));
    assert!(status.contains("Background server running at"), "{status}");
    assert!(
        status.contains("keeps running until `kopling stop`"),
        "{status}"
    );
}

#[test]
fn idle_timeout_shows_and_sets_it() {
    let fixture = fixture();
    let settings = fixture.home.path().join("config/kopling/settings.json");
    assert!(stdout(&fixture.run(&["idle-timeout"])).contains("keeps running"));
    let set = stdout(&fixture.run(&["idle-timeout", "30"]));
    assert!(set.contains("stops 30 minutes after"), "{set}");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert_eq!(saved["idle_minutes"], 30);
    assert!(stdout(&fixture.run(&["idle-timeout"])).contains("stops 30 minutes after"));
    assert!(stdout(&fixture.run(&["idle-timeout", "off"])).contains("keeps running"));
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert!(saved.get("idle_minutes").is_none(), "{saved}");
    let bad = fixture.run(&["idle-timeout", "soon"]);
    assert!(!bad.status.success());
}

#[test]
fn a_file_left_by_a_crash_is_replaced() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    let dir = fixture.state_dir();
    std::fs::create_dir_all(&dir).unwrap();
    // Port 1 is never ours, so nothing answers.
    let stale =
        r#"{"pid":1,"port":1,"token":"x","version":"0.0.0","lsp":false,"lsp_timeout_secs":120}"#;
    std::fs::write(dir.join("server.json"), stale).unwrap();
    let server = Server::at(&link(&fixture.run(&["--no-open", "--no-lsp"])));
    assert_ne!(server.port, 1);
}

#[test]
fn other_settings_are_refused_with_what_to_do() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    link(&fixture.run(&["--no-open", "--no-lsp"]));
    let out = fixture.run(&["--no-open"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("--no-lsp") && err.contains("kopling stop"),
        "{err}"
    );
}

#[test]
fn an_open_tab_keeps_it_running() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    let out = fixture
        .command(&["--no-open", "--no-lsp"])
        .env("KOPLING_IDLE_SECS", "1")
        .output()
        .unwrap();
    let server = Server::at(&link(&out));
    let mut tab = server.events(fixture.root());
    tab.next("repo");
    std::thread::sleep(Duration::from_secs(3));
    assert!(stdout(&fixture.run(&["status"])).contains("1 tab open."));
    drop(tab);
    eventually("the server to stop", || {
        stdout(&fixture.run(&["status"])).contains("No background server is running.")
    });
}

#[test]
fn a_server_from_another_version_is_replaced_on_the_same_link() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    let old = Server::at(&link(&fixture.run(&["--no-open", "--no-lsp"])));
    let old_pid = old.get("/api/server").json()["pid"].clone();
    let mut tab = old.events(fixture.root());
    tab.next("repo");
    // As if an update replaced the binary since the server started.
    let file = fixture.state_dir().join("server.json");
    let mut info: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    info["version"] = "0.0.1".into();
    std::fs::write(&file, info.to_string()).unwrap();

    let out = fixture.run(&["--no-open", "--no-lsp"]);
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    let new = Server::at(&link(&out));
    assert!(err.contains("it ran v0.0.1"), "{err}");
    assert_eq!(tab.next("bye"), "restarting");
    assert_eq!(new.port, old.port);
    assert_ne!(new.get("/api/server").json()["pid"], old_pid);
}

/// What the running server was started with, from its file.
fn server_info(fixture: &Fixture) -> serde_json::Value {
    let file = fixture.state_dir().join("server.json");
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

#[test]
fn language_server_settings_come_from_the_settings_file() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    fixture.settings(r#"{"port":0,"lsp":false,"lsp_timeout":30}"#);
    link(&fixture.run(&["--no-open"]));
    let info = server_info(&fixture);
    assert_eq!(info["lsp"], false);
    assert_eq!(info["lsp_timeout_secs"], 30);
    // The same settings as flags suit the running server.
    link(&fixture.run(&["--no-open", "--no-lsp", "--lsp-timeout", "30"]));
}

#[test]
fn the_lsp_timeout_flag_wins_over_the_settings_file() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    fixture.settings(r#"{"port":0,"lsp_timeout":30}"#);
    link(&fixture.run(&["--no-open", "--no-lsp", "--lsp-timeout", "45"]));
    assert_eq!(server_info(&fixture)["lsp_timeout_secs"], 45);
}

#[test]
fn a_broken_settings_file_is_named_and_never_overwritten() {
    let fixture = fixture();
    let broken = r#"{ "idle_minutes": 5, }"#;
    fixture.settings(broken);
    let out = fixture.run(&["idle-timeout", "10"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not valid JSON"), "{err}");
    let file = fixture
        .home
        .path()
        .join("config")
        .join("kopling/settings.json");
    assert_eq!(std::fs::read_to_string(file).unwrap(), broken);
}

#[test]
fn a_run_warns_about_a_setting_with_a_mistake() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    fixture.settings(r#"{"port":0,"lsp_timeout":"300"}"#);
    let out = fixture.run(&["--no-open", "--no-lsp"]);
    link(&out);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("Warning: settings.json: `lsp_timeout` uses its default"),
        "{err}"
    );
}

#[test]
fn server_errors_go_in_the_log_and_a_restart_keeps_the_last_log() {
    let fixture = fixture();
    let _stop = Stopper(&fixture);
    let server = Server::at(&link(&fixture.run(&["--no-open", "--no-lsp"])));
    let nowhere = fixture.home.path().join("not-a-repo");
    std::fs::create_dir(&nowhere).unwrap();
    let path = format!(
        "/api/repo?repo={}",
        common::encode(&nowhere.to_string_lossy())
    );
    assert_eq!(server.get(&path).status, 500);
    let log = fixture.state_dir().join("server.log");
    let has_error = |file: &std::path::Path| {
        std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .any(|line| line.contains("ERROR") && line.contains("GET /api/repo: 500"))
    };
    eventually("the error in server.log", || has_error(&log));
    // The query names the repo: it stays out of the log.
    assert!(!std::fs::read_to_string(&log).unwrap().contains("repo="));
    // A file, so no colour codes.
    assert!(!std::fs::read_to_string(&log).unwrap().contains('\x1b'));

    stdout(&fixture.run(&["restart"]));
    assert!(has_error(&fixture.state_dir().join("server.log.1")));
    assert!(!has_error(&log));
}

#[test]
fn logs_names_the_folder_and_the_logs_in_it() {
    let fixture = fixture();
    let out = stdout(&fixture.run(&["logs"]));
    let dir = fixture.state_dir();
    assert!(
        out.contains(&format!("Logs are in {}", dir.display())),
        "{out}"
    );
    assert!(out.contains("No logs yet."), "{out}");

    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("server.log"), "").unwrap();
    std::fs::write(dir.join("server.json"), "{}").unwrap();
    let out = stdout(&fixture.run(&["logs"]));
    assert!(out.contains("server.log"), "{out}");
    assert!(!out.contains("server.json"), "{out}");
    assert!(!out.contains("No logs yet."), "{out}");
}
