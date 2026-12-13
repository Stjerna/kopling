#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::{Path, PathBuf};

use git2::Repository;
use kopling_git::actions::{commit, discard, fetch, pull, push, sync_state};
use kopling_git::{DiffRange, changes, is_dirty};
use kopling_test_support::{git, write};

fn read(root: &Path, name: &str) -> Option<String> {
    fs::read_to_string(root.join(name)).ok()
}

/// A repo with user config set, so `git commit` works anywhere.
fn init(dir: &Path) -> Repository {
    git(dir, &["init", "--quiet", "--initial-branch=main"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
    Repository::open(dir).unwrap()
}

fn setup() -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = init(dir.path());
    write(dir.path(), "a.txt", "one\n");
    write(dir.path(), "b.txt", "keep\n");
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "--quiet", "-m", "first"]);
    (dir, repo)
}

/// Two clones of one bare remote, both on `main` and tracking it.
fn with_remote() -> (tempfile::TempDir, Repository, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let remote = tmp.path().join("remote.git");
    let mine = tmp.path().join("mine");
    let theirs = tmp.path().join("theirs");
    fs::create_dir_all(&mine).unwrap();
    git(
        tmp.path(),
        &[
            "init",
            "--quiet",
            "--bare",
            "--initial-branch=main",
            "remote.git",
        ],
    );
    let repo = init(&mine);
    write(&mine, "a.txt", "one\n");
    git(&mine, &["add", "."]);
    git(&mine, &["commit", "--quiet", "-m", "first"]);
    git(
        &mine,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&mine, &["push", "--quiet", "-u", "origin", "main"]);
    git(
        tmp.path(),
        &["clone", "--quiet", remote.to_str().unwrap(), "theirs"],
    );
    git(&theirs, &["config", "commit.gpgsign", "false"]);
    (tmp, repo, theirs)
}

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

#[test]
fn discard_restores_modified_and_deleted_and_removes_new() {
    let (dir, repo) = setup();
    let root = dir.path();
    write(root, "a.txt", "changed\n");
    fs::remove_file(root.join("b.txt")).unwrap();
    write(root, "new.txt", "hello\n");
    write(root, "staged.txt", "staged\n");
    git(root, &["add", "staged.txt"]);

    let (outcome, backup) =
        discard(&repo, &paths(&["a.txt", "b.txt", "new.txt", "staged.txt"])).unwrap();
    assert_eq!(outcome.message, "Discarded changes to 4 files.");
    assert_eq!(read(root, "a.txt").as_deref(), Some("one\n"));
    assert_eq!(read(root, "b.txt").as_deref(), Some("keep\n"));
    assert_eq!(read(root, "new.txt"), None);
    assert_eq!(read(root, "staged.txt"), None);
    assert!(!is_dirty(&repo).unwrap());

    backup.unwrap().restore().unwrap();
    assert_eq!(read(root, "a.txt").as_deref(), Some("changed\n"));
    assert_eq!(read(root, "b.txt"), None);
    assert_eq!(read(root, "new.txt").as_deref(), Some("hello\n"));
    assert_eq!(read(root, "staged.txt").as_deref(), Some("staged\n"));
}

#[test]
fn discard_leaves_other_files_alone() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "changed\n");
    write(dir.path(), "b.txt", "also changed\n");
    discard(&repo, &paths(&["a.txt"])).unwrap();
    assert_eq!(read(dir.path(), "a.txt").as_deref(), Some("one\n"));
    assert_eq!(read(dir.path(), "b.txt").as_deref(), Some("also changed\n"));
}

#[test]
fn discard_takes_paths_literally() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "changed\n");
    write(dir.path(), "*.txt", "star\n");
    discard(&repo, &paths(&["*.txt"])).unwrap();
    assert_eq!(read(dir.path(), "a.txt").as_deref(), Some("changed\n"));
    assert_eq!(read(dir.path(), "*.txt"), None);
}

#[test]
fn discard_refuses_paths_outside_the_repo_and_skips_unchanged_ones() {
    let (dir, repo) = setup();
    assert!(discard(&repo, &paths(&["../a.txt"])).is_err());
    assert!(discard(&repo, &[dir.path().join("a.txt")]).is_err());
    // Unchanged and ignored files are never touched.
    write(dir.path(), ".gitignore", "secret.txt\n");
    write(dir.path(), "secret.txt", "keep me\n");
    let (outcome, _) = discard(&repo, &paths(&["b.txt", "secret.txt", ".gitignore"])).unwrap();
    assert_eq!(outcome.message, "Discarded changes to 1 file.");
    assert_eq!(read(dir.path(), "secret.txt").as_deref(), Some("keep me\n"));
    assert!(discard(&repo, &paths(&["b.txt"])).is_err());
}

#[test]
fn commit_takes_only_the_given_files() {
    let (dir, repo) = setup();
    let root = dir.path();
    write(root, "a.txt", "changed\n");
    write(root, "new.txt", "hello\n");
    fs::remove_file(root.join("b.txt")).unwrap();
    write(root, "later.txt", "not yet\n");

    let outcome = commit(&repo, &paths(&["a.txt", "new.txt", "b.txt"]), "Add things").unwrap();
    assert!(
        outcome.message.starts_with("Committed 3 files as "),
        "{}",
        outcome.message
    );

    let set = changes(&repo, &DiffRange::LastCommits { n: 1 }).unwrap();
    let mut got: Vec<_> = set
        .files
        .iter()
        .map(|f| f.path().to_string_lossy().into_owned())
        .collect();
    got.sort();
    assert_eq!(got, ["a.txt", "b.txt", "new.txt"]);
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    assert_eq!(head.summary().unwrap(), Some("Add things"));

    let left = changes(&repo, &DiffRange::Uncommitted).unwrap();
    assert_eq!(left.files.len(), 1);
    assert_eq!(left.files[0].path(), Path::new("later.txt"));
}

#[test]
fn commit_keeps_other_staged_changes_out() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "changed\n");
    write(dir.path(), "b.txt", "staged\n");
    git(dir.path(), &["add", "b.txt"]);
    commit(&repo, &paths(&["a.txt"]), "Only a").unwrap();
    let set = changes(&repo, &DiffRange::LastCommits { n: 1 }).unwrap();
    assert_eq!(set.files.len(), 1);
    assert_eq!(set.files[0].path(), Path::new("a.txt"));
    assert_eq!(read(dir.path(), "b.txt").as_deref(), Some("staged\n"));
}

#[test]
fn commit_takes_a_staged_rename_by_both_its_paths() {
    let (dir, repo) = setup();
    git(dir.path(), &["mv", "a.txt", "moved.txt"]);
    // The new path first, then the old one, as the app sends them.
    commit(&repo, &paths(&["moved.txt", "a.txt"]), "Move a").unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let tree = head.tree().unwrap();
    assert!(tree.get_name("moved.txt").is_some());
    assert!(tree.get_name("a.txt").is_none());
    assert!(!is_dirty(&repo).unwrap());
}

#[test]
fn commit_needs_a_message_and_changes() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", "changed\n");
    assert!(commit(&repo, &paths(&["a.txt"]), "  ").is_err());
    assert!(commit(&repo, &paths(&["b.txt"]), "Nothing").is_err());
}

#[test]
fn sync_state_without_a_remote() {
    let (_dir, repo) = setup();
    let state = sync_state(&repo).unwrap();
    assert_eq!(state.upstream, None);
    assert!(!state.has_remote);
    assert!(fetch(&repo).is_err());
    assert!(push(&repo).is_err());
    assert!(pull(&repo).is_err());
}

#[test]
fn fetch_then_pull_fast_forwards() {
    let (_tmp, repo, theirs) = with_remote();
    let mine = repo.workdir().unwrap().to_path_buf();
    write(&theirs, "b.txt", "from them\n");
    git(&theirs, &["add", "."]);
    git(&theirs, &["commit", "--quiet", "-m", "theirs 1"]);
    write(&theirs, "c.txt", "more\n");
    git(&theirs, &["add", "."]);
    git(&theirs, &["commit", "--quiet", "-m", "theirs 2"]);
    git(&theirs, &["push", "--quiet"]);

    let state = sync_state(&repo).unwrap();
    assert_eq!(
        (state.upstream.as_deref(), state.ahead, state.behind),
        (Some("origin/main"), 0, 0)
    );

    let outcome = fetch(&repo).unwrap();
    assert_eq!(outcome.message, "Fetched. origin/main has 2 new commits.");
    let repo = Repository::open(&mine).unwrap();
    assert_eq!(sync_state(&repo).unwrap().behind, 2);
    assert_eq!(read(&mine, "b.txt"), None);

    let outcome = pull(&repo).unwrap();
    assert_eq!(outcome.message, "Pulled 2 commits from origin/main.");
    assert_eq!(read(&mine, "b.txt").as_deref(), Some("from them\n"));
    let repo = Repository::open(&mine).unwrap();
    assert_eq!(sync_state(&repo).unwrap().behind, 0);
}

#[test]
fn pull_stops_when_branches_split() {
    let (_tmp, repo, theirs) = with_remote();
    let mine = repo.workdir().unwrap().to_path_buf();
    write(&theirs, "b.txt", "theirs\n");
    git(&theirs, &["add", "."]);
    git(&theirs, &["commit", "--quiet", "-m", "theirs"]);
    git(&theirs, &["push", "--quiet"]);
    write(&mine, "c.txt", "mine\n");
    git(&mine, &["add", "."]);
    git(&mine, &["commit", "--quiet", "-m", "mine"]);

    let e = pull(&repo).unwrap_err().to_string();
    assert!(e.contains("merge or rebase"), "{e}");
    let e = push(&repo).unwrap_err().to_string();
    assert!(e.contains("Pull first"), "{e}");
}

#[test]
fn push_sends_commits_and_sets_up_new_branches() {
    let (_tmp, repo, theirs) = with_remote();
    let mine = repo.workdir().unwrap().to_path_buf();
    assert!(push(&repo).unwrap().message.starts_with("Nothing to push"));

    write(&mine, "b.txt", "mine\n");
    git(&mine, &["add", "."]);
    git(&mine, &["commit", "--quiet", "-m", "mine"]);
    let repo = Repository::open(&mine).unwrap();
    assert_eq!(sync_state(&repo).unwrap().ahead, 1);
    assert_eq!(
        push(&repo).unwrap().message,
        "Pushed 1 commit to origin/main."
    );
    git(&theirs, &["pull", "--quiet"]);
    assert_eq!(read(&theirs, "b.txt").as_deref(), Some("mine\n"));

    git(&mine, &["switch", "--quiet", "-c", "topic"]);
    let repo = Repository::open(&mine).unwrap();
    assert_eq!(sync_state(&repo).unwrap().upstream, None);
    assert_eq!(
        push(&repo).unwrap().message,
        "Pushed topic to origin. It now tracks origin/topic."
    );
    let repo = Repository::open(&mine).unwrap();
    assert_eq!(
        sync_state(&repo).unwrap().upstream.as_deref(),
        Some("origin/topic")
    );
}
