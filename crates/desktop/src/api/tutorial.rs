//! The tutorial: whether to offer it, and its demo repos. The server
//! keeps "offered" in its state folder.

use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::server::Server;

#[derive(Deserialize)]
struct Status {
    asked: bool,
}

/// Whether the user was offered the tour already.
pub fn asked(server: &Server) -> Result<bool> {
    Ok(server.get::<Status>("/api/tutorial", None, "")?.asked)
}

/// Don't offer the tour again.
pub fn seen(server: &Server) -> Result<()> {
    let _: Value = server.post("/api/tutorial/seen", &json!({}))?;
    Ok(())
}

/// Builds a demo afresh: `recipes` for part 1, `contracts` for part 2.
/// Gives its repos, in canvas order.
pub fn start(server: &Server, demo: &str) -> Result<Vec<String>> {
    server.post("/api/tutorial/start", &json!({ "demo": demo }))
}

/// Changes a file in the recipes demo, for the live step.
pub fn touch(server: &Server) -> Result<()> {
    let _: Value = server.post("/api/tutorial/touch", &json!({}))?;
    Ok(())
}
