//! What `/api/whats-new` answers, with no GPUI and no server: the server
//! tests in `crates/cli/tests/server.rs` take this file in.

use serde::Deserialize;

/// One release's changes, from the changelog.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Section {
    /// Like `v0.5.0`.
    pub version: String,
    /// Markdown, without the version heading.
    pub body: String,
}
