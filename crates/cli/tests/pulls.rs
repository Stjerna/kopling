//! A repo's pull requests: the list in the range picker, and opening one
//! from the home screen, which knows its number but not its base. With a
//! fake `gh`, and a folder that git fetches from in place of github.com.

#![allow(clippy::unwrap_used)] // Tests may unwrap.
#![cfg(feature = "github")]

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use common::{Fixture, Server, commit_all, encode, git, write};

const GH: &str = r#"#!/bin/sh
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "api graphql --hostname github.com "*"pullRequests(states: OPEN"*" -f owner=owner -f name=repo -F limit=100")
    echo '{"data":{"repository":{"pullRequests":{"nodes":[
      {"number":7,"title":"Fix it","author":{"login":"ann"},"headRefName":"fix","baseRefName":"main","isDraft":false,"url":"https://github.com/owner/repo/pull/7","updatedAt":"2026-10-24T09:30:00Z",
       "headRefOid":"new","latestOpinionatedReviews":{"nodes":[{"state":"APPROVED","author":{"login":"bob"},"commit":{"oid":"old"}}]}},
      {"number":8,"title":"Try this","author":null,"headRefName":"try","baseRefName":"main","isDraft":true,"url":"https://github.com/owner/repo/pull/8","updatedAt":"2026-10-23T09:30:00Z",
       "headRefOid":"x","latestOpinionatedReviews":{"nodes":[]}}]}}}}' ;;
  "pr view 7 --repo github.com/owner/repo --json baseRefName --jq .baseRefName") echo main ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

/// The fixture on `github.com/owner/repo`, with a fake `gh`. Git fetches
/// that remote from `remote.git` in the home folder, through
/// `url.<folder>.insteadOf`, given to git alone: kopling still sees
/// github.com.
fn serve(fixture: &Fixture) -> Server {
    serve_with(fixture, &["--no-lsp"])
}

fn serve_with(fixture: &Fixture, args: &[&str]) -> Server {
    git(
        fixture.root(),
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    let bin = fixture.home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    fs::write(&gh, GH).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = OsString::from(&bin);
    path.push(":/usr/bin:/bin");
    let remote = fixture.home.path().join("remote.git");
    let key = OsString::from(format!("url.{}.insteadOf", remote.display()));
    fixture.serve_lsp(
        args,
        &[
            ("PATH", &path),
            ("GIT_CONFIG_COUNT", "1".as_ref()),
            ("GIT_CONFIG_KEY_0", &key),
            (
                "GIT_CONFIG_VALUE_0",
                "git@github.com:owner/repo.git".as_ref(),
            ),
        ],
    )
}

fn repo_query(root: &Path) -> String {
    format!("repo={}", encode(&root.to_string_lossy()))
}

#[test]
fn lists_the_open_pull_requests_with_their_reviews() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = serve(&fixture);
    let path = format!("/api/host/change-requests?{}", repo_query(fixture.root()));
    let prs = server.get(&path).json();
    assert_eq!(
        prs,
        serde_json::json!([
            {
                "number": 7, "title": "Fix it", "author": "ann", "head": "fix", "base": "main",
                "draft": false, "url": "https://github.com/owner/repo/pull/7",
                "updated_at": "2026-10-24T09:30:00Z",
                "reviews": [{"author": "bob", "state": "approved", "outdated": true}],
                "checks": "none",
            },
            {
                "number": 8, "title": "Try this", "author": "", "head": "try", "base": "main",
                "draft": true, "url": "https://github.com/owner/repo/pull/8",
                "updated_at": "2026-10-23T09:30:00Z", "reviews": [], "checks": "none",
            },
        ])
    );
}

/// The home screen's list has no base branch, so it is asked from GitHub.
#[test]
fn opens_a_pull_request_without_its_base() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    // Pull request #7 adds b.txt. Main moves on after it split off.
    git(fixture.root(), &["checkout", "-q", "-b", "fix"]);
    write(fixture.root(), "b.txt", "pr\n");
    commit_all(&fixture.repo, "add b");
    git(fixture.root(), &["checkout", "-q", "main"]);
    write(fixture.root(), "c.txt", "later\n");
    commit_all(&fixture.repo, "add c");
    let remote = fixture.home.path().join("remote.git");
    git(
        fixture.home.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &fixture.root().to_string_lossy(),
            "remote.git",
        ],
    );
    git(
        &remote,
        &["update-ref", "refs/pull/7/head", "refs/heads/fix"],
    );
    git(&remote, &["branch", "-D", "fix"]);
    git(fixture.root(), &["branch", "-D", "fix"]);

    let server = serve(&fixture);
    let path = format!("/api/host/open?{}", repo_query(fixture.root()));
    let range = server.post(&path, r#"{"number":7}"#).json();
    assert_eq!(range["kind"], "refs");
    assert_eq!(range["to"], "refs/kopling/pr/7");

    // Only the pull request's file: c.txt came later on main.
    let from = range["from"].as_str().unwrap();
    let out = Command::new("git")
        .args(["diff", "--name-only", from, "refs/kopling/pr/7"])
        .current_dir(fixture.root())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "b.txt\n");
}

/// A second pull request of one repo on one canvas opens from a worktree
/// of its own, checked out on it. Opening it again uses the same folder.
#[test]
fn checks_a_pull_request_out_in_a_worktree() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    git(fixture.root(), &["checkout", "-q", "-b", "fix"]);
    write(fixture.root(), "b.txt", "pr\n");
    commit_all(&fixture.repo, "add b");
    git(fixture.root(), &["checkout", "-q", "main"]);
    git(
        fixture.home.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &fixture.root().to_string_lossy(),
            "remote.git",
        ],
    );
    let remote = fixture.home.path().join("remote.git");
    git(
        &remote,
        &["update-ref", "refs/pull/7/head", "refs/heads/fix"],
    );
    git(fixture.root(), &["branch", "-D", "fix"]);

    let server = serve(&fixture);
    let path = format!("/api/host/worktree?{}", repo_query(fixture.root()));
    let got = server.post(&path, r#"{"number":7}"#).json();
    let folder = fixture
        .home
        .path()
        .join("data/kopling/pr-worktrees/github.com/owner/repo-pr-7");
    assert_eq!(got["path"], folder.to_string_lossy().as_ref());
    assert_eq!(got["range"]["to"], "refs/kopling/pr/7");
    // The pull request's files are there; the repo's own checkout is
    // still on main.
    assert_eq!(fs::read_to_string(folder.join("b.txt")).unwrap(), "pr\n");
    assert!(!fixture.root().join("b.txt").exists());

    let again = server.post(&path, r#"{"number":7}"#).json();
    assert_eq!(again["path"], got["path"]);

    // The canvas opens the worktree like any repo.
    let info = server.get(&format!("/api/repo?{}", repo_query(&folder)));
    assert_eq!(info.status, 200, "{}", info.body);

    // Settings lists it, and removes it: with changes made in it, only
    // when asked to.
    let listed = server.get("/api/host/worktrees").json();
    assert_eq!(listed[0]["repo"], "owner/repo");
    assert_eq!(listed[0]["number"], 7);
    assert_eq!(listed[0]["dirty"], false);
    write(&folder, "b.txt", "edited\n");
    assert_eq!(server.get("/api/host/worktrees").json()[0]["dirty"], true);
    let remove = |force: bool| {
        let body = serde_json::json!({ "path": folder, "force": force }).to_string();
        server.post("/api/host/worktrees/remove", &body)
    };
    assert_eq!(remove(false).status, 409);
    assert!(folder.exists());
    assert_eq!(remove(true).status, 200);
    assert!(!folder.exists());
    assert_eq!(
        server.get("/api/host/worktrees").json(),
        serde_json::json!([])
    );

    // Only kopling's own worktrees: not any folder.
    let body = serde_json::json!({ "path": fixture.root() }).to_string();
    assert_eq!(server.post("/api/host/worktrees/remove", &body).status, 409);
    assert!(fixture.root().exists());
}

/// A pull request's code comes from someone else, and a language server
/// can run it: kopling starts a project's own `tsc`, and rust-analyzer
/// runs build scripts. So none starts in its worktree until you say so.
#[test]
fn a_pull_requests_code_never_runs_until_you_turn_servers_on() {
    let fixture = Fixture::with(&[("a.ts", "export const a = 1;\n")]);
    let ran = fixture.home.path().join("ran");
    git(fixture.root(), &["checkout", "-q", "-b", "fix"]);
    write(fixture.root(), "a.ts", "export const a = 2;\n");
    let tsc = "node_modules/.bin/tsc";
    fs::create_dir_all(fixture.root().join("node_modules/.bin")).unwrap();
    write(
        fixture.root(),
        tsc,
        &format!("#!/bin/sh\ntouch '{}'\n", ran.display()),
    );
    fs::set_permissions(fixture.root().join(tsc), fs::Permissions::from_mode(0o755)).unwrap();
    git(fixture.root(), &["add", "-A", "-f"]);
    git(fixture.root(), &["commit", "-q", "-m", "its own tsc"]);
    git(fixture.root(), &["checkout", "-q", "main"]);
    git(
        fixture.home.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &fixture.root().to_string_lossy(),
            "remote.git",
        ],
    );
    let remote = fixture.home.path().join("remote.git");
    git(
        &remote,
        &["update-ref", "refs/pull/7/head", "refs/heads/fix"],
    );
    git(fixture.root(), &["branch", "-D", "fix"]);

    let server = serve_with(&fixture, &["--lsp-timeout", "5"]);
    let path = format!("/api/host/worktree?{}", repo_query(fixture.root()));
    let got = server.post(&path, r#"{"number":7}"#).json();
    let folder = Path::new(got["path"].as_str().unwrap()).to_path_buf();
    let graph = format!(
        "/api/graph?{}&precise=true&kind=refs&from={}&to={}",
        repo_query(&folder),
        got["range"]["from"].as_str().unwrap(),
        encode(got["range"]["to"].as_str().unwrap()),
    );

    let checked = server.get(&graph).json();
    assert!(
        !ran.exists(),
        "the pull request's tsc ran: {}",
        checked["lsp"]
    );
    assert_eq!(checked["lsp"][0]["state"], "untrusted");
    // The CLI doesn't run it either, nor the MCP tool, which does the same.
    let from = got["range"]["from"].as_str().unwrap();
    let to = got["range"]["to"].as_str().unwrap();
    let root = folder.to_string_lossy();
    let out = fixture.run(&["findings", "--repo", &root, "--from", from, "--to", to]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("is off in a pull request's worktree"),
        "{said}"
    );
    assert!(!ran.exists());

    // Turned on, it is asked like any project's own.
    let trust = format!("/api/lsp/trust?{}", repo_query(&folder));
    assert_eq!(server.post(&trust, "{}").status, 200);
    let checked = server.get(&graph).json();
    assert!(ran.exists());
    assert_ne!(checked["lsp"][0]["state"], "untrusted");

    // The same commits again: still on.
    server.post(&path, r#"{"number":7}"#).json();
    let checked = server.get(&graph).json();
    assert_ne!(checked["lsp"][0]["state"], "untrusted");

    // Newer ones are new code: off until you say so again.
    let more = fixture.home.path().join("more");
    let from = remote.to_string_lossy();
    git(
        fixture.home.path(),
        &["clone", "-q", "-b", "fix", &from, "more"],
    );
    write(&more, "a.ts", "export const a = 3;\n");
    git(&more, &["commit", "-q", "-a", "-m", "more"]);
    git(&more, &["push", "-q", "origin", "HEAD:refs/pull/7/head"]);
    fs::remove_file(&ran).unwrap();
    server.post(&path, r#"{"number":7}"#).json();
    let text = fs::read_to_string(folder.join("a.ts")).unwrap();
    assert_eq!(text, "export const a = 3;\n", "on its newest commit");
    let checked = server.get(&graph).json();
    assert_eq!(checked["lsp"][0]["state"], "untrusted");
    assert!(!ran.exists());

    // Removed and opened again, it is a new folder: off too.
    assert_eq!(server.post(&trust, "{}").status, 200);
    let remove = serde_json::json!({ "path": folder }).to_string();
    let removed = server.post("/api/host/worktrees/remove", &remove);
    assert_eq!(removed.status, 200, "{}", removed.body);
    server.post(&path, r#"{"number":7}"#).json();
    let checked = server.get(&graph).json();
    assert_eq!(checked["lsp"][0]["state"], "untrusted");
    assert!(!ran.exists());
}
