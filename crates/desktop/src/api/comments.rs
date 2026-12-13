//! Kopling's own line comments, under `/api/comments`.

use anyhow::Result;
use serde_json::json;

use crate::comments::data::{Comment, LineAt, Thread};
use crate::graph::DiffRange;
use crate::server::Server;

/// Every thread in the repo, read or not, oldest first: on lines, and
/// on the whole change.
pub fn list(server: &Server, repo: &str) -> Result<Vec<Thread>> {
    server.get("/api/comments", Some(repo), "all=true")
}

/// Adds a comment at `at` in `path`, on `range`, which the page names
/// `label`, like "Uncommitted changes".
pub fn add(
    server: &Server,
    repo: &str,
    range: &DiffRange,
    path: &str,
    at: LineAt,
    body: &str,
) -> Result<Comment> {
    let comment = json!({ "path": path, "line": at.line, "side": at.side, "body": body });
    let body = json!({ "range": range, "label": range.label(), "comment": comment });
    server.post_in("/api/comments/add", Some(repo), &body)
}

/// Answers the thread comment `to` is in.
pub fn reply(server: &Server, to: u64, body: &str) -> Result<Comment> {
    server.post("/api/comments/reply", &json!({ "to": to, "body": body }))
}

/// Changes a comment's text.
pub fn edit(server: &Server, id: u64, body: &str) -> Result<Comment> {
    server.post("/api/comments/edit", &json!({ "id": id, "body": body }))
}

/// Deletes a comment. On a thread's first comment, deletes the thread.
pub fn delete(server: &Server, id: u64) -> Result<()> {
    server.post("/api/comments/delete", &json!({ "id": id }))
}

/// Resolves the thread comment `id` is in, or opens it again.
pub fn resolve(server: &Server, id: u64, resolved: bool) -> Result<()> {
    server.post(
        "/api/comments/resolve",
        &json!({ "id": id, "resolved": resolved }),
    )
}

/// Which optional modules the server has, like `github`.
pub fn features(server: &Server) -> Result<Vec<String>> {
    server.get("/api/features", None, "")
}
