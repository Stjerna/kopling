//! GitHub: who is logged in, logging in, the home screen's lists,
//! cloning, downloading a pull request, and reviewing it: reviews, line
//! comments and reactions. Only builds with GitHub answer these.

use anyhow::Result;
use serde_json::{Value, json};

use crate::comments::data::{Comment, LineAt, Place, ReactionKind};
use crate::github::data::{
    CloneDir, Done, LoginCode, LoginState, MyPullRequests, PullRequestFilters, Repo, RepoPull,
    ReviewInfo, ReviewVerdict, Status,
};
use crate::graph::DiffRange;
use crate::server::Server;

pub fn status(server: &Server) -> Result<Status> {
    server.get("/api/github", None, "")
}

/// The user answered the first "Connect to GitHub" prompt.
pub fn mark_asked(server: &Server) -> Result<()> {
    let _: Value = server.post("/api/github/asked", &json!({}))?;
    Ok(())
}

/// Starts `gh auth login` for `host`, and gives the code to enter.
pub fn start_login(server: &Server, host: &str) -> Result<LoginCode> {
    server.post("/api/github/login", &json!({ "host": host }))
}

/// Where the running login stands.
pub fn login_state(server: &Server) -> Result<LoginState> {
    server.get("/api/github/login", None, "")
}

/// Stops the running login, if any.
pub fn cancel_login(server: &Server) -> Result<()> {
    let _: Value = server.post("/api/github/login/cancel", &json!({}))?;
    Ok(())
}

/// The user's repos on every host `gh` is logged in to.
pub fn repos(server: &Server) -> Result<Vec<Repo>> {
    server.get("/api/github/home/repos", None, "")
}

/// Open pull requests waiting for the user's review, and theirs.
pub fn pull_requests(server: &Server) -> Result<MyPullRequests> {
    server.get("/api/github/home/pull-requests", None, "")
}

/// What narrows the pull requests waiting for the user's review.
pub fn filters(server: &Server) -> Result<PullRequestFilters> {
    server.get("/api/github/home/filters", None, "")
}

/// Saves the filters. Fails, saying why, when a login isn't one.
pub fn set_filters(server: &Server, filters: &PullRequestFilters) -> Result<PullRequestFilters> {
    server.post("/api/github/home/filters", &serde_json::to_value(filters)?)
}

/// Where repos are cloned, unless the user picks another folder.
pub fn clone_dir(server: &Server) -> Result<Option<String>> {
    let dir: CloneDir = server.get("/api/github/home/clone-dir", None, "")?;
    Ok(dir.path)
}

/// Clones `repo` (like `owner/name`) into a new folder in `into`, and
/// gives that folder.
pub fn clone(server: &Server, host: &str, repo: &str, into: &str) -> Result<String> {
    server.post(
        "/api/github/home/clone",
        &json!({ "host": host, "repo": repo, "into": into }),
    )
}

/// Downloads pull request `number` into the repo at `repo`, and gives
/// the range with its changes.
pub fn open_pull_request(server: &Server, repo: &str, number: u64) -> Result<DiffRange> {
    server.post_in(
        "/api/github/open-pull-request",
        Some(repo),
        &json!({ "number": number }),
    )
}

/// A pull request checked out in a worktree of its own.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PullWorktree {
    pub path: String,
    pub range: DiffRange,
}

/// Downloads pull request `number` into the repo at `repo`, and checks it
/// out in a worktree of its own: for a second pull request of the repo on
/// one canvas. Gives the worktree's folder and the range.
pub fn pull_request_worktree(server: &Server, repo: &str, number: u64) -> Result<PullWorktree> {
    server.post_in(
        "/api/github/pull-request-worktree",
        Some(repo),
        &json!({ "number": number }),
    )
}

/// A pull request's worktree kopling made, as Settings lists it.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct ListedWorktree {
    pub path: String,
    pub host: String,
    /// Like `owner/app`.
    pub repo: String,
    pub number: u64,
    /// It has changes made in it, which removing it would lose.
    pub dirty: bool,
    /// When it was last opened, in seconds since the Unix epoch.
    pub opened: Option<i64>,
}

/// The pull requests' worktrees kopling made.
pub fn pr_worktrees(server: &Server) -> Result<Vec<ListedWorktree>> {
    server.get("/api/github/pr-worktrees", None, "")
}

/// Removes the pull request's worktree at `path`. One with changes made
/// in it stays, unless `force`.
pub fn remove_pr_worktree(server: &Server, path: &str, force: bool) -> Result<()> {
    server.post(
        "/api/github/pr-worktrees/remove",
        &json!({ "path": path, "force": force }),
    )
}

/// Downloads pull request `number` again if new commits were pushed to
/// it, and gives its range then.
pub fn refresh_pull_request(server: &Server, repo: &str, number: u64) -> Result<Option<DiffRange>> {
    server.post_in(
        "/api/github/refresh-pull-request",
        Some(repo),
        &json!({ "number": number }),
    )
}

/// The repo's open pull requests, newest first.
pub fn repo_pull_requests(server: &Server, repo: &str) -> Result<Vec<RepoPull>> {
    server.get("/api/github/pull-requests", Some(repo), "")
}

/// Downloads `pr` into the repo, with the branch it merges into known
/// already, and gives the range with its changes.
pub fn open_repo_pull(server: &Server, repo: &str, pr: &RepoPull) -> Result<DiffRange> {
    server.post_in(
        "/api/github/open-pull-request",
        Some(repo),
        &json!({ "number": pr.number, "base": pr.base }),
    )
}

/// A downloaded pull request as GitHub has it now, and who is logged in.
pub fn review_info(server: &Server, repo: &str, number: u64) -> Result<ReviewInfo> {
    server.get(
        "/api/github/pull-request-review-info",
        Some(repo),
        &format!("number={number}"),
    )
}

/// Approves a downloaded pull request, asks for changes, or comments on
/// it, as the user `gh` is logged in as. Gives what to say after.
pub fn review(
    server: &Server,
    repo: &str,
    number: u64,
    verdict: ReviewVerdict,
    body: &str,
) -> Result<Done> {
    server.post_in(
        "/api/github/review-pull-request",
        Some(repo),
        &json!({ "number": number, "verdict": verdict, "body": body }),
    )
}

/// The line comments on a pull request, oldest first, as GitHub has
/// them now.
pub fn comments(server: &Server, repo: &str, number: u64) -> Result<Vec<Comment>> {
    let list: Vec<Comment> = server.get(
        "/api/github/pull-request-comments",
        Some(repo),
        &format!("number={number}"),
    )?;
    Ok(list.into_iter().map(on_github).collect())
}

fn on_github(c: Comment) -> Comment {
    Comment {
        place: Place::GitHub,
        ..c
    }
}

/// Posts one line comment on a pull request now, outside a review.
pub fn comment_on_line(
    server: &Server,
    repo: &str,
    number: u64,
    path: &str,
    at: LineAt,
    body: &str,
) -> Result<Comment> {
    let comment = json!({ "path": path, "line": at.line, "side": at.side, "body": body });
    server
        .post_in(
            "/api/github/comment-on-line",
            Some(repo),
            &json!({ "number": number, "comment": comment }),
        )
        .map(on_github)
}

/// Answers the thread that starts with comment `to`.
pub fn reply_to_comment(
    server: &Server,
    repo: &str,
    number: u64,
    to: u64,
    body: &str,
) -> Result<Comment> {
    server
        .post_in(
            "/api/github/reply-to-comment",
            Some(repo),
            &json!({ "number": number, "to": to, "body": body }),
        )
        .map(on_github)
}

/// Adds the user's reaction to a line comment, or takes it back.
pub fn react(
    server: &Server,
    repo: &str,
    comment: u64,
    kind: ReactionKind,
    on: bool,
) -> Result<()> {
    let _: Value = server.post_in(
        "/api/github/react-to-comment",
        Some(repo),
        &json!({ "comment": comment, "kind": kind, "on": on }),
    )?;
    Ok(())
}

/// Marks the thread that starts with comment `comment` resolved on
/// GitHub, or opens it again.
pub fn resolve_thread(
    server: &Server,
    repo: &str,
    number: u64,
    comment: u64,
    on: bool,
) -> Result<()> {
    let _: Value = server.post_in(
        "/api/github/resolve-thread",
        Some(repo),
        &json!({ "number": number, "comment": comment, "on": on }),
    )?;
    Ok(())
}
