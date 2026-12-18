//! The files marked as reviewed, under `/api/reviewed`: the server keeps
//! them per repo. See `crates/server/src/api/reviewed.rs`.

use std::collections::BTreeMap;

use anyhow::Result;
use serde_json::json;

use crate::server::Server;

/// The repo's marks: each path in it, and the hash of its diff then.
pub fn get(server: &Server, repo: &str) -> Result<BTreeMap<String, String>> {
    server.get("/api/reviewed", Some(repo), "")
}

/// Sets the mark of `path`, a path in the repo, or takes it off with
/// `None`.
pub fn set(server: &Server, repo: &str, path: &str, mark: Option<&str>) -> Result<()> {
    let _: BTreeMap<String, String> = server.post_in(
        "/api/reviewed",
        Some(repo),
        &json!({ "set": { path: mark } }),
    )?;
    Ok(())
}

/// Sets or takes off several marks at once, by path in the repo.
pub fn set_many(server: &Server, repo: &str, set: &BTreeMap<String, Option<String>>) -> Result<()> {
    let _: BTreeMap<String, String> =
        server.post_in("/api/reviewed", Some(repo), &json!({ "set": set }))?;
    Ok(())
}
