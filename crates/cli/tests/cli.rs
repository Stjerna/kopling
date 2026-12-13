//! The command line: flags, `--print` and `--json`.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::process::Output;

use common::{Fixture, commit_all};

const LIB: &str = "pub fn helper() -> u32 {\n    1\n}\n";
const MAIN: &str = "fn main() {\n    helper();\n}\n";

/// A repo where `main.rs` calls `helper` in `lib.rs`.
fn calls() -> Fixture {
    Fixture::with(&[("lib.rs", LIB), ("main.rs", MAIN)])
}

/// Both files changed, so the link shows.
fn edited() -> Fixture {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    fixture.write("main.rs", "fn main() {\n    helper();\n    helper();\n}\n");
    fixture
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    assert!(!out.status.success(), "expected it to fail");
    String::from_utf8(out.stderr.clone()).unwrap()
}

#[test]
fn print_lists_files_symbols_and_links() {
    let text = stdout(&edited().run(&["--print", "--no-lsp"]));
    assert!(text.contains("Range: uncommitted"), "{text}");
    assert!(text.contains("2 files changed, +2 -1"), "{text}");
    assert!(text.contains("M  lib.rs"), "{text}");
    assert!(text.contains("~ helper (function"), "{text}");
    assert!(text.contains("main.rs -> lib.rs  helper*"), "{text}");
    // Without language servers, there is no "?" for unconfirmed names.
    assert!(!text.contains("Language servers:"), "{text}");
}

#[test]
fn print_says_when_nothing_changed() {
    let text = stdout(&calls().run(&["--print", "--no-lsp"]));
    assert!(text.contains("No changes."), "{text}");
}

#[test]
fn print_shows_added_deleted_and_renamed_files() {
    let fixture = calls();
    fixture.write("new.rs", "fn fresh() {}\n");
    std::fs::remove_file(fixture.root().join("lib.rs")).unwrap();
    let text = stdout(&fixture.run(&["--print", "--no-lsp"]));
    assert!(text.contains("A  new.rs"), "{text}");
    assert!(text.contains("D  lib.rs"), "{text}");

    let fixture = calls();
    common::git(fixture.root(), &["mv", "lib.rs", "util.rs"]);
    commit_all(&fixture.repo, "rename");
    let text = stdout(&fixture.run(&["--print", "--no-lsp", "--last", "1"]));
    assert!(text.contains("R  lib.rs -> util.rs"), "{text}");
}

#[test]
fn print_pairs_tests_with_their_code() {
    let fixture = calls();
    fixture.write("invoice.rs", "fn total() {}\n");
    fixture.write("invoice_test.rs", "fn checks_total() {}\n");
    let text = stdout(&fixture.run(&["--print", "--no-lsp"]));
    assert!(text.contains("[tests invoice.rs]"), "{text}");
}

#[test]
fn json_is_the_graph() {
    let out = edited().run(&["--json", "--no-lsp"]);
    let graph: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(graph["range"]["kind"], "uncommitted");
    assert_eq!(graph["files"].as_array().unwrap().len(), 2);
    assert_eq!(graph["edges"][0]["from"], "main.rs");
    assert_eq!(graph["lsp"], serde_json::json!([]));
}

#[test]
fn range_flags_pick_the_changes() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    commit_all(&fixture.repo, "second");
    common::git(fixture.root(), &["checkout", "-q", "-b", "feature"]);
    fixture.write("main.rs", "fn main() {}\n");
    commit_all(&fixture.repo, "third");

    let files = |args: &[&str]| -> Vec<String> {
        let mut all = vec!["--json", "--no-lsp"];
        all.extend_from_slice(args);
        let graph: serde_json::Value = serde_json::from_str(&stdout(&fixture.run(&all))).unwrap();
        graph["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["new_path"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(files(&[]), Vec::<String>::new());
    assert_eq!(files(&["--last", "1"]), ["main.rs"]);
    assert_eq!(files(&["--last", "2"]), ["lib.rs", "main.rs"]);
    assert_eq!(files(&["--base", "main"]), ["main.rs"]);
    assert_eq!(files(&["--from", "HEAD~2", "--to", "HEAD~1"]), ["lib.rs"]);
}

#[test]
fn flags_that_clash_are_refused() {
    let fixture = calls();
    for args in [
        &["--print", "--json"][..],
        &["--last", "1", "--uncommitted"],
        &["--from", "HEAD"],
        &["--to", "HEAD"],
        &["--last", "nope"],
    ] {
        let out = fixture.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn print_takes_one_repo() {
    let fixture = calls();
    let root = fixture.root().to_str().unwrap();
    let err = stderr(&fixture.run(&["--print", "--no-lsp", "-r", root, "-r", root]));
    assert!(err.contains("--print and --json take one repo"), "{err}");
}

#[test]
fn print_outside_a_repo_fails() {
    let fixture = calls();
    let out = fixture
        .command(&["--print", "--no-lsp"])
        .current_dir(fixture.home.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
}

#[test]
fn a_bad_ref_fails_before_the_server_starts() {
    // Not in the app later, where it is harder to see.
    let fixture = calls();
    let err = stderr(&fixture.run(&["--no-open", "--no-lsp", "--from", "nope", "--to", "HEAD"]));
    assert!(err.contains("bad range"), "{err}");
}

#[test]
fn outside_a_repo_the_link_opens_the_picker() {
    let fixture = calls();
    let mut child = fixture
        .command(&["--no-open", "--no-lsp", "--foreground"])
        .current_dir(fixture.home.path())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(child.stdout.take().unwrap()),
        &mut line,
    )
    .unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(line.trim().ends_with('/'), "{line}");
}
