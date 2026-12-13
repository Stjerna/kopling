#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;
use std::time::Duration;

use kopling_lsp::{Pool, State};
use kopling_syntax::Language;

#[test]
fn finds_references_with_postgres_lsp() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let schema = "CREATE TABLE users (\n  id INT PRIMARY KEY\n);\n";
    let query = "SELECT id\nFROM users;\n";
    fs::write(root.join("schema.sql"), schema).unwrap();
    fs::write(root.join("query.sql"), query).unwrap();

    let mut pool = Pool::new(&root, Duration::from_secs(120));
    let files = [
        (Path::new("schema.sql"), schema.as_bytes()),
        (Path::new("query.sql"), query.as_bytes()),
    ];
    let ready = pool.prepare(Language::Sql, &files);

    let status = &pool.statuses()[0];
    if let State::Missing { .. } = status.state {
        eprintln!("postgres-lsp not installed; skipping");
        return;
    }
    assert!(ready, "{status:?}");

    // `users` is at line 1, byte column 13.
    let refs = pool
        .references(
            Language::Sql,
            Path::new("schema.sql"),
            schema.as_bytes(),
            1,
            13,
        )
        .unwrap();
    assert!(
        refs.iter()
            .any(|r| r.path == Path::new("query.sql") && r.line == 2),
        "{refs:?}"
    );
}
