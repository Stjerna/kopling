//! `kopling mcp`: the MCP server, spoken to over stdio.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::io::Write;
use std::process::Stdio;

use common::Fixture;
use serde_json::{Value, json};

fn fixture() -> Fixture {
    let f = Fixture::with(&[("README.md", "hi\n")]);
    std::fs::create_dir(f.root().join("src")).unwrap();
    f.write("src/lib.rs", "fn a() {}\n");
    f
}

const INIT: &str = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test-agent","version":"1"}}}"#;
const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

/// Sends `messages` after the handshake, and returns the answers to them.
fn talk(f: &Fixture, messages: &[Value]) -> Vec<Value> {
    let mut child = f
        .command(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{INIT}\n{INITIALIZED}").unwrap();
    for m in messages {
        writeln!(stdin, "{m}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let answers: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    // The handshake's answer first; the notification gets none.
    assert_eq!(answers[0]["id"], 0);
    answers[1..].to_vec()
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

/// A tool answer's text, and whether it failed.
fn text(answer: &Value) -> (String, bool) {
    let result = &answer["result"];
    (
        result["content"][0]["text"].as_str().unwrap().to_string(),
        result["isError"].as_bool().unwrap(),
    )
}

#[test]
fn the_handshake_names_kopling_and_its_tools() {
    let f = fixture();
    let mut child = f
        .command(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{INIT}").unwrap();
    let out = child.wait_with_output().unwrap();
    let init: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "kopling");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("set_summary")
    );

    let answers = talk(
        &f,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "nope" }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }),
        ],
    );
    let names: Vec<&str> = answers[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for want in [
        "set_summary",
        "flag_file",
        "get_summary",
        "clear_summary",
        "ready_for_review",
        "list_findings",
        "open_canvas",
    ] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
    assert_eq!(answers[1]["error"]["code"], -32601);
    assert_eq!(answers[2]["result"], json!({}));
}

#[test]
fn an_unknown_version_gets_the_newest() {
    let f = fixture();
    let mut child = f
        .command(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        r#"{{"jsonrpc":"2.0","id":0,"method":"initialize","params":{{"protocolVersion":"1999-01-01"}}}}"#
    )
    .unwrap();
    let init: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn tools_write_and_read_the_summary() {
    let f = fixture();
    let answers = talk(
        &f,
        &[
            call(
                1,
                "set_summary",
                json!({
                    "body": "Adds [a](src/lib.rs).",
                    "flags": [{ "path": "src/lib.rs", "reason": "New.", "level": "must" }],
                    "steps": [{ "title": "The code", "why": "It works.", "files": ["src/lib.rs"] }],
                }),
            ),
            call(
                2,
                "flag_file",
                json!({ "path": "nope.rs", "reason": "Typo." }),
            ),
            call(3, "get_summary", json!({})),
        ],
    );
    assert_eq!(
        text(&answers[0]),
        ("Saved the summary of uncommitted changes.".into(), false)
    );
    let (flagged, _) = text(&answers[1]);
    assert!(
        flagged.contains("Note: nope.rs has no changes in uncommitted changes."),
        "{flagged}"
    );

    let (json, failed) = text(&answers[2]);
    assert!(!failed);
    let view: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(view["author"], "test-agent");
    assert_eq!(view["body"], "Adds [a](src/lib.rs).");
    assert_eq!(view["flags"][0]["level"], "must");
    assert_eq!(view["steps"][0]["title"], "The code");
    assert_eq!(
        view["steps"][0]["files"][0],
        json!({ "path": "src/lib.rs" })
    );
    assert_eq!(view["out_of_date"], false);

    // The CLI sees the same summary.
    let out = f.run(&["summary"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("by test-agent"));
}

#[test]
fn set_summary_reports_what_does_not_fit_the_change() {
    let f = fixture();
    let answers = talk(
        &f,
        &[call(
            1,
            "set_summary",
            json!({
                "body": "Adds [a](src/lib.rs).",
                "flags": [{ "path": "nope.rs", "reason": "Typo." }],
                "steps": [{
                    "title": "The code",
                    "why": "It works.",
                    "files": ["src/lib.rs:2-4"],
                    "notes": [{ "at": "src/lib.rs:9", "text": "Why it is there." }],
                }],
            }),
        )],
    );
    // It saves what it was given, then says what in it the change does not
    // have: the notes that cannot show first, then the warnings, then the
    // line that tells it to fix them and call the tool again.
    let (said, failed) = text(&answers[0]);
    assert!(!failed, "{said}");
    assert_eq!(
        said,
        [
            "Saved the summary of uncommitted changes.",
            "Error: Step 1 note 1: line 9 of src/lib.rs isn't in the diff, so the note can't show.",
            "Warning: nope.rs has no changes in uncommitted changes.",
            "Warning: Step 1 \"The code\": src/lib.rs:2-4 has no changed lines.",
            "Fix them and call set_summary again.",
        ]
        .join("\n")
    );
}

#[test]
fn wrong_arguments_say_what_is_wrong() {
    let f = fixture();
    let answers = talk(
        &f,
        &[
            call(1, "set_summary", json!({ "body": "x", "summery": "typo" })),
            call(2, "flag_file", json!({ "path": "../x", "reason": "r" })),
            call(3, "get_summary", json!({ "base": "nope" })),
            call(4, "nothing", json!({})),
        ],
    );
    let (typo, failed) = text(&answers[0]);
    assert!(failed && typo.contains("summery"), "{typo}");
    let (outside, failed) = text(&answers[1]);
    assert!(failed && outside.contains("inside the repo"), "{outside}");
    let (range, failed) = text(&answers[2]);
    assert!(failed && range.contains("bad range"), "{range}");
    assert!(text(&answers[3]).1);
}

#[test]
fn list_findings_lists_them() {
    let f = fixture();
    f.write("README.md", "hi there\n");
    let answers = talk(
        &f,
        &[
            call(1, "list_findings", json!({})),
            call(2, "list_findings", json!({ "from": "main" })),
        ],
    );
    let (said, failed) = text(&answers[0]);
    assert!(!failed, "{said}");
    assert!(said.contains("No errors or warnings"), "{said}");
    let (said, failed) = text(&answers[1]);
    assert!(failed);
    assert_eq!(said, "give from and to together");
}

/// Stops the background server when the test ends, pass or fail.
struct Stopper<'a>(&'a Fixture);

impl Drop for Stopper<'_> {
    fn drop(&mut self) {
        let _ = self.0.run(&["stop"]);
    }
}

#[test]
fn open_canvas_starts_the_background_server() {
    let f = fixture();
    let _stop = Stopper(&f);
    let answers = talk(&f, &[call(1, "open_canvas", json!({ "no_open": true }))]);
    let (said, failed) = text(&answers[0]);
    assert!(!failed, "{said}");
    assert!(said.starts_with("The server is at http://"), "{said}");
    let status = String::from_utf8(f.run(&["status"]).stdout).unwrap();
    assert!(status.contains("running"), "{status}");
}

#[test]
fn ready_for_review_reaches_the_background_server() {
    let f = fixture();
    let _stop = Stopper(&f);
    let answers = talk(
        &f,
        &[call(
            1,
            "ready_for_review",
            json!({ "message": "Look at a.rs" }),
        )],
    );
    let (said, failed) = text(&answers[0]);
    assert!(!failed, "{said}");
    // The tests turn notifications off, and it says so.
    assert!(said.contains("ready"), "{said}");
    let wrong = talk(&f, &[call(2, "ready_for_review", json!({ "repo": "." }))]);
    let (said, failed) = text(&wrong[0]);
    assert!(failed, "{said}");
}
