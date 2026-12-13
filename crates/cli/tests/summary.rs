//! `kopling summary`: writing, printing, flags and out of date.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::io::Write;
use std::process::{Output, Stdio};

use common::Fixture;

fn fixture() -> Fixture {
    let f = Fixture::with(&[("README.md", "hi\n"), ("b.rs", "fn b() {}\n")]);
    std::fs::create_dir(f.root().join("src")).unwrap();
    f.write("src/lib.rs", "fn a() {}\n");
    f.write("README.md", "hello\n");
    f
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

/// Runs kopling with `input` on stdin.
fn run_with(f: &Fixture, args: &[&str], input: &str) -> Output {
    let mut child = f
        .command(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn says_when_there_is_none() {
    let f = fixture();
    let text = stdout(&f.run(&["summary"]));
    assert!(
        text.starts_with("No summary of uncommitted changes in "),
        "{text}"
    );
    assert!(text.contains("kopling summary set"), "{text}");
    assert_eq!(stdout(&f.run(&["summary", "--json"])).trim(), "null");
}

#[test]
fn set_saves_markdown_and_prints_it() {
    let f = fixture();
    let out = run_with(
        &f,
        &["summary", "set"],
        "Says hello. See [the readme](README.md).\n",
    );
    assert_eq!(stdout(&out), "Saved the summary of uncommitted changes.\n");

    let text = stdout(&f.run(&["summary"]));
    assert!(
        text.starts_with("Summary of uncommitted changes in "),
        "{text}"
    );
    assert!(text.contains(", by agent, 20"), "{text}");
    assert!(
        text.contains("\nSays hello. See [the readme](README.md).\n"),
        "{text}"
    );
    assert!(
        text.contains("\nNot in the summary:\n  src/lib.rs\n"),
        "{text}"
    );
    assert!(!text.contains("Out of date"), "{text}");
}

#[test]
fn set_takes_json_and_rejects_typos() {
    let f = fixture();
    let json = r#"{
        "body": "All of it, and [the readme](README.md).",
        "flags": [{ "path": "src/lib.rs", "line": 1, "level": "must", "reason": "New." }]
    }"#;
    stdout(&run_with(
        &f,
        &["summary", "set", "--json", "--as", "bot"],
        json,
    ));
    let text = stdout(&f.run(&["summary"]));
    assert!(text.contains(", by bot, "), "{text}");
    assert!(
        text.contains("\nFlagged:\n  must  src/lib.rs:1  New.\n"),
        "{text}"
    );
    assert!(!text.contains("Not in the summary"), "{text}");

    for typo in ["summery", "stepz"] {
        let bad = run_with(
            &f,
            &["summary", "set", "--json"],
            &format!(r#"{{"{typo}": []}}"#),
        );
        assert!(!bad.status.success());
        assert!(stderr(&bad).contains(typo), "{}", stderr(&bad));
    }
    let empty = run_with(&f, &["summary", "set"], "  \n");
    assert!(stderr(&empty).contains("nothing came on stdin"));
}

#[test]
fn set_takes_steps() {
    let f = fixture();
    let json = r#"{
        "body": "All of it.",
        "steps": [
            { "title": "The code", "why": "Does the work.", "files": ["src/lib.rs:1-3"] },
            { "title": "The docs", "why": "", "files": ["README.md"] }
        ]
    }"#;
    stdout(&run_with(&f, &["summary", "set", "--json"], json));
    let text = stdout(&f.run(&["summary"]));
    assert!(
        text.contains(
            "\nSteps:\n  1. The code: Does the work.\n     src/lib.rs:1-3\n  2. The docs\n     README.md\n"
        ),
        "{text}"
    );
    // Files in a step count as named.
    assert!(!text.contains("Not in the summary"), "{text}");
}

#[test]
fn set_reports_what_does_not_fit_the_change() {
    let f = fixture();
    let json = r#"{
        "body": "All of it.",
        "flags": [{ "path": "nope.rs", "reason": "Typo." }],
        "steps": [{
            "title": "The code",
            "why": "Does the work.",
            "files": ["src/lib.rs:20-24"],
            "notes": [{ "at": "nope.rs:3", "text": "Why it is there." }]
        }]
    }"#;
    let out = run_with(&f, &["summary", "set", "--json"], json);
    // It saves, and says on stderr what in it the change does not have.
    assert_eq!(stdout(&out), "Saved the summary of uncommitted changes.\n");
    assert_eq!(
        stderr(&out),
        [
            "Error: Step 1 note 1: nope.rs has no changes in uncommitted changes, so the note can't show.",
            "Warning: nope.rs has no changes in uncommitted changes.",
            "Warning: Step 1 \"The code\": src/lib.rs:20-24 has no changed lines.",
            "Note: In no step: README.md.",
            "Fix them and run kopling summary set again.",
            "",
        ].join("\n")
    );
    // The next set fixes them, and says nothing.
    let fits = r#"{
        "body": "All of it.",
        "steps": [
            { "title": "The code", "why": "Does the work.", "files": ["src/lib.rs"] },
            { "title": "The docs", "why": "", "files": ["README.md"] }
        ]
    }"#;
    let clean = run_with(&f, &["summary", "set", "--json"], fits);
    assert_eq!(stderr(&clean), "");
}

#[test]
fn notes_keep_their_line_and_print_under_their_step() {
    let f = fixture();
    let json = r#"{
        "body": "All of it.",
        "steps": [{ "title": "The docs", "why": "", "files": ["README.md"], "notes": [
            { "at": "README.md:1", "text": "Says hello now." },
            { "at": "./README.md:1", "old": true, "text": "Said hi." }
        ] }]
    }"#;
    stdout(&run_with(&f, &["summary", "set", "--json"], json));
    let text = stdout(&f.run(&["summary"]));
    assert!(
        text.contains(
            "     1.1 README.md:1: Says hello now.\n     1.2 README.md:1 (removed): Said hi.\n"
        ),
        "{text}"
    );
    // Each note keeps its line's text, to find the line once the diff moves on.
    let view: serde_json::Value =
        serde_json::from_str(&stdout(&f.run(&["summary", "--json"]))).unwrap();
    assert_eq!(view["steps"][0]["notes"][0]["code"], "hello");
    assert_eq!(view["steps"][0]["notes"][1]["code"], "hi");
}

#[test]
fn flags_build_up_a_summary() {
    let f = fixture();
    stdout(&f.run(&["summary", "flag", "README.md", "Says", "hello", "now"]));
    stdout(&f.run(&["summary", "flag", "src/lib.rs:1", "--must", "New", "code"]));
    let out = f.run(&["summary", "flag", "nope.rs", "Typo"]);
    assert!(
        stderr(&out).contains("Note: nope.rs has no changes in uncommitted changes."),
        "{}",
        stderr(&out)
    );
    let text = stdout(&f.run(&["summary"]));
    assert!(
        text.contains(
            "\nFlagged:\n  must  src/lib.rs:1  New code\n  look  README.md  Says hello now\n  look  nope.rs  Typo\n"
        ),
        "{text}"
    );
}

#[test]
fn paths_outside_the_repo_fail() {
    let f = fixture();
    let out = f.run(&["summary", "flag", "../x.rs", "why"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("inside the repo"), "{}", stderr(&out));
}

#[test]
fn it_is_out_of_date_once_the_changes_move_on() {
    let f = fixture();
    stdout(&run_with(&f, &["summary", "set"], "Hello."));
    f.write("src/lib.rs", "fn a() { b() }\n");
    let text = stdout(&f.run(&["summary"]));
    assert!(
        text.contains("\nOut of date: the changes moved on"),
        "{text}"
    );
    let json: serde_json::Value =
        serde_json::from_str(&stdout(&f.run(&["summary", "--json"]))).unwrap();
    assert_eq!(json["out_of_date"], true);
    assert_eq!(json["body"], "Hello.");
    assert_eq!(
        json["not_mentioned"],
        serde_json::json!(["README.md", "src/lib.rs"])
    );
}

#[test]
fn each_range_has_its_own() {
    let f = fixture();
    stdout(&run_with(&f, &["summary", "set"], "Uncommitted."));
    stdout(&run_with(
        &f,
        &["summary", "set", "--last", "1"],
        "The commit.",
    ));
    assert!(stdout(&f.run(&["summary"])).contains("\nUncommitted.\n"));
    let last = stdout(&f.run(&["summary", "-l", "1"]));
    assert!(last.starts_with("Summary of last commit"), "{last}");
    assert!(last.contains("\nThe commit.\n"), "{last}");
    let bad = f.run(&["summary", "--base", "nope"]);
    assert!(stderr(&bad).contains("bad range"), "{}", stderr(&bad));
}

#[test]
fn a_commit_ends_the_uncommitted_summary() {
    let f = fixture();
    stdout(&run_with(&f, &["summary", "set"], "First round."));
    common::commit_all(&f.repo, "second");
    assert!(stdout(&f.run(&["summary"])).starts_with("No summary"));

    // The next round starts its own.
    f.write("src/lib.rs", "fn a() { b() }\n");
    stdout(&run_with(&f, &["summary", "set"], "Second round."));
    assert!(stdout(&f.run(&["summary"])).contains("\nSecond round.\n"));
}

#[test]
fn clear_removes_it() {
    let f = fixture();
    assert_eq!(
        stdout(&f.run(&["summary", "clear"])),
        "There was no summary of uncommitted changes.\n"
    );
    stdout(&run_with(&f, &["summary", "set"], "Hello."));
    assert_eq!(
        stdout(&f.run(&["summary", "clear"])),
        "Cleared the summary of uncommitted changes.\n"
    );
    assert!(stdout(&f.run(&["summary"])).starts_with("No summary"));
}

#[test]
fn help_shows_the_json_format() {
    let f = fixture();
    let text = stdout(&f.run(&["summary", "--help"]));
    assert!(text.contains("\"flags\": ["), "{text}");
    assert!(text.contains("kopling summary flag"), "{text}");
}
