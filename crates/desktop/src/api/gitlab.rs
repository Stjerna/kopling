//! GitLab logins: who `glab` is logged in as, and logging in with a
//! one-time code. Only builds with GitLab answer these. A repo's merge
//! requests go through `api::host`.

use anyhow::Result;
use serde_json::{Value, json};

use crate::github::data::{CloneDir, MyPullRequests, Repo};
use crate::gitlab::{LoginCode, LoginState, Status};
use crate::server::Server;

pub fn status(server: &Server) -> Result<Status> {
    server.get("/api/gitlab", None, "")
}

/// Starts `glab auth login` for `host`, and gives the code to enter.
pub fn start_login(server: &Server, host: &str) -> Result<LoginCode> {
    server.post("/api/gitlab/login", &json!({ "host": host }))
}

/// Where the running login stands.
pub fn login_state(server: &Server) -> Result<LoginState> {
    server.get("/api/gitlab/login", None, "")
}

/// Stops the running login, if any.
pub fn cancel_login(server: &Server) -> Result<()> {
    let _: Value = server.post("/api/gitlab/login/cancel", &json!({}))?;
    Ok(())
}

/// Your projects on every server `glab` is logged in to.
pub fn repos(server: &Server) -> Result<Vec<Repo>> {
    server.get("/api/gitlab/home/repos", None, "")
}

/// Open merge requests waiting for your review, and yours.
pub fn pull_requests(server: &Server) -> Result<MyPullRequests> {
    server.get("/api/gitlab/home/pull-requests", None, "")
}

/// Where projects are cloned, unless the user picks another folder.
pub fn clone_dir(server: &Server) -> Result<Option<String>> {
    let dir: CloneDir = server.get("/api/gitlab/home/clone-dir", None, "")?;
    Ok(dir.path)
}

/// Clones `repo` (like `group/app`) into a new folder in `into`, and
/// gives that folder.
pub fn clone(server: &Server, host: &str, repo: &str, into: &str) -> Result<String> {
    server.post(
        "/api/gitlab/home/clone",
        &json!({ "host": host, "repo": repo, "into": into }),
    )
}
