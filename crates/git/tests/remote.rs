#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;

use git2::Repository;
use kopling_git::remote::{main_remote, web_url, web_url_with};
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

#[test]
fn web_urls() {
    let cases = [
        (
            "git@github.com:owner/repo.git",
            Some("https://github.com/owner/repo"),
        ),
        (
            "github.com:owner/repo",
            Some("https://github.com/owner/repo"),
        ),
        (
            "https://github.com/owner/repo.git",
            Some("https://github.com/owner/repo"),
        ),
        (
            "https://user:pw@github.com/owner/repo/",
            Some("https://github.com/owner/repo"),
        ),
        (
            "ssh://git@gitlab.com:2222/group/sub/repo.git",
            Some("https://gitlab.com/group/sub/repo"),
        ),
        (
            "http://git.local:8080/repo",
            Some("http://git.local:8080/repo"),
        ),
        ("/home/me/remote.git", None),
        ("./remote.git", None),
        ("file:///home/me/remote.git", None),
    ];
    for (url, want) in cases {
        assert_eq!(web_url(url).as_deref(), want, "{url}");
    }
}

/// An alias from `~/.ssh/config`, like `Host github-work`, names the real
/// host. Only SSH URLs go through it.
#[test]
fn web_urls_resolve_ssh_aliases() {
    let resolve = |host: &str| match host {
        "github-work" => "github.com".to_string(),
        other => other.to_string(),
    };
    let cases = [
        (
            "git@github-work:org/repo.git",
            Some("https://github.com/org/repo"),
        ),
        (
            "ssh://git@github-work:22/org/repo.git",
            Some("https://github.com/org/repo"),
        ),
        (
            "https://github-work/org/repo",
            Some("https://github-work/org/repo"),
        ),
        ("/home/me/remote.git", None),
    ];
    for (url, want) in cases {
        assert_eq!(web_url_with(url, resolve).as_deref(), want, "{url}");
    }
}

#[test]
fn main_remote_prefers_the_tracked_one() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "--quiet", "--initial-branch=main"]);
    commit(dir.path(), "a.txt", "one\n");
    let repo = Repository::open(dir.path()).unwrap();
    assert_eq!(main_remote(&repo).unwrap(), None);

    git(
        dir.path(),
        &["remote", "add", "upstream", "git@github.com:them/repo.git"],
    );
    let only = main_remote(&repo).unwrap().unwrap();
    assert_eq!(only.name, "upstream");
    assert_eq!(
        only.web_url.as_deref(),
        Some("https://github.com/them/repo")
    );

    git(dir.path(), &["remote", "add", "origin", "/somewhere/else"]);
    let origin = main_remote(&repo).unwrap().unwrap();
    assert_eq!(origin.name, "origin");
    assert_eq!(origin.web_url, None);

    git(dir.path(), &["config", "branch.main.remote", "upstream"]);
    git(
        dir.path(),
        &["config", "branch.main.merge", "refs/heads/main"],
    );
    assert_eq!(main_remote(&repo).unwrap().unwrap().name, "upstream");
}
