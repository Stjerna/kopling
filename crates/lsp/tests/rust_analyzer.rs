#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;
use std::time::Duration;

use kopling_lsp::{Location, Pool, Severity, State};
use kopling_syntax::Language;

#[test]
fn finds_references_with_rust_analyzer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let lib = "pub fn helper() -> u32 {\n    1\n}\n";
    let main = "fn main() {\n    demo::helper();\n}\n";
    fs::write(root.join("src/lib.rs"), lib).unwrap();
    fs::write(root.join("src/main.rs"), main).unwrap();

    let mut pool = Pool::new(&root, Duration::from_secs(120));
    let files = [
        (Path::new("src/lib.rs"), lib.as_bytes()),
        (Path::new("src/main.rs"), main.as_bytes()),
    ];
    let ready = pool.prepare(Language::Rust, &files);

    let status = &pool.statuses()[0];
    if let State::Missing { .. } = status.state {
        eprintln!("rust-analyzer not installed; skipping");
        return;
    }
    assert!(ready, "{status:?}");

    // `helper` is at line 1, byte column 7.
    let refs = pool
        .references(
            Language::Rust,
            Path::new("src/lib.rs"),
            lib.as_bytes(),
            1,
            7,
        )
        .unwrap();
    assert_eq!(
        refs,
        [Location {
            path: "src/main.rs".into(),
            line: 2
        }]
    );

    // And back: `helper` in main.rs, line 2, byte column 10.
    let defs = pool
        .definition(
            Language::Rust,
            Path::new("src/main.rs"),
            main.as_bytes(),
            2,
            10,
        )
        .unwrap();
    assert_eq!(
        defs,
        [Location {
            path: "src/lib.rs".into(),
            line: 1
        }]
    );
}

#[test]
fn reports_errors_with_rust_analyzer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let lib = "pub fn helper() -> u32 {\n    missing_name\n}\n";
    fs::write(root.join("src/lib.rs"), lib).unwrap();

    let mut pool = Pool::new(&root, Duration::from_secs(120));
    let path = Path::new("src/lib.rs");
    let ready = pool.prepare(Language::Rust, &[(path, lib.as_bytes())]);
    let status = &pool.statuses()[0];
    if let State::Missing { .. } = status.state {
        eprintln!("rust-analyzer not installed; skipping");
        return;
    }
    assert!(ready, "{status:?}");

    let found = pool.diagnostics(Language::Rust, &[path]);
    let list = &found[path];
    assert!(
        list.iter()
            .any(|d| d.line == 2 && d.severity == Severity::Error),
        "{list:?}"
    );
}
