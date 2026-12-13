//! Picking an editor, and opening files in it: `/api/editors`,
//! `/api/editor` and `/api/open`. The pick is the server's, in its
//! settings file, so every tab shares it.

use crate::server::Server;
use anyhow::Result;

pub use crate::editor::data::{CUSTOM, Choice, Editor, Editors};

/// The editors, and the pick. Looked up again each time: new installs
/// show.
pub fn editors(server: &Server) -> Result<Editors> {
    server.get("/api/editors", None, "")
}

/// Saves the pick. Fails, in the server's words, when it can't run here.
pub fn choose(server: &Server, choice: &Choice) -> Result<Editors> {
    server.post("/api/editor", &serde_json::to_value(choice)?)
}

/// Opens `path`, in `repo`, as it is on disk, at `line` (from 1).
pub fn open(server: &Server, repo: &str, path: &str, line: u32) -> Result<()> {
    let body = serde_json::json!({ "path": path, "line": line });
    let _: serde_json::Value = server.post_in("/api/open", Some(repo), &body)?;
    Ok(())
}
