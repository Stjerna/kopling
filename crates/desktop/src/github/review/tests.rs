//! Opening and reviewing a pull request in a window with no screen, on a
//! real server with a `gh` that isn't: it writes down what it was asked,
//! and answers as GitHub would. See `testing`. Only with the `shot`
//! feature.

use std::path::PathBuf;
// GPUI has a `test` of its own, which the module's names bring.
use std::prelude::rust_2024::test;

use super::*;
use crate::testing::{Setup, TestServer, Window, commit_all, git, git_out, repo, write};
use crate::widgets::spot_at;

/// `AUTHOR`, `HEAD`, `LOG` and `REVIEW` are filled in by [`start`].
const GH: &str = r#"#!/bin/sh
for arg in "$@"; do printf '%s\n' "$arg" >> 'LOG'; done
echo --- >> 'LOG'
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "auth status "*) echo '{"hosts":{"github.com":[{"state":"success","active":true,"login":"me"}]}}' ;;
  *"pullRequests(states: OPEN"*)
    echo '{"data":{"repository":{"pullRequests":{"nodes":[
      {"number":7,"title":"Add a greeting","author":{"login":"AUTHOR"},"headRefName":"fix","baseRefName":"main","isDraft":false,"url":"https://github.com/owner/repo/pull/7","updatedAt":"2026-10-24T09:30:00Z","headRefOid":"HEAD","latestOpinionatedReviews":{"nodes":[]}},
      {"number":8,"title":"Something else","author":{"login":"ann"},"headRefName":"try","baseRefName":"main","isDraft":true,"url":"https://github.com/owner/repo/pull/8","updatedAt":"2026-10-23T09:30:00Z","headRefOid":"x","latestOpinionatedReviews":{"nodes":[]}}]}}}}' ;;
  *reviewThreads*) echo '{"id":1,"resolved":false,"mine":[]}' ;;
  "api graphql "*"viewer { login }"*)
    echo '{"data":{"viewer":{"login":"me"},"repository":{"pullRequest":{"number":7,"title":"Add a greeting","url":"https://github.com/owner/repo/pull/7","body":"Says hello.","author":{"login":"AUTHOR"},"state":"OPEN","isDraft":false,"headRefOid":"HEAD","headRefName":"fix","baseRefName":"main","latestOpinionatedReviews":{"nodes":[]}}}}}' ;;
  "pr view 7 "*) echo main ;;
  *"pulls/7/reviews"*) REVIEW ;;
  *"pulls/7/comments?per_page=100"*)
    echo '{"id":1,"in_reply_to_id":null,"path":"hello.txt","line":1,"side":"RIGHT","body":"Why hello?","user":{"login":"ann"},"created_at":"2026-10-27T10:00:00Z","html_url":"https://github.com/owner/repo/pull/7#discussion_r1"}' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

/// The app on a repo whose pull request #7 adds `hello.txt`.
struct App7 {
    win: Window,
    log: PathBuf,
    /// The pull request's commit.
    head: String,
    _server: TestServer,
    _dirs: [tempfile::TempDir; 2],
}

/// `author` wrote the pull request; `me` is logged in. `review` is what
/// `gh` runs when a review is sent.
fn start(author: &str, review: &str) -> App7 {
    let dir = repo(&[("a.txt", "one\n")], &[]);
    let d = dir.path();
    git(d, &["checkout", "-q", "-b", "fix"]);
    write(d, "hello.txt", "hello\n");
    commit_all(d, "Say hello");
    let head = git_out(d, &["rev-parse", "HEAD"]);
    git(d, &["checkout", "-q", "main"]);
    // What git fetches from, in place of github.com.
    let away = tempfile::tempdir().expect("a temp folder");
    let remote = away.path().join("remote.git");
    let there = remote.to_string_lossy().into_owned();
    git(d, &["clone", "-q", "--bare", ".", &there]);
    git(
        &remote,
        &["update-ref", "refs/pull/7/head", "refs/heads/fix"],
    );
    git(&remote, &["branch", "-q", "-D", "fix"]);
    git(d, &["branch", "-q", "-D", "fix"]);
    let url = "git@github.com:owner/repo.git";
    git(d, &["remote", "add", "origin", url]);

    let log = away.path().join("gh.log");
    let gh = GH
        .replace("LOG", &log.to_string_lossy())
        .replace("AUTHOR", author)
        .replace("HEAD", &head)
        .replace("REVIEW", review);
    let env = [
        ("GIT_CONFIG_COUNT", "1".to_string()),
        ("GIT_CONFIG_KEY_0", format!("url.{there}.insteadOf")),
        ("GIT_CONFIG_VALUE_0", url.to_string()),
    ];
    let server = TestServer::with(Setup {
        gh: Some(gh),
        env: env.map(|(k, v)| (k.to_string(), v)).into(),
        ..Setup::seen()
    });
    let mut win = Window::open(&server.server, d);
    win.click("range");
    // The tab is there once `gh` said who is logged in.
    win.until("the Pull requests tab", |_| {
        spot_at("pull-requests").is_some()
    });
    win.click("pull-requests");
    win.until("the list", |_| spot_at("drawer-pr:7").is_some());
    App7 {
        win,
        log,
        head,
        _server: server,
        _dirs: [dir, away],
    }
}

impl App7 {
    /// The calls that sent a review, each as its arguments.
    fn reviews(&self) -> Vec<Vec<String>> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .split("---\n")
            .map(|call| call.lines().map(String::from).collect::<Vec<_>>())
            .filter(|call| call.iter().any(|a| a.ends_with("/pulls/7/reviews")))
            .collect()
    }

    /// Opens the pull request from the list, and its review.
    fn review(&mut self) {
        self.win.click("drawer-pr:7");
        self.win.until_files(&["hello.txt"]);
        self.win
            .until("the Review button", |_| spot_at("review").is_some());
        self.win.click("review");
        self.win
            .until("GitHub answers", |_| spot_at("review-approve").is_some());
    }

    fn dialog(&mut self) -> Option<Entity<ReviewDialog>> {
        let model = self.win.model();
        self.win.read(|cx| {
            let m = model.read(cx);
            let shows = m.dialog == Some(Dialog::Review);
            m.github_review.dialog.clone().filter(|_| shows)
        })
    }
}

#[test]
fn a_pull_request_opens_and_gets_a_review() {
    let mut app = start("ann", "echo '{}'");
    app.win.shot("pulls-tab");
    app.review();
    app.win.shot("review-dialog");
    assert!(app.dialog().is_some());
    // Asking for changes needs words.
    app.win.click("review-changes");
    assert!(app.reviews().is_empty());
    app.win.type_text("Say it louder");
    app.win.click("review-changes");
    let note = app.win.until_note("Requested changes on #7.");
    assert!(!note.error);
    assert!(app.dialog().is_none());
    let sent = app.reviews();
    assert_eq!(sent.len(), 1, "{sent:?}");
    for want in [
        "event=REQUEST_CHANGES".to_string(),
        "body=Say it louder".to_string(),
        // Only what was downloaded, and so seen.
        format!("commit_id={}", app.head),
    ] {
        assert!(sent[0].contains(&want), "no {want} in {sent:?}");
    }
}

#[test]
fn an_approval_needs_no_words() {
    let mut app = start("ann", "echo '{}'");
    app.review();
    app.win.click("review-approve");
    app.win.until_note("Approved #7.");
    let sent = app.reviews();
    assert!(sent[0].contains(&"event=APPROVE".to_string()), "{sent:?}");
    assert!(!sent[0].iter().any(|a| a.starts_with("body=")), "{sent:?}");
}

#[test]
fn your_own_pull_request_only_takes_a_comment() {
    let mut app = start("me", "echo '{}'");
    app.review();
    app.win.type_text("A note");
    app.win.click("review-approve");
    app.win.click("review-changes");
    app.win.settle(100);
    assert!(app.reviews().is_empty());
    assert!(app.dialog().is_some());
    app.win.click("review-comment");
    app.win.until_note("Commented on #7.");
    assert!(app.reviews()[0].contains(&"event=COMMENT".to_string()));
}

#[test]
fn a_review_that_fails_keeps_your_words() {
    let mut app = start("ann", "echo 'GitHub is down' >&2; exit 1");
    app.review();
    app.win.type_text("Nice work");
    app.win.click("review-comment");
    let dialog = app.dialog().expect("the dialog");
    app.win.until("the error shows", |w| {
        w.read(|cx| dialog.read(cx).error.is_some())
    });
    let (why, body) = app.win.read(|cx| {
        let d = dialog.read(cx);
        (
            d.error.clone().unwrap_or_default(),
            d.body.read(cx).value().to_string(),
        )
    });
    assert!(why.contains("GitHub is down"), "{why}");
    assert_eq!(body, "Nice work");
    assert!(app.dialog().is_some());
}

#[test]
fn the_list_filters_and_enter_opens_the_only_one() {
    let mut app = start("ann", "echo '{}'");
    // The filter has the keys.
    app.win.type_text("greeting");
    app.win.key("enter");
    app.win.until_files(&["hello.txt"]);
}

#[test]
fn line_comments_come_from_github() {
    let mut app = start("ann", "echo '{}'");
    app.win.click("drawer-pr:7");
    app.win.until_files(&["hello.txt"]);
    let model = app.win.model();
    app.win.until("the comments load", |w| {
        w.read(|cx| model.read(cx).github_review.counts == (1, 1))
    });
    let threads = app.win.read(|cx| {
        let m = model.read(cx);
        let repo = m.repo().path.clone();
        m.github_threads(&repo, "hello.txt", "")
    });
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].root().body, "Why hello?");
    assert!(!threads[0].resolved());
}
