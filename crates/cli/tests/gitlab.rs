//! GitLab end to end, with a fake `glab`: logins, a repo's merge requests
//! through `/api/host` (list, open, refresh, review, line comments,
//! answers, resolving, emoji, worktrees), and the home screen's lists and
//! cloning through `/api/gitlab`. Git fetches the project from a folder
//! in place of gitlab.com.
//!
//! The project is `group/sub/app`, in a nested group, to cover the paths
//! GitLab has and GitHub doesn't.

#![allow(clippy::unwrap_used)] // Tests may unwrap.
#![cfg(feature = "gitlab")]

mod common;

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use common::{Fixture, Server, commit_all, encode, git, write};
use serde_json::{Value, json};

/// The fake `glab`. `{head}`, `{base}` and `{start}` are merge request
/// !7's commits. Each request body is saved to `$HOME/body.json`, and
/// each call is logged in `$HOME/calls.log`. Files in `$HOME` change
/// what it says: `awarded` (the user gave 👍), `stale` (new commits
/// came, so approving fails), `authorized` (the login was done),
/// `logged-out`.
const GLAB: &str = r#"#!/bin/sh
echo "$*" >> "$HOME/calls.log"
MR=projects/group%2Fsub%2Fapp/merge_requests
case "$*" in
  --version) echo "glab 1.138.0" ;;
  "auth status --all --output json")
    if [ -e "$HOME/logged-out" ]; then
      echo '{"hosts":[{"host":"gitlab.com","state":"error","error":"401 Unauthorized"}]}'; exit 1
    fi
    echo '{"hosts":[{"host":"gitlab.com","state":"success","user":"me"}]}' ;;
  "auth login --hostname "*" --device --git-protocol https")
    echo "- Signing into $4"
    echo "First copy your one-time code: PNSJMU1P"
    echo "Then open this URL on any device to authorize: https://$4/oauth/device"
    while [ ! -e "$HOME/authorized" ]; do sleep 0.1; done ;;
  "api graphql --hostname gitlab.com -f query="*"mergeRequests(state: opened"*" -f path=group/sub/app")
    echo '{"data":{"project":{"mergeRequests":{"nodes":[
      {"iid":"7","title":"Fix it","draft":false,"webUrl":"https://gitlab.com/group/sub/app/-/merge_requests/7","sourceBranch":"fix","targetBranch":"main","createdAt":"2026-12-01T09:00:00Z","updatedAt":"2026-12-01T10:00:00Z","author":{"username":"ann","bot":false},"headPipeline":{"status":"FAILED"},"approvedBy":{"nodes":[{"username":"bo"}]},"project":{"fullPath":"group/sub/app"}},
      {"iid":8,"title":"Try","draft":true,"webUrl":"https://gitlab.com/group/sub/app/-/merge_requests/8","sourceBranch":"try","targetBranch":"main","updatedAt":"2026-11-30T10:00:00Z","author":null,"headPipeline":null,"approvedBy":{"nodes":[]}}
    ]}}}}' ;;
  "api graphql --hostname gitlab.com -f query="*"reviewRequestedMergeRequests"*)
    echo '{"data":{"currentUser":{
      "reviewRequestedMergeRequests":{"nodes":[
        {"iid":"7","title":"Fix it","draft":false,"webUrl":"https://gitlab.com/group/sub/app/-/merge_requests/7","sourceBranch":"fix","createdAt":"2026-12-01T09:00:00Z","updatedAt":"2026-12-01T10:00:00Z","author":{"username":"ann","bot":false},"headPipeline":{"status":"RUNNING"},"approvedBy":{"nodes":[]},"project":{"fullPath":"group/sub/app"}},
        {"iid":"8","title":"Try","draft":true,"webUrl":"https://gitlab.com/group/sub/app/-/merge_requests/8","sourceBranch":"try","createdAt":"c","updatedAt":"2026-12-02T10:00:00Z","author":{"username":"ann","bot":false},"headPipeline":null,"approvedBy":{"nodes":[]},"project":{"fullPath":"group/sub/app"}},
        {"iid":"2","title":"Bump","draft":false,"webUrl":"https://gitlab.com/group/other/-/merge_requests/2","sourceBranch":"bump","createdAt":"c","updatedAt":"2026-12-03T10:00:00Z","author":{"username":"renovate","bot":true},"headPipeline":{"status":"SUCCESS"},"approvedBy":{"nodes":[]},"project":{"fullPath":"group/other"}}
      ]},
      "authoredMergeRequests":{"nodes":[
        {"iid":"3","title":"Mine","draft":false,"webUrl":"https://gitlab.com/group/other/-/merge_requests/3","sourceBranch":"mine","createdAt":"c","updatedAt":"2026-12-01T08:00:00Z","author":{"username":"me","bot":false},"headPipeline":null,"approvedBy":{"nodes":[{"username":"ann"}]},"project":{"fullPath":"group/other"}}
      ]}}}}' ;;
  "api graphql --hostname gitlab.com -f query="*"awardEmoji"*" -f path=group/sub/app -f iid=7")
    MINE=''
    [ -e "$HOME/awarded" ] && MINE=',{"name":"thumbsup","user":{"username":"me"}}'
    echo '{"data":{"currentUser":{"username":"me"},"project":{"mergeRequest":{"notes":{"nodes":[
      {"id":"gid://gitlab/DiffNote/10","awardEmoji":{"nodes":[{"name":"thumbsup","user":{"username":"ann"}}'"$MINE"',{"name":"rocket","user":{"username":"bo"}}]}}
    ]}}}}}' ;;
  "api --hostname gitlab.com $MR/7")
    echo '{"iid":7,"title":"Fix it","description":"<!-- Why -->\nFixes it.","web_url":"https://gitlab.com/group/sub/app/-/merge_requests/7","author":{"username":"ann"},"state":"opened","draft":false,"source_branch":"fix","target_branch":"main","sha":"{head}","head_pipeline":{"status":"success"}}' ;;
  "api --hostname gitlab.com $MR/8")
    echo '{"iid":8,"title":"Try","web_url":"u","author":null,"state":"opened","source_branch":"try","target_branch":"main","sha":"x"}' ;;
  "api --hostname gitlab.com user") echo '{"username":"me"}' ;;
  "api --hostname gitlab.com $MR/7/approvals") echo '{"approved_by":[{"user":{"username":"bo"}}]}' ;;
  "api --hostname gitlab.com $MR/7/versions")
    echo '[{"head_commit_sha":"{head}","base_commit_sha":"{base}","start_commit_sha":"{start}"},{"head_commit_sha":"0000000000000000000000000000000000000000","base_commit_sha":"{base}","start_commit_sha":"{base}"}]' ;;
  "api --hostname gitlab.com --paginate --output ndjson $MR/7/discussions?per_page=100")
    echo '{"id":"d1","notes":[{"id":10,"body":"Why?","author":{"username":"ann"},"created_at":"2026-12-01T10:00:00Z","resolved":false,"position":{"old_path":"a.txt","new_path":"a.txt","old_line":null,"new_line":3}},{"id":11,"body":"Because.","author":{"username":"me"},"created_at":"2026-12-01T10:05:00Z","resolved":false,"position":{"old_path":"a.txt","new_path":"a.txt","old_line":null,"new_line":3}}]}'
    echo '{"id":"d2","notes":[{"id":12,"body":"added 1 commit","system":true,"author":null,"created_at":"2026-12-01T09:00:00Z"}]}' ;;
  "api --hostname gitlab.com --method POST $MR/7/approve --input -")
    cat > "$HOME/body.json"
    if [ -e "$HOME/stale" ]; then echo "glab: SHA does not match HEAD of source branch (HTTP 409)" >&2; exit 1; fi
    echo '{}' ;;
  "api --hostname gitlab.com --method POST $MR/7/notes --input -")
    cat > "$HOME/body.json"; echo '{"id":30}' ;;
  "api --hostname gitlab.com --method POST $MR/7/discussions --input -")
    cat > "$HOME/body.json"
    echo '{"id":"d3","notes":[{"id":20,"body":"Note.","author":{"username":"me"},"created_at":"2026-12-02T10:00:00Z","position":{"old_path":"a.txt","new_path":"a.txt","old_line":5,"new_line":6}}]}' ;;
  "api --hostname gitlab.com --method POST $MR/7/discussions/d1/notes --input -")
    cat > "$HOME/body.json"
    echo '{"id":21,"body":"Thanks.","author":{"username":"me"},"created_at":"2026-12-02T11:00:00Z"}' ;;
  "api --hostname gitlab.com --method PUT $MR/7/discussions/d1 --input -")
    cat > "$HOME/body.json"; echo '{}' ;;
  "api --hostname gitlab.com --method POST $MR/7/notes/10/award_emoji --input -")
    cat > "$HOME/body.json"; touch "$HOME/awarded"; echo '{"id":55}' ;;
  "api --hostname gitlab.com $MR/7/notes/10/award_emoji")
    if [ -e "$HOME/awarded" ]; then
      echo '[{"id":54,"name":"thumbsup","user":{"username":"ann"}},{"id":55,"name":"thumbsup","user":{"username":"me"}}]'
    else
      echo '[{"id":54,"name":"thumbsup","user":{"username":"ann"}}]'
    fi ;;
  "api --hostname gitlab.com --method DELETE $MR/7/notes/10/award_emoji/55") rm -f "$HOME/awarded" ;;
  "api --hostname gitlab.com projects?membership=true&archived=false&order_by=last_activity_at&per_page=100")
    echo '[{"path_with_namespace":"group/sub/app","description":"The app","visibility":"private","last_activity_at":"2026-12-01T10:00:00Z","web_url":"https://gitlab.com/group/sub/app"},
           {"path_with_namespace":"group/other","description":null,"visibility":"public","forked_from_project":{"id":1},"last_activity_at":null,"web_url":"https://gitlab.com/group/other"}]' ;;
  "repo clone https://gitlab.com/group/other "*)
    mkdir -p "$4" && cd "$4" && git init -q && git remote add origin https://gitlab.com/group/other.git ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

/// Merge request !7's commits, for the fake `glab`.
struct Commits {
    head: String,
    base: String,
    start: String,
}

/// The fixture with merge request !7 on `gitlab.com/group/sub/app`. It
/// changes line 3 of a.txt and adds a line after line 4. Main moves on
/// after it split off. Git fetches that project from `remote.git` in the
/// home folder; merge request !8 is there too.
fn merge_request() -> (Fixture, Commits) {
    let fixture = Fixture::with(&[("a.txt", "a\nb\nc\nd\ne\n")]);
    let base = rev(fixture.root(), "HEAD");
    git(fixture.root(), &["checkout", "-q", "-b", "fix"]);
    write(fixture.root(), "a.txt", "a\nb\nC\nd\nx\ne\n");
    commit_all(&fixture.repo, "fix");
    let head = rev(fixture.root(), "HEAD");
    git(fixture.root(), &["checkout", "-q", "-b", "try", "main"]);
    write(fixture.root(), "t.txt", "try\n");
    commit_all(&fixture.repo, "try");
    git(fixture.root(), &["checkout", "-q", "main"]);
    write(fixture.root(), "c.txt", "later\n");
    commit_all(&fixture.repo, "add c");
    let start = rev(fixture.root(), "HEAD");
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
        &["update-ref", "refs/merge-requests/7/head", "refs/heads/fix"],
    );
    git(
        &remote,
        &["update-ref", "refs/merge-requests/8/head", "refs/heads/try"],
    );
    for branch in ["fix", "try"] {
        git(&remote, &["branch", "-D", branch]);
        git(fixture.root(), &["branch", "-D", branch]);
    }
    git(
        fixture.root(),
        &[
            "remote",
            "add",
            "origin",
            "git@gitlab.com:group/sub/app.git",
        ],
    );
    (fixture, Commits { head, base, start })
}

fn rev(dir: &Path, what: &str) -> String {
    let out = Command::new("git")
        .args(["rev-parse", what])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The folder with the fake `glab`, and the PATH that finds it first.
fn fake_glab(fixture: &Fixture, commits: Option<&Commits>) -> OsString {
    let bin = fixture.home.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let glab = bin.join("glab");
    let mut script = GLAB.to_string();
    if let Some(c) = commits {
        script = script
            .replace("{head}", &c.head)
            .replace("{base}", &c.base)
            .replace("{start}", &c.start);
    }
    fs::write(&glab, script).unwrap();
    fs::set_permissions(&glab, fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = OsString::from(&bin);
    path.push(":/usr/bin:/bin");
    path
}

fn serve(fixture: &Fixture, commits: &Commits) -> Server {
    let path = fake_glab(fixture, Some(commits));
    let remote = fixture.home.path().join("remote.git");
    let key = OsString::from(format!("url.{}.insteadOf", remote.display()));
    fixture.serve_with_env(
        &[],
        &[
            ("PATH", &path),
            ("GIT_CONFIG_COUNT", "1".as_ref()),
            ("GIT_CONFIG_KEY_0", &key),
            (
                "GIT_CONFIG_VALUE_0",
                "git@gitlab.com:group/sub/app.git".as_ref(),
            ),
        ],
    )
}

fn at(root: &Path, route: &str) -> String {
    format!("/api/host/{route}?repo={}", encode(&root.to_string_lossy()))
}

/// What the fake `glab` was sent last.
fn sent(fixture: &Fixture) -> Value {
    serde_json::from_str(&fs::read_to_string(fixture.home.path().join("body.json")).unwrap())
        .unwrap()
}

/// Every `glab` call so far, one a line.
fn calls(fixture: &Fixture) -> String {
    fs::read_to_string(fixture.home.path().join("calls.log")).unwrap_or_default()
}

/// Opens !7 through the server, as the range picker does.
fn open(server: &Server, root: &Path) -> Value {
    let range = server.post(&at(root, "open"), r#"{"number":7}"#);
    assert_eq!(range.status, 200, "{}", range.body);
    range.json()
}

/// Posts a line comment on !7, and gives what the fake `glab` was sent.
fn comment(fixture: &Fixture, server: &Server, line: u32, side: &str) -> Value {
    let body = json!({ "number": 7, "comment": { "path": "a.txt", "line": line, "side": side, "body": "Note." } });
    let posted = server.post(&at(fixture.root(), "comment-on-line"), &body.to_string());
    assert_eq!(posted.status, 200, "{}", posted.body);
    sent(fixture)["position"].clone()
}

// Which host a repo is on.

#[test]
fn a_repo_on_gitlab_com_is_gitlab() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let path = format!(
        "/api/host?repo={}",
        encode(&fixture.root().to_string_lossy())
    );
    assert_eq!(server.get(&path).json(), json!({ "kind": "gitlab" }));
}

#[test]
fn a_self_hosted_server_in_glabs_settings_is_gitlab() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    git(
        fixture.root(),
        &[
            "remote",
            "add",
            "origin",
            "git@code.example.org:team/app.git",
        ],
    );
    let path = format!(
        "/api/host?repo={}",
        encode(&fixture.root().to_string_lossy())
    );
    // Not known yet: by its name, it is GitHub.
    let server = fixture.serve(&[]);
    assert_eq!(server.get(&path).json(), json!({ "kind": "github" }));
    drop(server);
    let config = fixture.home.path().join("config/glab-cli");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("config.yml"),
        "git_protocol: ssh\nhosts:\n  code.example.org:\n    api_protocol: https\n",
    )
    .unwrap();
    let server = fixture.serve(&[]);
    assert_eq!(server.get(&path).json(), json!({ "kind": "gitlab" }));
}

// A repo's merge requests.

#[test]
fn lists_merge_requests_with_approvals_and_pipelines() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let list = server.get(&at(fixture.root(), "change-requests")).json();
    assert_eq!(
        list,
        json!([
            {
                "number": 7, "title": "Fix it", "author": "ann", "head": "fix", "base": "main",
                "draft": false, "url": "https://gitlab.com/group/sub/app/-/merge_requests/7",
                "updated_at": "2026-12-01T10:00:00Z",
                "reviews": [{"author": "bo", "state": "approved", "outdated": false}],
                "checks": "failing",
            },
            {
                "number": 8, "title": "Try", "author": "", "head": "try", "base": "main",
                "draft": true, "url": "https://gitlab.com/group/sub/app/-/merge_requests/8",
                "updated_at": "2026-11-30T10:00:00Z", "reviews": [], "checks": "none",
            },
        ])
    );
}

#[test]
fn opens_a_merge_request_and_refreshes_it_when_commits_come() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let root = fixture.root();

    // Opened without its base: asked from GitLab.
    let range = open(&server, root);
    assert_eq!(range["to"], "refs/kopling/mr/7");
    let from = range["from"].as_str().unwrap();
    let out = Command::new("git")
        .args(["diff", "--name-only", from, "refs/kopling/mr/7"])
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "a.txt\n");

    // Nothing new.
    let same = server.post(&at(root, "refresh"), r#"{"number":7}"#).json();
    assert_eq!(same, Value::Null);

    // A new commit on the merge request: it downloads again.
    let remote = fixture.home.path().join("remote.git");
    let work = fixture.home.path().join("work");
    git(
        fixture.home.path(),
        &["clone", "-q", &remote.to_string_lossy(), "work"],
    );
    git(
        &work,
        &["fetch", "-q", "origin", "refs/merge-requests/7/head"],
    );
    git(&work, &["checkout", "-q", "FETCH_HEAD"]);
    write(&work, "b.txt", "more\n");
    git(&work, &["add", "."]);
    git(
        &work,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "more",
        ],
    );
    git(
        &work,
        &["push", "-q", "origin", "HEAD:refs/merge-requests/7/head"],
    );
    let moved = server.post(&at(root, "refresh"), r#"{"number":7}"#).json();
    assert_eq!(moved["to"], "refs/kopling/mr/7");
    assert_eq!(rev(root, "refs/kopling/mr/7"), rev(&work, "HEAD"));
}

#[test]
fn a_review_knows_who_approved_and_whether_it_is_up_to_date() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let root = fixture.root();
    // Not opened yet: there's nothing to review.
    let early = server.get(&format!("{}&number=7", at(root, "review-info")));
    assert_eq!(early.status, 502);
    assert!(
        early.body.contains("!7 is not downloaded"),
        "{}",
        early.body
    );

    open(&server, root);
    let info = server
        .get(&format!("{}&number=7", at(root, "review-info")))
        .json();
    assert_eq!(info["viewer"], "me");
    assert_eq!(info["author"], "ann");
    assert_eq!(info["up_to_date"], true);
    assert_eq!(info["state"], "OPEN");
    assert_eq!(info["checks"], "passing");
    assert_eq!(info["body"], "Fixes it.");
    assert_eq!(info["reviews"][0]["author"], "bo");
}

#[test]
fn approves_and_comments_on_what_was_downloaded() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let root = fixture.root();
    open(&server, root);
    let review = |body: &str| server.post(&at(root, "review"), body);

    let done = review(r#"{"number":7,"verdict":"approve"}"#).json();
    assert_eq!(done["message"], "Approved !7.");
    assert_eq!(sent(&fixture), json!({ "sha": commits.head }));

    // An approval with words posts them as a note too.
    review(r#"{"number":7,"verdict":"approve","body":"Looks good."}"#).json();
    assert_eq!(sent(&fixture), json!({ "body": "Looks good." }));
    assert!(
        calls(&fixture)
            .contains("--method POST projects/group%2Fsub%2Fapp/merge_requests/7/approve")
    );

    let done = review(r#"{"number":7,"verdict":"comment","body":"Hm."}"#).json();
    assert_eq!(done["message"], "Commented on !7.");
    assert_eq!(sent(&fixture), json!({ "body": "Hm." }));

    let empty = review(r#"{"number":7,"verdict":"comment","body":"  "}"#);
    assert_eq!(empty.status, 409);
    assert!(
        empty.body.contains("write a comment first"),
        "{}",
        empty.body
    );

    let changes = review(r#"{"number":7,"verdict":"request_changes","body":"No."}"#);
    assert_eq!(changes.status, 409);
    assert!(changes.body.contains("request changes"), "{}", changes.body);

    // New commits came: GitLab refuses an approval of the old ones.
    fs::write(fixture.home.path().join("stale"), "").unwrap();
    let stale = review(r#"{"number":7,"verdict":"approve"}"#);
    assert_eq!(stale.status, 409);
    assert!(
        stale.body.contains("open the merge request again"),
        "{}",
        stale.body
    );
}

#[test]
fn reads_line_comments_with_answers_and_emoji() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let comments = server
        .get(&format!("{}&number=7", at(fixture.root(), "comments")))
        .json();
    // The system note ("added 1 commit") is left out.
    assert_eq!(comments.as_array().unwrap().len(), 2);
    let (first, answer) = (&comments[0], &comments[1]);
    assert_eq!(
        (first["id"].clone(), first["path"].clone()),
        (json!(10), json!("a.txt"))
    );
    assert_eq!(
        (first["line"].clone(), first["side"].clone()),
        (json!(3), json!("new"))
    );
    assert_eq!(answer["reply_to"], 10);
    assert_eq!(
        first["url"],
        "https://gitlab.com/group/sub/app/-/merge_requests/7#note_10"
    );
    assert_eq!(
        first["reactions"],
        json!([
            {"kind": "+1", "count": 1, "mine": false},
            {"kind": "rocket", "count": 1, "mine": false},
        ])
    );
    assert_eq!(answer["reactions"], json!([]));
}

#[test]
fn line_comments_get_both_numbers_where_gitlab_wants_them() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    open(&server, fixture.root());

    // An added line: its new number only. On the version shown.
    let added = comment(&fixture, &server, 3, "new");
    assert_eq!(
        added,
        json!({
            "position_type": "text",
            "base_sha": commits.base, "start_sha": commits.start, "head_sha": commits.head,
            "old_path": "a.txt", "new_path": "a.txt", "old_line": null, "new_line": 3,
        })
    );
    // A removed line: its old number only.
    let removed = comment(&fixture, &server, 3, "old");
    assert_eq!(
        (removed["old_line"].clone(), removed["new_line"].clone()),
        (json!(3), Value::Null)
    );
    // A line left as it was, after the added one: both, one apart.
    let after = comment(&fixture, &server, 6, "new");
    assert_eq!(
        (after["old_line"].clone(), after["new_line"].clone()),
        (json!(5), json!(6))
    );
    // One before the change: the same on both sides.
    let before = comment(&fixture, &server, 1, "new");
    assert_eq!(
        (before["old_line"].clone(), before["new_line"].clone()),
        (json!(1), json!(1))
    );
    assert_eq!(sent(&fixture)["body"], "Note.");
}

#[test]
fn a_comment_needs_words_and_a_downloaded_merge_request() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let path = at(fixture.root(), "comment-on-line");
    let early = server.post(
        &path,
        r#"{"number":7,"comment":{"path":"a.txt","line":3,"side":"new","body":"Hi."}}"#,
    );
    assert_eq!(early.status, 409);
    assert!(early.body.contains("not downloaded"), "{}", early.body);
    open(&server, fixture.root());
    let empty = server.post(
        &path,
        r#"{"number":7,"comment":{"path":"a.txt","line":3,"side":"new","body":" "}}"#,
    );
    assert_eq!(empty.status, 409);
    assert!(
        empty.body.contains("write a comment first"),
        "{}",
        empty.body
    );
}

#[test]
fn answers_and_resolves_a_thread_by_any_of_its_comments() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let root = fixture.root();

    // Answering the answer goes to the same thread.
    let answer = server
        .post(
            &at(root, "reply-to-comment"),
            r#"{"number":7,"to":11,"body":"Thanks."}"#,
        )
        .json();
    assert_eq!(answer["id"], 21);
    assert_eq!(answer["reply_to"], 10);
    assert_eq!(
        (answer["path"].clone(), answer["line"].clone()),
        (json!("a.txt"), json!(3))
    );
    assert_eq!(sent(&fixture), json!({ "body": "Thanks." }));

    let gone = server.post(
        &at(root, "reply-to-comment"),
        r#"{"number":7,"to":99,"body":"Hi."}"#,
    );
    assert_eq!(gone.status, 409);
    assert!(
        gone.body.contains("comment 99 is not on !7"),
        "{}",
        gone.body
    );

    for on in [true, false] {
        let body = json!({ "number": 7, "comment": 10, "on": on }).to_string();
        let done = server.post(&at(root, "resolve-thread"), &body);
        assert_eq!(done.status, 200, "{}", done.body);
        assert_eq!(sent(&fixture), json!({ "resolved": on }));
    }
}

#[test]
fn gives_an_emoji_and_takes_it_back() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let root = fixture.root();
    let comments = || {
        server
            .get(&format!("{}&number=7", at(root, "comments")))
            .json()[0]["reactions"][0]
            .clone()
    };
    let react = |on: bool| {
        let body = json!({ "number": 7, "comment": 10, "kind": "+1", "on": on }).to_string();
        let done = server.post(&at(root, "react-to-comment"), &body);
        assert_eq!(done.status, 200, "{}", done.body);
    };

    react(true);
    assert_eq!(sent(&fixture), json!({ "name": "thumbsup" }));
    assert_eq!(comments(), json!({"kind": "+1", "count": 2, "mine": true}));

    react(false);
    assert!(calls(&fixture).contains(
        "--method DELETE projects/group%2Fsub%2Fapp/merge_requests/7/notes/10/award_emoji/55"
    ));
    assert_eq!(comments(), json!({"kind": "+1", "count": 1, "mine": false}));

    // Taking back one that isn't there does nothing.
    react(false);
    assert_eq!(calls(&fixture).matches("--method DELETE").count(), 1);
}

#[test]
fn checks_a_merge_request_out_in_a_worktree() {
    let (fixture, commits) = merge_request();
    let server = serve(&fixture, &commits);
    let root = fixture.root();
    let got = server.post(&at(root, "worktree"), r#"{"number":8}"#).json();
    let folder = fixture
        .home
        .path()
        .join("data/kopling/pr-worktrees/gitlab.com/group~sub/app-mr-8");
    assert_eq!(got["path"], folder.to_string_lossy().as_ref());
    assert_eq!(got["range"]["to"], "refs/kopling/mr/8");
    // Its files are there; the repo's own checkout is still on main.
    assert_eq!(fs::read_to_string(folder.join("t.txt")).unwrap(), "try\n");
    assert!(!root.join("t.txt").exists());

    // The canvas opens it like any repo. Repos clone next to the newest
    // one opened, but not into kopling's own folder.
    let open = format!("/api/repo?repo={}", encode(&folder.to_string_lossy()));
    assert_eq!(server.get(&open).status, 200);
    let dir = server.get("/api/gitlab/home/clone-dir").json()["path"].clone();
    let worktrees = fixture.home.path().join("data/kopling/pr-worktrees");
    assert!(
        !dir.as_str()
            .unwrap()
            .starts_with(&*worktrees.to_string_lossy()),
        "{dir}"
    );

    let listed = server.get("/api/host/worktrees").json();
    assert_eq!(listed[0]["kind"], "gitlab");
    assert_eq!(listed[0]["repo"], "group/sub/app");
    assert_eq!(listed[0]["number"], 8);

    let body = json!({ "path": folder, "force": false }).to_string();
    let removed = server.post("/api/host/worktrees/remove", &body);
    assert_eq!(removed.status, 200, "{}", removed.body);
    assert!(!folder.exists());
    assert_eq!(server.get("/api/host/worktrees").json(), json!([]));
}

// Logins.

#[test]
fn says_who_is_logged_in() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let path = fake_glab(&fixture, None);
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);
    assert_eq!(
        server.get("/api/gitlab").json(),
        json!({"installed": true, "accounts": [{"host": "gitlab.com", "login": "me"}]})
    );
    fs::write(fixture.home.path().join("logged-out"), "").unwrap();
    assert_eq!(
        server.get("/api/gitlab").json(),
        json!({"installed": true, "accounts": []})
    );
    let lists = server.get("/api/gitlab/home/pull-requests");
    assert_eq!(lists.status, 502);
    assert!(
        lists.body.contains("not logged in to GitLab"),
        "{}",
        lists.body
    );
}

#[test]
fn says_when_glab_is_missing() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let server = fixture.serve_with_env(&[], &[("PATH", "/usr/bin:/bin".as_ref())]);
    // This machine may have a real glab in /usr/bin: only check without one.
    if Path::new("/usr/bin/glab").exists() {
        return;
    }
    assert_eq!(
        server.get("/api/gitlab").json(),
        json!({"installed": false, "accounts": []})
    );
    let repos = server.get("/api/gitlab/home/repos");
    assert_eq!(repos.status, 502);
    assert!(repos.body.contains("not installed"), "{}", repos.body);
}

#[test]
fn logs_in_with_a_one_time_code() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let path = fake_glab(&fixture, None);
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);

    let code = server
        .post("/api/gitlab/login", r#"{"host":"code.example.org"}"#)
        .json();
    assert_eq!(
        code,
        json!({"host": "code.example.org", "code": "PNSJMU1P", "url": "https://code.example.org/oauth/device"})
    );
    assert_eq!(
        server.get("/api/gitlab/login").json(),
        json!({"state": "waiting"})
    );

    fs::write(fixture.home.path().join("authorized"), "").unwrap();
    let started = Instant::now();
    loop {
        let state = server.get("/api/gitlab/login").json();
        if state != json!({"state": "waiting"}) {
            assert_eq!(state, json!({"state": "done"}));
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the login never ended"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    // Over: it is forgotten.
    assert_eq!(server.get("/api/gitlab/login").status, 409);
}

#[test]
fn a_login_can_be_cancelled_and_refuses_bad_hosts() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let path = fake_glab(&fixture, None);
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);
    let bad = server.post("/api/gitlab/login", r#"{"host":"--token=x"}"#);
    assert_eq!(bad.status, 502);
    assert!(bad.body.contains("not a host name"), "{}", bad.body);

    server
        .post("/api/gitlab/login", r#"{"host":"gitlab.com"}"#)
        .json();
    assert_eq!(server.post("/api/gitlab/login/cancel", "{}").status, 200);
    assert_eq!(server.get("/api/gitlab/login").status, 409);
}

// The home screen.

/// The fixture opened once, on `group/sub/app`, so home knows its copy.
fn home_server(fixture: &Fixture) -> (Server, PathBuf) {
    let path = fake_glab(fixture, None);
    git(
        fixture.root(),
        &[
            "remote",
            "add",
            "origin",
            "https://gitlab.com/group/sub/app.git",
        ],
    );
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);
    let root = fixture.root().canonicalize().unwrap();
    let open = format!("/api/repo?repo={}", encode(&root.to_string_lossy()));
    assert_eq!(server.get(&open).status, 200);
    (server, root)
}

#[test]
fn lists_projects_with_their_copies_here() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, root) = home_server(&fixture);
    let repos = server.get("/api/gitlab/home/repos").json();
    assert_eq!(repos[0]["kind"], "gitlab");
    assert_eq!(repos[0]["repo"], "group/sub/app");
    assert_eq!(repos[0]["host"], "gitlab.com");
    assert_eq!(repos[0]["private"], true);
    assert_eq!(repos[0]["local"], root.to_string_lossy().as_ref());
    assert_eq!(repos[1]["repo"], "group/other");
    assert_eq!(
        (repos[1]["private"].clone(), repos[1]["fork"].clone()),
        (json!(false), json!(true))
    );
    assert_eq!(repos[1]["local"], Value::Null);
}

#[test]
fn lists_merge_requests_waiting_for_you_and_yours() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, root) = home_server(&fixture);
    let all = server.get("/api/gitlab/home/pull-requests").json();
    let waiting: Vec<_> = all["review_requested"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pr| pr["number"].as_u64().unwrap())
        .collect();
    // Newest first.
    assert_eq!(waiting, [2, 8, 7]);
    let seven = &all["review_requested"][2];
    assert_eq!(seven["kind"], "gitlab");
    assert_eq!(seven["repo"], "group/sub/app");
    assert_eq!(seven["checks"], "running");
    assert_eq!(seven["local"], root.to_string_lossy().as_ref());
    assert_eq!(all["review_requested"][0]["bot"], true);
    assert_eq!(all["authored"][0]["number"], 3);
    assert_eq!(all["authored"][0]["reviews"][0]["author"], "ann");
    assert_eq!(
        all["authors"],
        json!([{"login": "ann", "count": 2}, {"login": "app/renovate", "count": 1}])
    );
}

#[test]
fn the_review_filters_narrow_gitlab_too() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, _) = home_server(&fixture);
    let filters = json!({"hide_drafts": true, "hide_authors": ["app/renovate"]}).to_string();
    // The filters are saved by the GitHub module, where the build has it.
    let saved = server.post("/api/github/home/filters", &filters);
    if saved.status == 404 {
        return;
    }
    assert_eq!(saved.status, 200, "{}", saved.body);
    let all = server.get("/api/gitlab/home/pull-requests").json();
    let waiting: Vec<_> = all["review_requested"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pr| pr["number"].as_u64().unwrap())
        .collect();
    assert_eq!(waiting, [7]);
    // The authors to pick from don't lose the hidden ones; drafts stay out.
    assert_eq!(
        all["authors"],
        json!([{"login": "ann", "count": 1}, {"login": "app/renovate", "count": 1}])
    );
}

#[test]
fn clones_a_project_and_remembers_the_folder() {
    let fixture = Fixture::with(&[("a.txt", "one\n")]);
    let (server, _) = home_server(&fixture);
    let into = fixture.home.path().join("code");
    let body = json!({ "host": "gitlab.com", "repo": "group/other", "into": into });
    let cloned = server.post("/api/gitlab/home/clone", &body.to_string());
    assert_eq!(cloned.status, 200, "{}", cloned.body);
    let folder = into.join("other");
    assert_eq!(cloned.json(), json!(folder));
    assert!(folder.join(".git").exists());
    assert_eq!(
        server.get("/api/gitlab/home/clone-dir").json()["path"],
        into.to_string_lossy().as_ref()
    );
    // The list knows the new copy now.
    let repos = server.get("/api/gitlab/home/repos").json();
    assert_eq!(repos[1]["local"], folder.to_string_lossy().as_ref());

    let again = server.post("/api/gitlab/home/clone", &body.to_string());
    assert_eq!(again.status, 502);
    assert!(again.body.contains("is there already"), "{}", again.body);
    let bad = json!({ "host": "gitlab.com", "repo": "../x", "into": into });
    let bad = server.post("/api/gitlab/home/clone", &bad.to_string());
    assert_eq!(bad.status, 502);
    assert!(bad.body.contains("not a project path"), "{}", bad.body);
}
