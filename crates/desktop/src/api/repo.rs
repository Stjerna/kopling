//! A repo, and the repos opened lately: `/api/repo`, `/api/recent`.

use anyhow::Result;
use serde::Deserialize;

use crate::git::data::SyncState;
use crate::graph::DiffRange;
use crate::server::Server;

/// What `/api/repo` says of a repo. Serde skips what isn't here yet.
#[derive(Clone, Debug, Deserialize)]
pub struct RepoInfo {
    pub repo_root: String,
    /// The branch checked out. `None` when HEAD is detached.
    pub branch: Option<String>,
    /// There are uncommitted changes.
    pub dirty: bool,
    /// The range to open with.
    pub range: DiffRange,
    /// The branch a branch's work is counted from, like `main`.
    #[serde(default)]
    pub default_base: Option<String>,
    /// The remote the branch most likely pushes to.
    #[serde(default)]
    pub remote: Option<Remote>,
    /// How far the branch is from the one it tracks.
    #[serde(default)]
    pub sync: Option<SyncState>,
    /// The pane the run that opened it came from, like the agent that
    /// called `open_canvas`.
    #[serde(default)]
    pub opener: Option<Opener>,
}

/// A terminal pane, as `/api/repo` names it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Opener {
    pub host: crate::agents::data::Host,
    pub pane: String,
}

/// A remote, like `origin`.
#[derive(Clone, Debug, Deserialize)]
pub struct Remote {
    pub name: String,
    /// Its page on the web, like `https://github.com/owner/repo`.
    pub web_url: Option<String>,
}

pub fn info(server: &Server, repo: &str) -> Result<RepoInfo> {
    server.get("/api/repo", Some(repo), "")
}

/// Every repo opened before, newest first, the ones that are gone too.
/// An older server sends only the newest few that are there.
pub fn recent(server: &Server) -> Result<Vec<String>> {
    server.get("/api/recent", None, "all=true")
}

/// Takes `path` off the recent repos.
pub fn forget(server: &Server, path: &str) -> Result<()> {
    server.post("/api/recent/forget", &serde_json::json!({ "path": path }))
}
