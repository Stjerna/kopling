#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;

use git2::{Repository, Signature};
use kopling_git::worktree::worktrees;

fn setup() -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    {
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = Signature::now("Test", "test@example.com").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "first", &tree, &[])
            .unwrap();
    }
    (dir, repo)
}

#[test]
fn lists_the_main_checkout_then_each_worktree() {
    let (dir, repo) = setup();
    let feature = dir.path().join(".claude/worktrees/feature");
    let gone = dir.path().join(".claude/worktrees/gone");
    fs::create_dir_all(feature.parent().unwrap()).unwrap();
    repo.worktree("feature", &feature, None).unwrap();
    repo.worktree("gone", &gone, None).unwrap();
    fs::write(feature.join("b.txt"), "new\n").unwrap();
    fs::remove_dir_all(&gone).unwrap();

    let list = worktrees(&repo).unwrap();
    assert_eq!(list.len(), 3);
    // The worktrees folder inside it doesn't make the main checkout dirty.
    let main = &list[0];
    assert!(main.current && !main.dirty && !main.missing);
    assert_eq!(
        main.path.canonicalize().unwrap(),
        dir.path().canonicalize().unwrap()
    );
    assert!(main.head.is_some() && main.time.is_some());

    let wt = list
        .iter()
        .find(|w| w.branch.as_deref() == Some("feature"))
        .unwrap();
    assert!(wt.dirty && !wt.current && !wt.missing);
    let lost = list
        .iter()
        .find(|w| w.branch.as_deref() == Some("gone"))
        .unwrap();
    assert!(lost.missing);

    // From inside a worktree, that worktree is the current one.
    let inside = Repository::open(&feature).unwrap();
    let list = worktrees(&inside).unwrap();
    let current: Vec<_> = list.iter().filter(|w| w.current).collect();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].branch.as_deref(), Some("feature"));
}
