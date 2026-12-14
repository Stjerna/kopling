//! A repo's change requests on its code host (GitHub's pull requests,
//! GitLab's merge requests): listing and downloading them, reviews, line
//! comments and reactions. The server picks the host from the repo.

use anyhow::Result;
use serde_json::{Value, json};

use crate::comments::data::{Comment, LineAt, Place, ReactionKind};
use crate::github::data::{Done, RepoPull, ReviewInfo, ReviewVerdict};
use crate::graph::DiffRange;
use crate::hosts::HostKind;
use crate::server::Server;

/// Downloads change request `number` into the repo at `repo`, and gives
/// the range with its changes.
pub fn open(server: &Server, repo: &str, number: u64) -> Result<DiffRange> {
    server.post_in("/api/host/open", Some(repo), &json!({ "number": number }))
}

/// Downloads change request `number` again if new commits were pushed to
/// it, and gives its range then.
pub fn refresh(server: &Server, repo: &str, number: u64) -> Result<Option<DiffRange>> {
    server.post_in(
        "/api/host/refresh",
        Some(repo),
        &json!({ "number": number }),
    )
}

/// The repo's open change requests, newest first.
pub fn change_requests(server: &Server, repo: &str) -> Result<Vec<RepoPull>> {
    server.get("/api/host/change-requests", Some(repo), "")
}

/// Downloads `pr` into the repo, with the branch it merges into known
/// already, and gives the range with its changes.
pub fn open_listed(server: &Server, repo: &str, pr: &RepoPull) -> Result<DiffRange> {
    server.post_in(
        "/api/host/open",
        Some(repo),
        &json!({ "number": pr.number, "base": pr.base }),
    )
}

/// A downloaded change request as the host has it now, and who is
/// logged in.
pub fn review_info(server: &Server, repo: &str, number: u64) -> Result<ReviewInfo> {
    server.get(
        "/api/host/review-info",
        Some(repo),
        &format!("number={number}"),
    )
}

/// Approves a downloaded change request, asks for changes, or comments
/// on it. Gives what to say after.
pub fn review(
    server: &Server,
    repo: &str,
    number: u64,
    verdict: ReviewVerdict,
    body: &str,
) -> Result<Done> {
    server.post_in(
        "/api/host/review",
        Some(repo),
        &json!({ "number": number, "verdict": verdict, "body": body }),
    )
}

/// The line comments on a change request on `host`, oldest first, as
/// the host has them now.
pub fn comments(server: &Server, repo: &str, host: HostKind, number: u64) -> Result<Vec<Comment>> {
    let list: Vec<Comment> = server.get(
        "/api/host/comments",
        Some(repo),
        &format!("number={number}"),
    )?;
    Ok(list.into_iter().map(|c| on(host, c)).collect())
}

fn on(host: HostKind, c: Comment) -> Comment {
    Comment {
        place: Place::Host(host),
        ..c
    }
}

/// Posts one line comment on a change request now, outside a review.
pub fn comment_on_line(
    server: &Server,
    repo: &str,
    host: HostKind,
    number: u64,
    path: &str,
    at: LineAt,
    body: &str,
) -> Result<Comment> {
    let comment = json!({ "path": path, "line": at.line, "side": at.side, "body": body });
    server
        .post_in(
            "/api/host/comment-on-line",
            Some(repo),
            &json!({ "number": number, "comment": comment }),
        )
        .map(|c| on(host, c))
}

/// Answers the thread that starts with comment `to`.
pub fn reply_to_comment(
    server: &Server,
    repo: &str,
    host: HostKind,
    number: u64,
    to: u64,
    body: &str,
) -> Result<Comment> {
    server
        .post_in(
            "/api/host/reply-to-comment",
            Some(repo),
            &json!({ "number": number, "to": to, "body": body }),
        )
        .map(|c| on(host, c))
}

/// Adds the user's reaction to a line comment, or takes it back.
pub fn react(
    server: &Server,
    repo: &str,
    number: u64,
    comment: u64,
    kind: ReactionKind,
    on: bool,
) -> Result<()> {
    let _: Value = server.post_in(
        "/api/host/react-to-comment",
        Some(repo),
        &json!({ "number": number, "comment": comment, "kind": kind, "on": on }),
    )?;
    Ok(())
}

/// Marks the thread that starts with comment `comment` resolved, or
/// opens it again.
pub fn resolve_thread(
    server: &Server,
    repo: &str,
    number: u64,
    comment: u64,
    on: bool,
) -> Result<()> {
    let _: Value = server.post_in(
        "/api/host/resolve-thread",
        Some(repo),
        &json!({ "number": number, "comment": comment, "on": on }),
    )?;
    Ok(())
}

/// A change request checked out in a worktree of its own.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PullWorktree {
    pub path: String,
    pub range: DiffRange,
}

/// Downloads change request `number` into the repo at `repo`, and
/// checks it out in a worktree of its own: for a second one of the repo
/// on one canvas. Gives the worktree's folder and the range.
pub fn worktree(server: &Server, repo: &str, number: u64) -> Result<PullWorktree> {
    server.post_in(
        "/api/host/worktree",
        Some(repo),
        &json!({ "number": number }),
    )
}

/// A change request's worktree kopling made, as Settings lists it.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct ListedWorktree {
    pub path: String,
    /// The code host it is from.
    #[serde(default)]
    pub kind: HostKind,
    pub host: String,
    /// Like `owner/app`.
    pub repo: String,
    pub number: u64,
    /// It has changes made in it, which removing it would lose.
    pub dirty: bool,
    /// When it was last opened, in seconds since the Unix epoch.
    pub opened: Option<i64>,
}

/// The change requests' worktrees kopling made.
pub fn worktrees(server: &Server) -> Result<Vec<ListedWorktree>> {
    server.get("/api/host/worktrees", None, "")
}

/// Removes the worktree at `path`. One with changes made in it stays,
/// unless `force`.
pub fn remove_worktree(server: &Server, path: &str, force: bool) -> Result<()> {
    server.post(
        "/api/host/worktrees/remove",
        &json!({ "path": path, "force": force }),
    )
}
