//! GitHub: who is logged in, logging in, the home screen's lists,
//! cloning. Only builds with GitHub answer
//! these. A repo's pull requests go through `api::host`.

use anyhow::Result;
use serde_json::{Value, json};

use crate::github::data::{
    CloneDir, LoginCode, LoginState, MyPullRequests, PullRequestFilters, Repo, Status,
};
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
