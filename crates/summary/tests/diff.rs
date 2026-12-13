#![allow(clippy::unwrap_used)] // Tests may unwrap.
use kopling_git::{DiffRange, changes};
use kopling_summary::diff_hash;
use kopling_test_support::{commit_all, write};
use tempfile::TempDir;

fn hash(dir: &std::path::Path) -> String {
    let repo = git2::Repository::open(dir).unwrap();
    diff_hash(&changes(&repo, &DiffRange::Uncommitted).unwrap().files)
}

#[test]
fn the_hash_follows_the_diff_not_the_file_times() {
    let dir = TempDir::new().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    write(dir.path(), "a.txt", "one\n");
    commit_all(&repo, "first");

    let clean = hash(dir.path());
    write(dir.path(), "a.txt", "two\n");
    let changed = hash(dir.path());
    assert_ne!(clean, changed);
    assert_eq!(changed.len(), 16);

    // Writing the same text again changes the file's time, not the diff.
    write(dir.path(), "a.txt", "two\n");
    assert_eq!(hash(dir.path()), changed);

    write(dir.path(), "a.txt", "three\n");
    assert_ne!(hash(dir.path()), changed);

    write(dir.path(), "a.txt", "one\n");
    assert_eq!(hash(dir.path()), clean);
}
