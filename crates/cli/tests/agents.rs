//! `/api/agents`: comments and summary asks sent to an agent in a
//! terminal, through a fake `herdr` that lists one Claude Code agent in
//! the repo and writes down what it was asked to type.
//!
//! PATH holds only the fake and what its script needs, so no real
//! terminal on this computer is asked.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use common::{Fixture, Server, encode};
use serde_json::{Value, json};

/// `herdr` with one agent, Claude Code in pane `w1:p1`, session `s1`, in
/// the folder in `cwd`, in the state in `state`.
const HERDR: &str = r#"#!/bin/sh
dir="${0%/*}"
case "$1 $2" in
  "agent list")
    echo "{\"result\":{\"agents\":[{\"agent\":\"claude\",\"agent_status\":\"$(cat "$dir/state")\",\"pane_id\":\"w1:p1\",\"cwd\":\"$(cat "$dir/cwd")\",\"agent_session\":{\"kind\":\"id\",\"value\":\"s1\"}}]}}" ;;
  "agent prompt")
    printf '%s|%s' "$3" "$4" >> "$dir/typed"
    echo '{"result":{"type":"agent_prompted"}}' ;;
  *) echo '{"error":{"code":"x","message":"unknown"}}' >&2; exit 1 ;;
esac
"#;

/// The server stops before the fixture's folders go: fields drop in
/// order.
struct Agents {
    server: Server,
    _fixture: Fixture,
    bin: PathBuf,
    root: PathBuf,
}

impl Agents {
    fn new() -> Agents {
        let fixture = Fixture::with(&[("a.rs", "fn a() {}\n")]);
        fixture.write("a.rs", "fn a() {\n    b();\n}\n");
        let root = fixture.root().canonicalize().unwrap();
        let bin = fixture.home.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let herdr = bin.join("herdr");
        fs::write(&herdr, HERDR).unwrap();
        fs::set_permissions(&herdr, fs::Permissions::from_mode(0o755)).unwrap();
        // Right after it's written, Linux may refuse to run it for a
        // moment ("Text file busy"), while another test starts a process.
        for _ in 0..100 {
            match std::process::Command::new(&herdr).arg("--probe").output() {
                Err(e) if e.raw_os_error() == Some(26) => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                _ => break,
            }
        }
        for tool in ["sh", "cat"] {
            let real = ["/bin", "/usr/bin"]
                .iter()
                .map(|d| Path::new(d).join(tool))
                .find(|p| p.exists())
                .unwrap();
            std::os::unix::fs::symlink(real, bin.join(tool)).unwrap();
        }
        fs::write(bin.join("cwd"), root.to_string_lossy().as_bytes()).unwrap();
        fs::write(bin.join("state"), "idle").unwrap();
        let server = fixture.serve_with_env(&[], &[("PATH", bin.as_os_str())]);
        Agents {
            server,
            _fixture: fixture,
            bin,
            root,
        }
    }

    fn at(&self, path: &str) -> String {
        format!("{path}?repo={}", encode(&self.root.to_string_lossy()))
    }

    fn state(&self, state: &str) {
        fs::write(self.bin.join("state"), state).unwrap();
    }

    /// What herdr was asked to type, as `PANE|TEXT`, one after another.
    fn typed(&self) -> String {
        fs::read_to_string(self.bin.join("typed")).unwrap_or_default()
    }

    fn send(&self, comment: Value) -> common::Response {
        let body = json!({
            "to": {"host": "herdr", "pane": "w1:p1", "kind": "claude_code", "session": "s1"},
            "comment": comment,
        });
        self.server
            .post(&self.at("/api/agents/send"), &body.to_string())
    }
}

fn line_comment(body: &str) -> Value {
    json!({
        "kind": "line",
        "range": {"kind": "uncommitted"},
        "label": "Uncommitted changes",
        "path": "a.rs",
        "line": 2,
        "side": "new",
        "body": body,
    })
}

#[test]
fn lists_the_agent_in_the_repo() {
    let a = Agents::new();
    let listed = a.server.get(&a.at("/api/agents")).json();
    assert_eq!(listed["available"], true, "{listed}");
    assert_eq!(listed["hosts"], json!(["herdr"]), "{listed}");
    let agents = listed["agents"].as_array().unwrap();
    assert_eq!(agents.len(), 1, "{listed}");
    assert_eq!(agents[0]["pane"], "w1:p1", "{listed}");
    assert_eq!(agents[0]["kind"], "claude_code", "{listed}");
    assert_eq!(agents[0]["elsewhere"], Value::Null, "{listed}");
    assert_eq!(listed["unread"], json!([]), "{listed}");
}

#[test]
fn an_agent_elsewhere_is_listed_and_takes_a_comment() {
    let a = Agents::new();
    let other = tempfile::tempdir().unwrap();
    let other = other.path().canonicalize().unwrap();
    fs::write(a.bin.join("cwd"), other.to_str().unwrap()).unwrap();
    let listed = a.server.get(&a.at("/api/agents")).json();
    assert_eq!(
        listed["agents"][0]["elsewhere"],
        other.to_str().unwrap(),
        "{listed}"
    );
    let body = json!({
        "to": {"host": "herdr", "pane": "w1:p1", "kind": "claude_code", "session": "s1",
               "elsewhere": true},
        "comment": line_comment("why b?"),
    });
    let sent = a
        .server
        .post(&a.at("/api/agents/send"), &body.to_string())
        .json();
    // Kept with the comment, and the prompt names the repo's folder.
    assert_eq!(sent["sent_to"]["elsewhere"], true, "{sent}");
    let typed = a.typed();
    assert!(typed.contains(a.root.to_str().unwrap()), "{typed}");
}

#[test]
fn a_line_comment_is_typed_to_the_agent_and_kept() {
    let a = Agents::new();
    let res = a.send(line_comment("Why call b here?"));
    assert_eq!(res.status, 200, "{}", res.body);
    let typed = a.typed();
    assert!(typed.starts_with("w1:p1|"), "{typed}");
    // The prompt names the file and line, and says what you wrote.
    assert!(typed.contains("a.rs"), "{typed}");
    assert!(typed.contains("Why call b here?"), "{typed}");
    // It's kept, with where it went.
    let comment = res.json();
    assert_eq!(comment["path"], "a.rs", "{comment}");
    assert_eq!(comment["line"], 2, "{comment}");
    assert_eq!(comment["sent_to"]["host"], "herdr", "{comment}");
    assert_eq!(comment["sent_to"]["pane"], "w1:p1", "{comment}");
    assert_eq!(comment["sent_to"]["session"], "s1", "{comment}");
    // The app follows the send.
    let sends = a.server.get(&a.at("/api/agents/sends")).json();
    assert_eq!(sends.as_array().unwrap().len(), 1, "{sends}");
    assert_eq!(sends[0]["pane"], "w1:p1", "{sends}");
}

#[test]
fn an_empty_comment_is_not_sent() {
    let a = Agents::new();
    let res = a.send(line_comment("   "));
    assert_eq!(res.status, 400, "{}", res.body);
    assert!(res.body.contains("Write a comment first."), "{}", res.body);
    assert_eq!(a.typed(), "");
}

#[test]
fn nothing_more_goes_to_a_busy_agent_until_you_stop_waiting() {
    let a = Agents::new();
    assert_eq!(a.send(line_comment("First")).status, 200);
    // It's working on the first one.
    a.state("working");
    let res = a.send(line_comment("Second"));
    assert_eq!(res.status, 400, "{}", res.body);
    assert!(res.body.contains("hasn't answered"), "{}", res.body);
    assert!(!a.typed().contains("Second"));
    // Stop waiting, and once the agent is free, it goes. (kopling never
    // types into an agent that's working.)
    let sends = a.server.get(&a.at("/api/agents/sends")).json();
    let id = sends[0]["id"].as_u64().unwrap();
    let stopped = a
        .server
        .post("/api/agents/stop", &json!({"id": id}).to_string());
    assert_eq!(stopped.json(), true);
    a.state("idle");
    let res = a.send(line_comment("Second"));
    assert_eq!(res.status, 200, "{}", res.body);
    assert!(a.typed().contains("Second"));
}

#[test]
fn a_comment_on_the_whole_change_has_no_file() {
    let a = Agents::new();
    let res = a.send(json!({
        "kind": "change",
        "range": {"kind": "uncommitted"},
        "label": "Uncommitted changes",
        "body": "Looks good overall.",
    }));
    assert_eq!(res.status, 200, "{}", res.body);
    assert!(a.typed().contains("Looks good overall."));
    let comment = res.json();
    assert_eq!(comment["path"], "", "{comment}");
}

#[test]
fn a_reply_goes_to_the_same_agent() {
    let a = Agents::new();
    let first = a.send(line_comment("Why call b here?")).json();
    let id = first["id"].as_u64().unwrap();
    // It answered: it's free again.
    let sends = a.server.get(&a.at("/api/agents/sends")).json();
    a.server.post(
        "/api/agents/stop",
        &json!({"id": sends[0]["id"]}).to_string(),
    );
    let res = a.send(json!({"kind": "reply", "to": id, "body": "And c?"}));
    assert_eq!(res.status, 200, "{}", res.body);
    assert!(a.typed().contains("And c?"));
    assert_eq!(res.json()["reply_to"], id);
}

#[test]
fn a_summary_ask_tells_the_agent_to_use_kopling_summary() {
    let a = Agents::new();
    let body = json!({
        "to": {"host": "herdr", "pane": "w1:p1", "kind": "claude_code", "session": "s1"},
        "range": {"kind": "uncommitted"},
    });
    let res = a
        .server
        .post(&a.at("/api/agents/summary"), &body.to_string());
    assert_eq!(res.status, 200, "{}", res.body);
    let typed = a.typed();
    assert!(typed.contains("kopling summary"), "{typed}");
    assert!(typed.contains(&*a.root.to_string_lossy()), "{typed}");
}
