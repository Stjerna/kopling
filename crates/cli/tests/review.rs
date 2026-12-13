//! Reviewing a pull request, with a fake `gh` that writes down what it
//! was asked and answers like GitHub would.

#![allow(clippy::unwrap_used)] // Tests may unwrap.
#![cfg(feature = "github")]

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use common::{Fixture, Server, encode, git};

/// A repo on GitHub with pull request #7 downloaded, and a fake `gh`
/// whose calls end up in the returned log file, one argument per line.
/// What it reads with `--input -` ends up in `gh-input.json` next to it.
fn setup(fixture: &Fixture, gh_head: &str) -> (Server, PathBuf) {
    let root = fixture.root();
    git(
        root,
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    git(root, &["update-ref", "refs/kopling/pr/7", "HEAD"]);

    let bin = fixture.home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let log = fixture.home.path().join("gh.log");
    let script = format!(
        r#"#!/bin/sh
for arg in "$@"; do printf '%s\n' "$arg" >> '{log}'; done
echo --- >> '{log}'
case "$*" in *"--input -"*) cat > '{input}' ;; esac
case "$*" in
  "api graphql --hostname github.com "*) echo '{{"data":{{"viewer":{{"login":"me"}},"repository":{{"pullRequest":{{"number":7,"title":"Fix it","url":"https://github.com/owner/repo/pull/7","body":"<!-- What --> Fixes **it**.","author":{{"login":"them"}},"state":"OPEN","isDraft":false,"headRefOid":"{gh_head}","headRefName":"fix","baseRefName":"main","latestOpinionatedReviews":{{"nodes":[{{"state":"CHANGES_REQUESTED","author":{{"login":"ann"}},"commit":{{"oid":"{gh_head}"}}}}]}}}}}}}}}}' ;;
  *reviews*) echo '{{}}' ;;
  *replies*) echo '{{"id":9,"in_reply_to_id":1,"path":"a.txt","line":1,"side":"RIGHT","body":"Yes.","user":{{"login":"me"}},"created_at":"2026-10-27T10:00:00Z","html_url":"https://github.com/owner/repo/pull/7#discussion_r9"}}' ;;
  *comments*) echo '{{"id":8,"in_reply_to_id":null,"path":"a.txt","line":1,"side":"LEFT","body":"Why?","user":{{"login":"me"}},"created_at":"2026-10-27T10:00:00Z","html_url":"https://github.com/owner/repo/pull/7#discussion_r8"}}' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#,
        log = log.display(),
        input = fixture.home.path().join("gh-input.json").display(),
    );
    let gh = bin.join("gh");
    fs::write(&gh, script).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();

    let mut path = OsString::from(&bin);
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);
    (server, log)
}

fn head(fixture: &Fixture) -> String {
    fixture.repo.head().unwrap().target().unwrap().to_string()
}

fn repo_query(root: &Path) -> String {
    format!("repo={}", encode(&root.to_string_lossy()))
}

/// What the fake `gh` last read with `--input -`.
fn input(fixture: &Fixture) -> serde_json::Value {
    let text = fs::read_to_string(fixture.home.path().join("gh-input.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The calls the fake `gh` got, each as its list of arguments.
fn calls(log: &Path) -> Vec<Vec<String>> {
    let text = fs::read_to_string(log).unwrap_or_default();
    text.split("---\n")
        .filter(|call| !call.is_empty())
        .map(|call| call.lines().map(String::from).collect())
        .collect()
}

#[test]
fn review_info_says_who_is_logged_in_and_if_it_is_up_to_date() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, _) = setup(&fixture, &head(&fixture));
    let path = format!(
        "/api/github/pull-request-review-info?{}&number=7",
        repo_query(fixture.root())
    );
    let info = server.get(&path).json();
    assert_eq!(info["viewer"], "me");
    assert_eq!(info["author"], "them");
    assert_eq!(info["title"], "Fix it");
    assert_eq!(info["head"], "fix");
    assert_eq!(info["base"], "main");
    assert_eq!(info["up_to_date"], true);
    // The description, without the template's note.
    assert_eq!(info["body"], "Fixes **it**.");
    assert_eq!(
        info["reviews"],
        serde_json::json!([{"author": "ann", "state": "changes_requested", "outdated": false}])
    );

    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, _) = setup(&fixture, "0000000000000000000000000000000000000000");
    let path = format!(
        "/api/github/pull-request-review-info?{}&number=7",
        repo_query(fixture.root())
    );
    assert_eq!(server.get(&path).json()["up_to_date"], false);
}

#[test]
fn an_approval_covers_the_downloaded_commit() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, log) = setup(&fixture, &head(&fixture));
    let path = format!(
        "/api/github/review-pull-request?{}",
        repo_query(fixture.root())
    );

    let done = server
        .post(&path, r#"{"number":7,"verdict":"approve"}"#)
        .json();
    assert_eq!(done["message"], "Approved #7.");
    let calls = calls(&log);
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert!(
        call.contains(&"repos/owner/repo/pulls/7/reviews".to_string()),
        "{call:?}"
    );
    assert!(call.contains(&"event=APPROVE".to_string()), "{call:?}");
    assert!(
        call.contains(&format!("commit_id={}", head(&fixture))),
        "{call:?}"
    );
    assert!(!call.iter().any(|a| a.starts_with("body=")), "{call:?}");
}

#[test]
fn asking_for_changes_sends_the_comment_as_it_is() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, log) = setup(&fixture, &head(&fixture));
    let path = format!(
        "/api/github/review-pull-request?{}",
        repo_query(fixture.root())
    );

    let done = server
        .post(
            &path,
            r#"{"number":7,"verdict":"request_changes","body":"-f evil=1 @/etc/passwd"}"#,
        )
        .json();
    assert_eq!(done["message"], "Requested changes on #7.");
    let call = &calls(&log)[0];
    assert!(
        call.contains(&"event=REQUEST_CHANGES".to_string()),
        "{call:?}"
    );
    assert!(
        call.contains(&"body=-f evil=1 @/etc/passwd".to_string()),
        "{call:?}"
    );
}

#[test]
fn asking_for_changes_needs_a_comment() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, log) = setup(&fixture, &head(&fixture));
    let path = format!(
        "/api/github/review-pull-request?{}",
        repo_query(fixture.root())
    );

    for verdict in ["request_changes", "comment"] {
        let body = format!(r#"{{"number":7,"verdict":"{verdict}","body":"  "}}"#);
        let response = server.post(&path, &body);
        assert_eq!(response.status, 409, "{}", response.body);
    }
    assert!(calls(&log).is_empty());
}

#[test]
fn a_pull_request_must_be_downloaded_before_a_review() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, log) = setup(&fixture, &head(&fixture));
    let path = format!(
        "/api/github/review-pull-request?{}",
        repo_query(fixture.root())
    );

    let response = server.post(&path, r#"{"number":8,"verdict":"approve"}"#);
    assert_eq!(response.status, 409);
    assert!(
        response.body.contains("not downloaded"),
        "{}",
        response.body
    );
    assert!(calls(&log).is_empty());
}

#[test]
fn refreshing_a_pull_request_with_nothing_new_changes_nothing() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let root = fixture.root();
    let remote = fixture.home.path().join("remote.git");
    git(
        root,
        &["clone", "--quiet", "--bare", ".", &remote.to_string_lossy()],
    );
    git(&remote, &["update-ref", "refs/pull/7/head", "HEAD"]);
    git(
        root,
        &["remote", "add", "origin", &remote.to_string_lossy()],
    );
    git(root, &["update-ref", "refs/kopling/pr/7", "HEAD"]);
    let server = fixture.serve(&[]);

    let path = format!(
        "/api/github/refresh-pull-request?{}",
        repo_query(fixture.root())
    );
    assert!(server.post(&path, r#"{"number":7}"#).json().is_null());
}

#[test]
fn a_line_comment_goes_on_the_downloaded_commit() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, log) = setup(&fixture, &head(&fixture));
    let path = format!("/api/github/comment-on-line?{}", repo_query(fixture.root()));

    let empty = server.post(
        &path,
        r#"{"number":7,"comment":{"path":"a.txt","line":1,"side":"old","body":" "}}"#,
    );
    assert_eq!(empty.status, 409, "{}", empty.body);
    assert!(calls(&log).is_empty());

    let posted = server
        .post(
            &path,
            r#"{"number":7,"comment":{"path":"a.txt","line":1,"side":"old","body":" Why? "}}"#,
        )
        .json();
    assert_eq!(posted["id"], 8);
    assert_eq!(posted["side"], "old");
    let call = &calls(&log)[0];
    assert!(
        call.contains(&"repos/owner/repo/pulls/7/comments".to_string()),
        "{call:?}"
    );
    assert_eq!(
        input(&fixture),
        serde_json::json!({
            "path": "a.txt",
            "line": 1,
            "side": "LEFT",
            "body": "Why?",
            "commit_id": head(&fixture),
        })
    );
}

#[test]
fn an_answer_goes_to_the_thread() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, log) = setup(&fixture, &head(&fixture));
    let path = format!(
        "/api/github/reply-to-comment?{}",
        repo_query(fixture.root())
    );

    let empty = server.post(&path, r#"{"number":7,"to":1,"body":" "}"#);
    assert_eq!(empty.status, 409, "{}", empty.body);
    assert!(calls(&log).is_empty());

    let posted = server
        .post(&path, r#"{"number":7,"to":1,"body":" Yes. "}"#)
        .json();
    assert_eq!(posted["id"], 9);
    assert_eq!(posted["reply_to"], 1);
    assert_eq!(posted["author"], "me");
    let call = &calls(&log)[0];
    assert!(
        call.contains(&"repos/owner/repo/pulls/7/comments/1/replies".to_string()),
        "{call:?}"
    );
    assert_eq!(input(&fixture), serde_json::json!({ "body": "Yes." }));
}
