//! Stepping through a range's commits: `/api/commits`.

use anyhow::Result;
use serde::Deserialize;

use crate::api::graph::range_query;
use crate::graph::DiffRange;
use crate::server::Server;

/// One commit of a range, as the server's `CommitInfo` sends it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Commit {
    pub id: String,
    pub short: String,
    pub summary: String,
    pub author: String,
    /// Seconds since 1970.
    pub time: i64,
}

/// The commits in `range`, oldest first. Empty for uncommitted changes.
pub fn commits(server: &Server, repo: &str, range: &DiffRange) -> Result<Vec<Commit>> {
    server.get("/api/commits", Some(repo), &range_query(range))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_commit() {
        let c: Vec<Commit> = serde_json::from_str(
            r#"[{"id":"abc123","short":"abc","summary":"Add `x`","author":"Ann","time":5,"has_parent":true}]"#,
        )
        .unwrap();
        assert_eq!(c[0].short, "abc");
        assert_eq!(c[0].time, 5);
    }
}
