//! The summary of a change, which an agent wrote with `kopling summary`,
//! under `/api/summary`.

use anyhow::Result;
use serde_json::json;

use crate::api::graph::range_query;
use crate::graph::DiffRange;
use crate::server::Server;
use crate::summary::data::View;

/// The repo's summary of `range`, or `None` when there is none.
pub fn get(server: &Server, repo: &str, range: &DiffRange) -> Result<Option<View>> {
    server.get("/api/summary", Some(repo), &range_query(range))
}

/// Removes the repo's summary of `range`. Old summaries stay in the
/// history, as with `kopling summary clear`.
pub fn clear(server: &Server, repo: &str, range: &DiffRange) -> Result<()> {
    server
        .post_query::<serde_json::Value>(
            "/api/summary/clear",
            Some(repo),
            &range_query(range),
            &json!({}),
        )
        .map(drop)
}
