//! Links between Rust crates follow their Cargo.toml.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

use std::fs;
use std::path::Path;

use git2::Repository;
use kopling_git::DiffRange;
use kopling_graph::{Graph, build};
use kopling_test_support::commit_all;

/// A workspace like this repo's: `server` depends on `models`, which
/// depends on `graph`. `cli` depends on `server`, through the workspace's
/// list. `other` stands alone.
const MANIFESTS: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\nserver = { path = \"crates/server\" }\n",
    ),
    ("crates/graph/Cargo.toml", "[package]\nname = \"graph\"\n"),
    (
        "crates/models/Cargo.toml",
        "[package]\nname = \"models\"\n\n[dependencies]\ngraph = { path = \"../graph\" }\n",
    ),
    (
        "crates/server/Cargo.toml",
        "[package]\nname = \"server\"\n\n[dependencies]\nmodels = { path = \"../models\" }\n",
    ),
    (
        "crates/cli/Cargo.toml",
        "[package]\nname = \"cli\"\n\n[dependencies]\nserver.workspace = true\n",
    ),
    ("crates/other/Cargo.toml", "[package]\nname = \"other\"\n"),
];

/// Each file defines its own name, and calls the others'.
const FILES: &[(&str, &str)] = &[
    ("crates/graph/src/lib.rs", "graph_thing"),
    ("crates/models/src/lib.rs", "models_thing"),
    ("crates/server/src/lib.rs", "server_thing"),
    ("crates/cli/src/main.rs", "cli_thing"),
    ("crates/other/src/lib.rs", "other_thing"),
];

fn body(own: &str, version: u32) -> String {
    let calls: String = FILES
        .iter()
        .filter(|(_, name)| *name != own)
        .map(|(_, name)| format!("    {name}();\n"))
        .collect();
    format!("pub fn {own}() -> u32 {{\n{calls}    {version}\n}}\n")
}

fn write_all(root: &Path, version: u32) {
    for (path, own) in FILES {
        fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        fs::write(root.join(path), body(own, version)).unwrap();
    }
}

fn workspace() -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    for (path, text) in MANIFESTS {
        fs::create_dir_all(dir.path().join(path).parent().unwrap()).unwrap();
        fs::write(dir.path().join(path), text).unwrap();
    }
    write_all(dir.path(), 1);
    commit_all(&repo, "first");
    write_all(dir.path(), 2);
    (dir, repo)
}

/// Each link, as the two crates' names.
fn links(graph: &Graph) -> Vec<(String, String)> {
    let krate = |p: &Path| {
        p.components()
            .nth(1)
            .unwrap()
            .as_os_str()
            .to_string_lossy()
            .into_owned()
    };
    let mut out: Vec<_> = graph
        .edges
        .iter()
        .map(|e| (krate(&e.from), krate(&e.to)))
        .collect();
    out.sort();
    out
}

const EXPECTED: &[(&str, &str)] = &[
    // Its own dependency.
    ("cli", "graph"),
    ("cli", "models"),
    ("cli", "server"),
    ("models", "graph"),
    // Through models: a crate can re-export another's names.
    ("server", "graph"),
    ("server", "models"),
];

fn expected() -> Vec<(String, String)> {
    EXPECTED
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn a_crate_links_only_to_crates_it_depends_on() {
    let (_dir, repo) = workspace();
    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    assert_eq!(links(&graph), expected());
}

#[test]
fn a_past_commit_reads_its_own_cargo_toml() {
    let (dir, repo) = workspace();
    commit_all(&repo, "second");
    // Changed on disk since: the commit's own Cargo.toml counts.
    fs::write(
        dir.path().join("crates/other/Cargo.toml"),
        "[package]\nname = \"other\"\n\n[dependencies]\ngraph = { path = \"../graph\" }\n",
    )
    .unwrap();
    let range = DiffRange::LastCommits { n: 1 };
    let graph = build(&repo, &range, None).unwrap();
    assert_eq!(links(&graph), expected());
}

#[test]
fn files_outside_a_crate_keep_their_links() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "pub fn helper() -> u32 {\n    1\n}\n",
    )
    .unwrap();
    fs::write(dir.path().join("b.rs"), "fn main() {\n    helper();\n}\n").unwrap();
    commit_all(&repo, "first");
    fs::write(
        dir.path().join("a.rs"),
        "pub fn helper() -> u32 {\n    2\n}\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("b.rs"),
        "fn main() {\n    helper();\n    helper();\n}\n",
    )
    .unwrap();
    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    assert_eq!(graph.edges.len(), 1);
}
