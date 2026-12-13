#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;

use git2::Repository;
use kopling_git::{DiffRange, changes};
use kopling_github::pulls::{open_pull_request, pull_request_moved};
use kopling_test_support::git;

fn commit(dir: &Path, name: &str, body: &str) {
    fs::write(dir.join(name), body).unwrap();
    git(dir, &["add", "."]);
    git(
        dir,
        &[
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            name,
        ],
    );
}

/// A remote laid out like GitHub's: the pull request's commits sit under
/// `refs/pull/1/head`, on no branch.
#[test]
fn opens_a_pull_request() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "--quiet", "--initial-branch=main"]);
    commit(&work, "a.txt", "one\n");
    git(&work, &["checkout", "--quiet", "-b", "feature"]);
    commit(&work, "b.txt", "pr\n");
    git(&work, &["checkout", "--quiet", "main"]);
    commit(&work, "c.txt", "later on main\n");
    git(
        tmp.path(),
        &["clone", "--quiet", "--bare", "work", "remote.git"],
    );
    let remote = tmp.path().join("remote.git");
    git(
        &remote,
        &["update-ref", "refs/pull/1/head", "refs/heads/feature"],
    );
    git(&remote, &["branch", "-D", "feature"]);

    git(tmp.path(), &["clone", "--quiet", "remote.git", "mine"]);
    let mine = tmp.path().join("mine");
    let repo = Repository::open(&mine).unwrap();

    let range = open_pull_request(&repo, 1, "main").unwrap();
    let DiffRange::Refs { to, .. } = &range else {
        panic!("not a refs range: {range:?}");
    };
    assert_eq!(to, "refs/kopling/pr/1");
    // Only the pull request's file: main moved on since, but that is not part of it.
    let repo = Repository::open(&mine).unwrap();
    let files: Vec<_> = changes(&repo, &range)
        .unwrap()
        .files
        .iter()
        .map(|f| f.path().display().to_string())
        .collect();
    assert_eq!(files, ["b.txt"]);

    assert!(open_pull_request(&repo, 1, "--upload-pack=evil").is_err());

    // Nothing new was pushed yet.
    assert!(!pull_request_moved(&repo, 1).unwrap());

    // A new commit on the pull request.
    git(&work, &["checkout", "--quiet", "-b", "more", "HEAD~1"]);
    commit(&work, "d.txt", "pushed later\n");
    git(
        &work,
        &[
            "push",
            "--quiet",
            "../remote.git",
            "more:refs/pull/1/head",
            "--force",
        ],
    );
    assert!(pull_request_moved(&repo, 1).unwrap());

    // Downloading it again catches up.
    open_pull_request(&repo, 1, "main").unwrap();
    assert!(!pull_request_moved(&repo, 1).unwrap());
}
