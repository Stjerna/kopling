//! The prompts kopling sends to agents, for Settings › Prompts.

use anyhow::Result;
use serde_json::json;

use crate::prompts::{Prompt, PromptKind};
use crate::server::Server;

/// Each prompt: yours, or kopling's own.
pub fn all(server: &Server) -> Result<Vec<Prompt>> {
    server.get("/api/agent-prompts", None, "")
}

/// Saves your prompt. `None`, or kopling's own, goes back to kopling's
/// own. Answers with all of them.
pub fn save(server: &Server, kind: PromptKind, text: Option<&str>) -> Result<Vec<Prompt>> {
    server.post(
        "/api/agent-prompts",
        &json!({ "kind": kind.id(), "text": text }),
    )
}
