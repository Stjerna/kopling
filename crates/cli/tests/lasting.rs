//! Notifications outlast a restart: the server keeps the list for the
//! app's bell, and tells what came while it was off.

#![allow(clippy::unwrap_used)] // Tests may unwrap.
#![cfg(feature = "github")]

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{Fixture, Server};
use serde_json::{Value, json};

/// Logged in as `me`, with one open pull request: its reviews are in
/// `reviews`, in the home folder.
const GH: &str = r#"#!/bin/sh
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "auth status --json hosts")
    echo '{"hosts":{"github.com":[{"state":"success","active":true,"host":"github.com","login":"me"}]}}' ;;
  *"q=is:pr is:open author:@me "*)
    echo '{"data":{"search":{"nodes":[{"number":42,"title":"Fix the thing","author":{"login":"me"},"repository":{"nameWithOwner":"me/app"},"isDraft":false,"url":"https://github.com/me/app/pull/42","updatedAt":"2026-12-24T09:30:00Z","headRefOid":"new","latestOpinionatedReviews":{"nodes":['"$(cat "$HOME/reviews")"']}}]}}}'
    echo asked >> "$HOME/asked" ;;
  *"q=is:pr is:open review-requested:@me "*) echo '{"data":{"search":{"nodes":[]}}}' ;;
  *) exit 1 ;;
esac
"#;

const ANN: &str = r#"{"state":"APPROVED","author":{"login":"ann"},"commit":{"oid":"new"}}"#;
const BOB: &str =
    r#"{"state":"CHANGES_REQUESTED","author":{"login":"bob"},"commit":{"oid":"new"}}"#;

struct Setup(Fixture);

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = self.command(&["stop"]).output();
    }
}

impl Setup {
    fn new() -> Setup {
        let fixture = Fixture::with(&[("lib.rs", "pub fn helper() {}\n")]);
        fixture.write("lib.rs", "pub fn helper() -> u8 { 1 }\n");
        fixture.settings(r#"{"port":0,"notifications":{"summary":true}}"#);
        let bin = fixture.home.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        for (name, body) in [("gh", GH), ("glab", "#!/bin/sh\nexit 1\n")] {
            fs::write(bin.join(name), body).unwrap();
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let setup = Setup(fixture);
        setup.reviews("");
        setup
    }

    /// `kopling` with notifications on, unlike other tests, but with no
    /// desktop to show them on.
    fn command(&self, args: &[&str]) -> Command {
        let mut path = OsString::from(self.0.home.path().join("bin"));
        path.push(":/usr/bin:/bin");
        let mut command = self.0.command(args);
        command
            .env_remove("KOPLING_NO_NOTIFY")
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .env("PATH", path);
        command
    }

    fn run(&self, args: &[&str]) -> String {
        let out = self.command(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    /// Starts the background server, and waits until it asked GitHub.
    fn start(&self) -> Server {
        let asked = self.0.home.path().join("asked");
        let _ = fs::remove_file(&asked);
        let out = self.run(&["--no-open", "--no-lsp"]);
        let link = out
            .lines()
            .find_map(|line| line.strip_prefix("Server running at "))
            .unwrap();
        let server = Server::at(link);
        wait("the server asks GitHub", || asked.exists());
        server
    }

    fn reviews(&self, nodes: &str) {
        fs::write(self.0.home.path().join("reviews"), nodes).unwrap();
    }

    fn summary(&self, text: &str) {
        let mut child = self
            .command(&["summary", "set"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), text.as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
    }

    /// The titles in `list`, with the repo's own name out.
    fn titles(&self, list: &Value) -> Vec<String> {
        let name = self.0.root().file_name().unwrap().to_string_lossy();
        let list = list.as_array().unwrap().iter();
        list.map(|n| n["title"].as_str().unwrap().replace(&*name, "app"))
            .collect()
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The list an app gets as it starts to listen.
fn bell(server: &Server) -> Value {
    serde_json::from_str(&server.desktop().next("notifications")).unwrap()
}

#[test]
fn the_list_and_what_was_read_outlast_a_restart() {
    let s = Setup::new();
    let server = s.start();
    assert_eq!(bell(&server), json!([]));
    let mut app = server.desktop();
    s.run(&["ready", "-m", "First"]);
    s.run(&["ready", "-m", "Second"]);
    let first: Value = serde_json::from_str(&app.next("notify")).unwrap();
    assert_eq!(first["body"], "First");
    assert_eq!(first["place"], "both");
    drop(app);
    let read = json!({"ids": [first["id"]], "mark": "read"});
    let answer = server.post("/api/desktop/notifications", &read.to_string());
    assert_eq!(answer.status, 200, "{}", answer.body);
    let before = bell(&server);

    s.run(&["stop"]);
    let server = s.start();
    let after = bell(&server);
    assert_eq!(after, before);
    let bodies = [&after[0]["body"], &after[1]["body"]];
    assert_eq!(bodies, ["Second", "First"]);
    assert_eq!([&after[0]["read"], &after[1]["read"]], [false, true]);
    assert_eq!(after[1]["id"], first["id"]);

    let ids = json!({"ids": [after[0]["id"], after[1]["id"]], "mark": "remove"});
    server.post("/api/desktop/notifications", &ids.to_string());
    assert_eq!(bell(&server), json!([]));
}

#[test]
fn what_came_while_the_server_was_off_is_told_at_the_next_start() {
    let s = Setup::new();
    s.reviews(ANN);
    // The first start only looks at what's there.
    s.start();
    s.run(&["stop"]);
    let server = s.start();
    assert_eq!(bell(&server), json!([]));

    s.run(&["stop"]);
    s.summary("# Helper returns one\n");
    s.reviews(&format!("{ANN},{BOB}"));
    let server = s.start();
    wait("both are in the list", || {
        bell(&server).as_array().unwrap().len() == 2
    });
    let list = bell(&server);
    assert_eq!(
        s.titles(&list),
        [
            "Changes requested: #42 Fix the thing",
            "app has a new summary"
        ]
    );
    assert_eq!(list[0]["body"], "me/app by bob");
    assert_eq!(
        list[0]["pull"],
        json!({"kind": "github", "host": "github.com", "repo": "me/app", "number": 42})
    );
    // Told once.
    s.run(&["stop"]);
    let server = s.start();
    assert_eq!(bell(&server), list);
}
