//! `kopling findings`, on changes no language server reads, so no server
//! starts. `crates/graph/tests/lsp.rs` checks real ones.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use common::Fixture;

fn text(out: &std::process::Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn says_none_and_that_nothing_checked() {
    let f = Fixture::with(&[("README.md", "hi\n")]);
    f.write("README.md", "hi there\n");
    let out = text(&f.run(&["findings"]));
    assert!(
        out.contains("No errors or warnings from language servers"),
        "{out}"
    );
    assert!(
        out.contains("No changed file has a language server"),
        "{out}"
    );
}

#[test]
fn json_is_an_empty_list() {
    let f = Fixture::with(&[("README.md", "hi\n")]);
    f.write("README.md", "hi there\n");
    let out = text(&f.run(&["findings", "--json"]));
    let list: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(list, serde_json::json!([]));
}

#[test]
fn takes_range_flags() {
    let f = Fixture::with(&[("README.md", "hi\n")]);
    let out = text(&f.run(&["findings", "--last", "1"]));
    assert!(out.contains("(last commit)"), "{out}");
}
