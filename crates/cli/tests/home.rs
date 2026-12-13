//! The home screen's GitHub lists and cloning, with a fake `gh` logged in
//! to one GitHub Enterprise host.

#![allow(clippy::unwrap_used)] // Tests may unwrap.
#![cfg(feature = "github")]

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use common::{Fixture, Server, encode, git};

const GH: &str = r#"#!/bin/sh
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "auth status --json hosts")
    echo '{"hosts":{"ghe.example.com":[{"state":"success","active":true,"host":"ghe.example.com","login":"me"}]}}' ;;
  "api --hostname ghe.example.com user/repos?"*)
    echo '[{"full_name":"me/app","description":"The app","private":true,"fork":false,"pushed_at":"2026-10-24T09:30:00Z","html_url":"https://ghe.example.com/me/app"},
           {"full_name":"me/other","description":null,"private":false,"fork":false,"pushed_at":null,"html_url":"https://ghe.example.com/me/other"}]' ;;
  "api graphql --hostname ghe.example.com "*"q=is:pr is:open review-requested:@me "*)
    echo '{"data":{"search":{"nodes":[{"number":7,"title":"Fix it","author":{"login":"ann"},"repository":{"nameWithOwner":"me/app"},"isDraft":false,"url":"https://ghe.example.com/me/app/pull/7","updatedAt":"2026-10-24T09:30:00Z",
           "headRefOid":"new","latestOpinionatedReviews":{"nodes":[{"state":"APPROVED","author":{"login":"bob"},"commit":{"oid":"old"}}]}}]}}}' ;;
  "api graphql --hostname ghe.example.com "*"q=is:pr is:open user-review-requested:@me draft:false author:ann -author:app/dependabot sort:updated-desc "*)
    echo '{"data":{"search":{"nodes":[{"number":9,"title":"Only for you","author":{"login":"ann"},"repository":{"nameWithOwner":"me/app"},"isDraft":false,"url":"https://ghe.example.com/me/app/pull/9","createdAt":"2026-10-20T08:00:00Z","updatedAt":"2026-10-24T09:30:00Z",
           "headRefOid":"new","latestOpinionatedReviews":{"nodes":[]}}]}}}' ;;
  "api graphql --hostname ghe.example.com "*"q=is:pr is:open user-review-requested:@me draft:false sort:updated-desc "*)
    echo '{"data":{"search":{"nodes":[{"number":9,"title":"Only for you","author":{"login":"ann","__typename":"User"},"repository":{"nameWithOwner":"me/app"},"isDraft":false,"url":"https://ghe.example.com/me/app/pull/9","updatedAt":"2026-10-24T09:30:00Z","headRefOid":"new","latestOpinionatedReviews":{"nodes":[]}},
           {"number":10,"title":"Bump","author":{"login":"dependabot","__typename":"Bot"},"repository":{"nameWithOwner":"me/app"},"isDraft":false,"url":"https://ghe.example.com/me/app/pull/10","updatedAt":"2026-10-24T09:30:00Z","headRefOid":"new","latestOpinionatedReviews":{"nodes":[]}}]}}}' ;;
  "api graphql --hostname ghe.example.com "*"q=is:pr is:open author:@me "*) echo '{"data":{"search":{"nodes":[]}}}' ;;
  "repo clone ghe.example.com/me/other "*)
    mkdir -p "$4" && cd "$4" && git init -q && git remote add origin https://ghe.example.com/me/other.git ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

fn serve(fixture: &Fixture) -> Server {
    let bin = fixture.home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    fs::write(&gh, GH).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = OsString::from(&bin);
    path.push(":/usr/bin:/bin");
    fixture.serve_with_env(&[], &[("PATH", &path)])
}

/// The fixture repo, on `me/app` and opened once, so home knows its copy.
fn app(fixture: &Fixture, server: &Server) -> PathBuf {
    git(
        fixture.root(),
        &[
            "remote",
            "add",
            "origin",
            "https://ghe.example.com/me/app.git",
        ],
    );
    let root = fixture.root().canonicalize().unwrap();
    let path = format!("/api/repo?repo={}", encode(&root.to_string_lossy()));
    assert_eq!(server.get(&path).status, 200);
    root
}

#[test]
fn lists_repos_with_their_copies_here() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = serve(&fixture);
    let root = app(&fixture, &server);

    let repos = server.get("/api/github/home/repos").json();
    assert_eq!(repos[0]["repo"], "me/app");
    assert_eq!(repos[0]["host"], "ghe.example.com");
    assert_eq!(repos[0]["local"], root.to_string_lossy().as_ref());
    assert_eq!(repos[1]["repo"], "me/other");
    assert_eq!(repos[1]["local"], serde_json::Value::Null);
}

#[test]
fn lists_pull_requests_in_two_groups() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = serve(&fixture);
    let root = app(&fixture, &server);

    let prs = server.get("/api/github/home/pull-requests").json();
    let waiting = prs["review_requested"].as_array().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["number"], 7);
    assert_eq!(waiting[0]["local"], root.to_string_lossy().as_ref());
    assert_eq!(
        waiting[0]["reviews"],
        serde_json::json!([{"author": "bob", "state": "approved", "outdated": true}])
    );
    assert_eq!(prs["authored"], serde_json::json!([]));
    assert_eq!(
        prs["authors"],
        serde_json::json!([{"login": "ann", "count": 1}])
    );
}

#[test]
fn filters_are_saved_and_narrow_the_review_search() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = serve(&fixture);
    assert_eq!(
        server.get("/api/github/home/filters").json(),
        serde_json::json!({"direct_only": false, "hide_drafts": false, "authors": [], "hide_authors": []})
    );

    let filters = serde_json::json!({
        "direct_only": true,
        "hide_drafts": true,
        "authors": ["ann"],
        "hide_authors": ["app/dependabot"],
    });
    let saved = server
        .post("/api/github/home/filters", &filters.to_string())
        .json();
    assert_eq!(saved, filters);
    assert_eq!(server.get("/api/github/home/filters").json(), filters);

    // The fake `gh` answers this search only with every filter in it.
    let prs = server.get("/api/github/home/pull-requests").json();
    let waiting = prs["review_requested"].as_array().unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["number"], 9);
    assert_eq!(waiting[0]["created_at"], "2026-10-20T08:00:00Z");
    // Everyone to pick from, the hidden bot too: from the search
    // without the author filters.
    assert_eq!(
        prs["authors"],
        serde_json::json!([{"login": "ann", "count": 1}, {"login": "app/dependabot", "count": 1}])
    );
}

#[test]
fn filters_refuse_what_is_not_a_login() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = serve(&fixture);
    let bad = serde_json::json!({"hide_authors": ["ann is:closed"]});
    let response = server.post("/api/github/home/filters", &bad.to_string());
    assert_eq!(response.status, 400);
    assert!(
        response.body.contains("not a GitHub login"),
        "{}",
        response.body
    );
    assert_eq!(
        server.get("/api/github/home/filters").json()["hide_authors"],
        serde_json::json!([])
    );
}

#[test]
fn cloning_remembers_the_folder_and_the_copy() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = serve(&fixture);
    let code = fixture.home.path().join("code");

    let body = serde_json::json!({
        "host": "ghe.example.com",
        "repo": "me/other",
        "into": code,
    });
    let path = server
        .post("/api/github/home/clone", &body.to_string())
        .json();
    let cloned = code.join("other");
    assert_eq!(path, cloned.to_string_lossy().as_ref());
    assert!(cloned.join(".git").exists());

    let dir = server.get("/api/github/home/clone-dir").json();
    assert_eq!(dir["path"], code.to_string_lossy().as_ref());
    let repos = server.get("/api/github/home/repos").json();
    assert_eq!(repos[1]["local"], cloned.to_string_lossy().as_ref());

    // Not twice into the same folder.
    let again = server.post("/api/github/home/clone", &body.to_string());
    assert_eq!(again.status, 502);
    assert!(again.body.contains("is there already"), "{}", again.body);
}

#[test]
fn clone_refuses_names_gh_could_misread() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = serve(&fixture);
    let body = serde_json::json!({
        "host": "ghe.example.com",
        "repo": "--help/x",
        "into": fixture.home.path().join("code"),
    });
    let response = server.post("/api/github/home/clone", &body.to_string());
    assert_eq!(response.status, 502);
    assert!(
        response.body.contains("not a repo name"),
        "{}",
        response.body
    );
}
