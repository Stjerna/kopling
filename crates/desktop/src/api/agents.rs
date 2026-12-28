//! Comments and asks for a summary to agents in terminals, under
//! `/api/agents`.

use anyhow::Result;
use serde::Deserialize;
use serde_json::json;

use crate::agents::data::{Agent, Connection, Delivery, Host, Kind, Listed, Writ};
use crate::comments::data::Comment;
use crate::graph::DiffRange;
use crate::server::Server;

/// The agents on this computer, the repo's own first, and whether a terminal kopling knows
/// is here.
pub fn list(server: &Server, repo: &str) -> Result<Listed> {
    server.get("/api/agents", Some(repo), "")
}

/// Sends a comment to the agent at `to`. It's kept only once sent.
pub fn send(server: &Server, repo: &str, to: &Connection, comment: &Writ) -> Result<Comment> {
    server.post_in(
        "/api/agents/send",
        Some(repo),
        &json!({ "to": to, "comment": comment }),
    )
}

/// The sends in the repo still being answered, or not long ended.
pub fn sends(server: &Server, repo: &str) -> Result<Vec<Delivery>> {
    server.get("/api/agents/sends", Some(repo), "")
}

/// Asks the agent at `to` for a summary of `range`, which it writes with
/// `kopling summary`.
pub fn summary(server: &Server, repo: &str, to: &Connection, range: &DiffRange) -> Result<()> {
    server.post_in(
        "/api/agents/summary",
        Some(repo),
        &json!({ "to": to, "range": range }),
    )
}

/// Stops waiting for the answer to the send `id`.
pub fn stop(server: &Server, id: u64) -> Result<bool> {
    server.post("/api/agents/stop", &json!({ "id": id }))
}

#[derive(Deserialize)]
struct Started {
    agent: Agent,
}

/// Opens `kind` in a new pane in `host`, in the repo: a new session, or
/// `resume` again. Returns it once it shows.
pub fn start(
    server: &Server,
    repo: &str,
    host: Host,
    kind: Kind,
    resume: Option<&str>,
) -> Result<Agent> {
    let s: Started = server.post_in(
        "/api/agents/start",
        Some(repo),
        &json!({ "host": host, "kind": kind, "resume": resume }),
    )?;
    Ok(s.agent)
}
