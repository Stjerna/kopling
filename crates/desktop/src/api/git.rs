//! Git actions: `/api/git/fetch`, `pull`, `push`, `commit`, `discard`
//! and `undo-discard`.

use anyhow::Result;
use serde_json::json;

use crate::git::data::Done;
use crate::server::Server;

/// Fetches, pulls (fast-forward only) or pushes the branch. `what` is
/// `fetch`, `pull` or `push`.
pub fn run(server: &Server, repo: &str, what: &str) -> Result<Done> {
    server.post_in(&format!("/api/git/{what}"), Some(repo), &json!({}))
}

/// Commits `paths`, inside the repo, as they are on disk.
pub fn commit(server: &Server, repo: &str, paths: &[String], message: &str) -> Result<Done> {
    server.post_in(
        "/api/git/commit",
        Some(repo),
        &json!({ "paths": paths, "message": message }),
    )
}

/// Throws away the uncommitted changes to `paths`. `undo` in the answer
/// says if it can be undone.
pub fn discard(server: &Server, repo: &str, paths: &[String]) -> Result<Done> {
    server.post_in("/api/git/discard", Some(repo), &json!({ "paths": paths }))
}

/// Puts back what the last discard in `repo` threw away.
pub fn undo_discard(server: &Server, repo: &str) -> Result<Done> {
    server.post_in("/api/git/undo-discard", Some(repo), &json!({}))
}
