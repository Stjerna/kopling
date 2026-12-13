//! Logging in to GitHub, with a fake `gh` that hands out a code and
//! waits for a file before it says the login is done.

#![allow(clippy::unwrap_used)] // Tests may unwrap.
#![cfg(feature = "github")]

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Fixture, Server};

const GH: &str = r#"#!/bin/sh
dir=$(dirname "$0")
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "auth status --json hosts")
    if [ -e "$dir/logged-in" ]; then
      echo '{"hosts":{"ghe.example.com":[{"state":"success","active":true,"host":"ghe.example.com","login":"me"}]}}'
    else
      echo '{"hosts":{}}'
    fi ;;
  "auth login --web --hostname ghe.example.com"*)
    echo "! First copy your one-time code: AB12-CD34" >&2
    echo "Open this URL to continue in your web browser: https://ghe.example.com/login/device" >&2
    i=0
    while [ ! -e "$dir/go" ]; do
      sleep 0.1; i=$((i+1)); [ $i -gt 300 ] && exit 1
    done
    touch "$dir/logged-in"
    echo "✓ Logged in as me" >&2 ;;
  "auth login"*) echo "error connecting to $5" >&2; exit 1 ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

/// Serves with the fake `gh` on PATH, or with no `gh` at all.
fn serve(fixture: &Fixture, with_gh: bool) -> (Server, PathBuf) {
    let bin = fixture.home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    if with_gh {
        let gh = bin.join("gh");
        fs::write(&gh, GH).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut path = OsString::from(&bin);
    if with_gh {
        // The shell tools the fake gh uses. A real gh may be there too,
        // but the fake one comes first.
        path.push(":/usr/bin:/bin");
    }
    (fixture.serve_with_env(&[], &[("PATH", &path)]), bin)
}

fn wait_for_login(server: &Server) -> serde_json::Value {
    let started = Instant::now();
    loop {
        let state = server.get("/api/github/login").json();
        if state["state"] != "waiting" || started.elapsed() > Duration::from_secs(20) {
            return state;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn go(bin: &Path) {
    fs::write(bin.join("go"), "").unwrap();
}

#[test]
fn logging_in_to_an_enterprise_server() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, bin) = serve(&fixture, true);

    let status = server.get("/api/github").json();
    assert_eq!(status["installed"], true);
    assert_eq!(status["accounts"], serde_json::json!([]));

    let code = server
        .post("/api/github/login", r#"{"host":"ghe.example.com"}"#)
        .json();
    assert_eq!(code["code"], "AB12-CD34");
    assert_eq!(code["url"], "https://ghe.example.com/login/device");
    assert_eq!(server.get("/api/github/login").json()["state"], "waiting");

    go(&bin);
    assert_eq!(wait_for_login(&server)["state"], "done");
    let status = server.get("/api/github").json();
    assert_eq!(
        status["accounts"],
        serde_json::json!([{"host": "ghe.example.com", "login": "me"}])
    );
    // Over once it is done.
    assert_eq!(server.get("/api/github/login").status, 409);
}

#[test]
fn a_failed_login_says_why() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, _) = serve(&fixture, true);
    let response = server.post("/api/github/login", r#"{"host":"nowhere.example"}"#);
    assert_eq!(response.status, 502);
    assert!(
        response
            .body
            .contains("error connecting to nowhere.example"),
        "{}",
        response.body
    );
}

#[test]
fn hosts_that_look_like_flags_are_refused() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, bin) = serve(&fixture, true);
    let response = server.post("/api/github/login", r#"{"host":"--with-token"}"#);
    assert_eq!(response.status, 502);
    assert!(
        response.body.contains("not a host name"),
        "{}",
        response.body
    );
    assert!(!bin.join("logged-in").exists());
}

#[test]
fn a_cancelled_login_stops() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, bin) = serve(&fixture, true);
    server
        .post("/api/github/login", r#"{"host":"ghe.example.com"}"#)
        .json();
    server.post("/api/github/login/cancel", "{}").json();
    go(&bin);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!bin.join("logged-in").exists());
    assert_eq!(server.get("/api/github/login").status, 409);
}

#[test]
fn without_gh_nothing_is_installed() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, _) = serve(&fixture, false);
    let status = server.get("/api/github").json();
    assert_eq!(status["installed"], false);
}

#[test]
fn the_first_prompt_is_remembered() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    // A user who has been through the first-run setup, which asks this
    // itself.
    fixture.state_file("onboarding-seen", "");
    let (server, _) = serve(&fixture, true);
    assert_eq!(server.get("/api/github").json()["asked"], false);
    server.post("/api/github/asked", "{}").json();
    assert_eq!(server.get("/api/github").json()["asked"], true);
}

#[test]
fn the_first_run_setup_asks_about_github_itself() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, _) = serve(&fixture, true);
    // The setup has not been seen, so it asks, and the prompt waits.
    assert_eq!(server.get("/api/github").json()["asked"], true);
    server.post("/api/onboarding/seen", "{}").json();
    assert_eq!(server.get("/api/github").json()["asked"], true);
}
