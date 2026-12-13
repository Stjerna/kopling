//! What the server answers about git, in the app's own types. No GPUI,
//! no server: `crates/cli/tests/server.rs` takes this file in and reads
//! real answers into it.

use serde::Deserialize;

/// How far the branch is behind and ahead of the branch it tracks, from
/// what was last fetched: `sync` in `/api/repo`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SyncState {
    /// Like `origin/main`. `None` when the branch tracks nothing.
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    /// The repo has at least one remote.
    pub has_remote: bool,
}

/// What a git action did, in the server's words.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Done {
    pub message: String,
    /// After a discard: whether it can be undone.
    #[serde(default)]
    pub undo: bool,
}
