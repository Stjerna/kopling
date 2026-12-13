//! Installing a missing language server, under `/api/lsp`. Its types
//! are in `lsp/data.rs`.

use anyhow::Result;
use serde_json::json;

pub use crate::lsp::data::{InstallPlan, ServerInstall};
use crate::server::{Server, encode};

/// What installing `language`'s server would download.
pub fn plan(server: &Server, language: &str) -> Result<InstallPlan> {
    server.get(
        "/api/lsp/plan",
        None,
        &format!("language={}", encode(language)),
    )
}

/// Starts the install. Ask [`installs`] how far it got.
pub fn install(server: &Server, language: &str) -> Result<InstallPlan> {
    server.post("/api/lsp/install", &json!({ "language": language }))
}

/// Every install since the server started.
pub fn installs(server: &Server) -> Result<Vec<ServerInstall>> {
    server.get("/api/lsp/installs", None, "")
}
