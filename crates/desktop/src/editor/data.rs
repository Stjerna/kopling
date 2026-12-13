//! What `/api/editors` and `/api/editor` send and take. Only `serde`,
//! so `crates/cli/tests/server.rs` can take this file in and read a real
//! server's answers into it.

use serde::{Deserialize, Serialize};

/// The editors the server knows, and the one picked.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Editors {
    /// Installed ones first.
    pub editors: Vec<Editor>,
    /// `None` until one is picked.
    pub chosen: Option<Choice>,
    /// The picked editor's name, for the open button. `None` for the
    /// user's own command.
    pub chosen_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Editor {
    pub id: String,
    pub name: String,
    /// Installed here.
    pub found: bool,
    /// Opens in a new terminal window.
    pub terminal: bool,
}

/// A pick: a known editor's id, or `custom` with a command line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

/// The id of the user's own command.
pub const CUSTOM: &str = "custom";
