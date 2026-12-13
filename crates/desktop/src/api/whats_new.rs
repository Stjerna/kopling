//! "What's new": the changelog's sections, under `/api/whats-new`.

use anyhow::Result;
use serde_json::json;

use crate::server::Server;
pub use crate::whats_new::data::Section;

/// The sections the user has not seen, newest first. `all` gets every
/// one.
pub fn get(server: &Server, all: bool) -> Result<Vec<Section>> {
    server.get("/api/whats-new", None, if all { "all=true" } else { "" })
}

/// Remembers that the user saw this version's changes.
pub fn seen(server: &Server) -> Result<()> {
    let _: serde_json::Value = server.post("/api/whats-new/seen", &json!({}))?;
    Ok(())
}
