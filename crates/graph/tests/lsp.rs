#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;
use std::time::Duration;

use git2::Repository;
use kopling_git::DiffRange;
use kopling_graph::{OutsideUse, build};
use kopling_lsp::{Pool, Severity, State};
use kopling_test_support::commit_all;

#[test]
fn rust_analyzer_confirms_drops_and_finds_outside_uses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let write = |path: &str, body: &str| fs::write(root.join(path), body).unwrap();
    fs::create_dir(root.join("src")).unwrap();
    write(
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        "src/lib.rs",
        "pub mod a;\npub mod b;\npub mod c;\npub mod e;\npub mod f;\n",
    );
    write("src/a.rs", "pub fn helper() -> u32 {\n    1\n}\n");
    write("src/b.rs", "pub fn run() -> u32 {\n    0\n}\n");
    write(
        "src/c.rs",
        "pub fn other() -> u32 {\n    crate::a::helper()\n}\n",
    );
    write("src/e.rs", "pub fn shared() {}\n");
    write("src/f.rs", "pub fn shared() {}\n");
    let repo = Repository::init(&root).unwrap();
    commit_all(&repo, "commit");

    write("src/a.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    write(
        "src/b.rs",
        "pub fn run() -> u32 {\n    crate::e::shared();\n    crate::a::helper()\n}\n",
    );
    write("src/e.rs", "pub fn shared() {\n}\n");
    write("src/f.rs", "pub fn shared() {\n}\n");

    // Without LSP, `shared` links b to both e and f.
    let rough = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    let has_edge = |g: &kopling_graph::Graph, from: &str, to: &str| {
        g.edges
            .iter()
            .any(|e| e.from == Path::new(from) && e.to == Path::new(to))
    };
    assert!(has_edge(&rough, "src/b.rs", "src/f.rs"));

    let mut pool = Pool::new(&root, Duration::from_secs(120));
    let graph = build(&repo, &DiffRange::Uncommitted, Some(&mut pool)).unwrap();
    if matches!(
        graph.lsp.first().map(|s| &s.state),
        Some(State::Missing { .. })
    ) {
        eprintln!("rust-analyzer not installed; skipping");
        return;
    }
    assert!(
        matches!(graph.lsp[0].state, State::Ready),
        "{:?}",
        graph.lsp
    );

    assert!(has_edge(&graph, "src/b.rs", "src/a.rs"));
    assert!(has_edge(&graph, "src/b.rs", "src/e.rs"));
    assert!(
        !has_edge(&graph, "src/b.rs", "src/f.rs"),
        "{:?}",
        graph.edges
    );
    assert!(
        graph
            .edges
            .iter()
            .all(|e| e.uses.iter().all(|u| u.confirmed))
    );

    let helper = graph
        .files
        .iter()
        .find(|f| f.change.path() == Path::new("src/a.rs"))
        .unwrap()
        .symbols
        .iter()
        .find(|s| s.name == "helper")
        .unwrap();
    assert_eq!(
        helper.used_elsewhere,
        [OutsideUse {
            path: "src/c.rs".into(),
            lines: vec![2]
        }]
    );
    assert!(!helper.unused);

    // Nothing calls `run` or f's `shared`.
    let unused = |path: &str, name: &str| {
        graph
            .files
            .iter()
            .find(|f| f.change.path() == Path::new(path))
            .unwrap()
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .unused
    };
    assert!(unused("src/b.rs", "run"));
    assert!(unused("src/f.rs", "shared"));
    assert!(!unused("src/e.rs", "shared"));
}

#[test]
fn rust_analyzer_finds_errors_on_added_lines_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let write = |path: &str, body: &str| fs::write(root.join(path), body).unwrap();
    fs::create_dir(root.join("src")).unwrap();
    write(
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    // An error that was there before the change.
    write(
        "src/lib.rs",
        "pub fn old() -> u32 {\n    old_missing\n}\n\npub fn new() -> u32 {\n    1\n}\n",
    );
    let repo = Repository::init(&root).unwrap();
    commit_all(&repo, "commit");

    write(
        "src/lib.rs",
        "pub fn old() -> u32 {\n    old_missing\n}\n\npub fn new() -> u32 {\n    new_missing\n}\n",
    );

    let mut pool = Pool::new(&root, Duration::from_secs(120));
    let graph = build(&repo, &DiffRange::Uncommitted, Some(&mut pool)).unwrap();
    if matches!(
        graph.lsp.first().map(|s| &s.state),
        Some(State::Missing { .. })
    ) {
        eprintln!("rust-analyzer not installed; skipping");
        return;
    }
    let findings = &graph.files[0].findings;
    assert!(
        findings
            .iter()
            .any(|f| f.line == 6 && f.severity == Severity::Error),
        "{findings:?}"
    );
    assert!(findings.iter().all(|f| f.line == 6), "{findings:?}");

    // Without a language server, there are none.
    let rough = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    assert!(rough.files[0].findings.is_empty());
}
