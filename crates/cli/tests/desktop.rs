//! `kopling` opens the repo in the desktop app when it runs, and starts
//! the app otherwise. Each test listens as the app does.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::path::Path;
use std::process::Output;
use std::time::{Duration, Instant};

use common::{Events, Fixture, Server, encode};

/// Stops the fixture's background server when the test ends.
struct Stopper<'a>(&'a Fixture);

impl Drop for Stopper<'_> {
    fn drop(&mut self) {
        let _ = self.0.run(&["stop"]);
    }
}

/// A repo, its background server, and the desktop app listening on it.
struct Setup {
    fixture: Fixture,
    server: Server,
}

fn setup() -> Setup {
    let fixture = Fixture::with(&[("lib.rs", "pub fn helper() {}\n")]);
    let out = fixture.run(&["--no-open", "--no-lsp"]);
    let server = Server::at(&link(&out));
    Setup { fixture, server }
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn link(out: &Output) -> String {
    let text = stdout(out);
    text.lines()
        .find_map(|line| line.strip_prefix("Server running at "))
        .unwrap_or_else(|| panic!("no link in {text:?}"))
        .to_string()
}

impl Setup {
    /// Runs `kopling`. Returns what it printed.
    fn run(&self, args: &[&str]) -> String {
        stdout(&self.output_in(self.fixture.root(), args))
    }

    /// [`Setup::run`] in the folder `dir`.
    fn run_in(&self, dir: &Path, args: &[&str]) -> String {
        stdout(&self.output_in(dir, args))
    }

    fn output_in(&self, dir: &Path, args: &[&str]) -> Output {
        let mut all = vec!["--no-lsp"];
        all.extend_from_slice(args);
        self.fixture
            .command(&all)
            .current_dir(dir)
            .output()
            .unwrap()
    }

    /// Hands the app a repo, as a second app does. Answers whether it took it.
    fn hand_over(&self, repo: Option<&Path>) -> bool {
        let body = serde_json::json!({ "repo": repo });
        self.server
            .post("/api/desktop/open", &body.to_string())
            .json()["app"]
            .as_bool()
            .unwrap()
    }
}

/// The repo the next `open` event names.
fn next_open(events: &mut Events) -> serde_json::Value {
    let data = events.next("open");
    serde_json::from_str::<serde_json::Value>(&data).unwrap()["repo"].clone()
}

fn same(value: &serde_json::Value, path: &Path) -> bool {
    let got = std::fs::canonicalize(value.as_str().unwrap()).unwrap();
    got == std::fs::canonicalize(path).unwrap()
}

#[test]
fn a_run_opens_the_repo_in_the_app() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    let mut app = s.server.desktop();
    let out = s.run(&[]);
    assert!(out.contains("Opened in the desktop app."), "{out}");
    assert!(out.contains("Server running at "), "{out}");
    assert!(same(&next_open(&mut app), s.fixture.root()));
}

#[test]
fn a_run_outside_a_repo_shows_the_apps_picker() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    let mut app = s.server.desktop();
    let outside = s.fixture.home.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let out = s.run_in(&outside, &[]);
    assert!(out.contains("Opened in the desktop app."), "{out}");
    let data = app.next("open");
    let open: serde_json::Value = serde_json::from_str(&data).unwrap();
    assert!(open["repo"].is_null(), "{data}");
    assert_eq!(open["pick"], true, "{data}");
}

#[test]
fn without_the_app_a_run_starts_it() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    // No app is installed next to the test's `kopling`, so starting it
    // fails, and says why. The run still works: the server runs.
    let out = s.output_in(s.fixture.root(), &[]);
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Could not start the desktop app"),
        "{stderr}"
    );
    assert!(stderr.contains("kopling-desktop"), "{stderr}");
}

#[test]
fn no_open_leaves_the_app_alone() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    let mut app = s.server.desktop();
    let out = s.output_in(s.fixture.root(), &["--no-open"]);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!said.contains("desktop app"), "{said}");
    // The app hears only what comes after.
    assert!(s.hand_over(None));
    assert!(next_open(&mut app).is_null(), "the app heard the run");
}

#[test]
fn a_range_opens_in_the_app_which_reads_it_from_the_repo() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    let mut app = s.server.desktop();
    let out = s.run(&["-l", "1"]);
    assert!(out.contains("Opened in the desktop app."), "{out}");
    assert!(same(&next_open(&mut app), s.fixture.root()));
    // The app shows the range `/api/repo` gives.
    let repo = encode(&s.fixture.root().to_string_lossy());
    let info = s.server.get(&format!("/api/repo?repo={repo}")).json();
    assert_eq!(info["range"]["kind"], "last_commits", "{info}");
    assert_eq!(info["range"]["n"], 1, "{info}");
}

#[test]
fn several_repos_open_together_in_the_app() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    let mut app = s.server.desktop();
    let other = Fixture::with(&[("a.rs", "fn a() {}\n")]);
    let here = s.fixture.root().to_string_lossy().into_owned();
    let other_root = other.root().to_string_lossy().into_owned();
    let out = s.run(&["-r", &here, "-r", &other_root, "-l", "1"]);
    assert!(out.contains("Opened in the desktop app."), "{out}");
    // One event names both, in order, to open on one canvas.
    let data = app.next("open");
    let open: serde_json::Value = serde_json::from_str(&data).unwrap();
    let repos = open["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 2, "{open}");
    assert!(same(&repos[0], s.fixture.root()));
    assert!(same(&repos[1], other.root()));
    assert!(same(&open["repo"], s.fixture.root()));
    // Each repo starts on the run's range.
    for root in [&here, &other_root] {
        let repo = encode(root);
        let info = s.server.get(&format!("/api/repo?repo={repo}")).json();
        assert_eq!(info["range"]["n"], 1, "{info}");
    }
}

#[test]
fn a_second_app_hands_its_repo_to_the_first() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    // No app yet: the second one opens its own window.
    assert!(!s.hand_over(Some(s.fixture.root())));
    let mut app = s.server.desktop();
    std::fs::create_dir_all(s.fixture.root().join("src")).unwrap();
    // Any path in the repo names it by its root, to find its tab.
    assert!(s.hand_over(Some(&s.fixture.root().join("src"))));
    assert!(same(&next_open(&mut app), s.fixture.root()));
    // Without a repo, it only comes to the front.
    assert!(s.hand_over(None));
    assert!(next_open(&mut app).is_null());
}

#[test]
fn a_newer_app_takes_over_and_the_older_one_hears_so() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    let mut old = s.server.desktop();
    let mut new = s.server.desktop();
    assert_eq!(old.next("bye"), "replaced");
    assert!(s.hand_over(None));
    assert!(next_open(&mut new).is_null());
}

#[test]
fn the_app_hears_bye_when_the_server_stops() {
    let s = setup();
    let mut app = s.server.desktop();
    s.fixture.run(&["stop"]);
    assert_eq!(app.next("bye"), "stopping");
}

#[test]
fn an_app_that_quit_is_gone() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    drop(s.server.desktop());
    // The server sees the stream close soon after.
    let deadline = Instant::now() + Duration::from_secs(5);
    while s.hand_over(None) {
        assert!(Instant::now() < deadline, "the server still sees the app");
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = s.run(&[]);
    assert!(!out.contains("Opened in the desktop app."), "{out}");
}

#[test]
fn the_app_tells_the_pull_requests_its_tabs_show() {
    let s = setup();
    let _stop = Stopper(&s.fixture);
    let body = serde_json::json!({ "pulls": ["github.com/me/app#7"] });
    let reply = s.server.post("/api/desktop/pulls", &body.to_string());
    assert_eq!(reply.json(), serde_json::json!({}));
    let wrong = s.server.post("/api/desktop/pulls", r#"{"pulls": 7}"#);
    assert!(wrong.status >= 400, "{}", wrong.status);
}
