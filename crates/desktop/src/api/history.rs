//! What the range picker reads: the branch graph from `/api/history`,
//! and the repo's worktrees from `/api/git/worktrees`.

use anyhow::Result;

use crate::range::lanes::{History, Worktree};
use crate::server::{Server, encode};

/// Up to `limit` commits across branches, with remote branches if
/// `remotes`.
pub fn history(server: &Server, repo: &str, limit: usize, remotes: bool) -> Result<History> {
    let mut query = format!("limit={limit}");
    if remotes {
        query.push_str("&remotes=true");
    }
    server.get("/api/history", Some(repo), &query)
}

/// Up to `limit` commits in the whole history that match every word of
/// `query`: `/api/history/search`.
pub fn search(
    server: &Server,
    repo: &str,
    query: &str,
    limit: usize,
    remotes: bool,
) -> Result<History> {
    let mut q = format!("q={}&limit={limit}", encode(query));
    if remotes {
        q.push_str("&remotes=true");
    }
    server.get("/api/history/search", Some(repo), &q)
}

/// The repo's checkouts, the main one first.
pub fn worktrees(server: &Server, repo: &str) -> Result<Vec<Worktree>> {
    server.get("/api/git/worktrees", Some(repo), "")
}
