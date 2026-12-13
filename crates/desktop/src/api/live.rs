//! Live mode: `/api/events` sends a repo's state now, and again each
//! time it changes.

use anyhow::Result;
use serde::Deserialize;

use crate::server::{Hangup, Server};

/// A repo's state, as the server's `RepoPrint` sends it. Equal prints
/// mean nothing a diff could show has changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Print {
    /// HEAD's commit id. `None` before the first commit.
    pub head: Option<String>,
    /// Changes when any branch or tag moves.
    pub refs: String,
    /// Changes when an uncommitted file is edited, added, removed or
    /// staged.
    pub worktree: String,
}

/// Calls `on_print` with `repo`'s state when the stream opens, and each
/// time it changes, until `on_print` returns false, the server says
/// `bye`, or `hangup` hangs up. Blocks: call it off the main thread.
pub fn events(
    server: &Server,
    hangup: &Hangup,
    repo: &str,
    mut on_print: impl FnMut(Print) -> bool,
) -> Result<()> {
    server.stream_until(
        hangup,
        "/api/events",
        Some(repo),
        |event, data| match event {
            "bye" => false,
            "repo" => match serde_json::from_str::<Print>(data) {
                Ok(print) => on_print(print),
                Err(_) => true,
            },
            _ => true,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_repo_print() {
        let print: Print =
            serde_json::from_str(r#"{"repo":"/r","head":"abc","refs":"1","worktree":"2"}"#)
                .unwrap();
        assert_eq!(print.head.as_deref(), Some("abc"));
        assert_eq!(print.worktree, "2");
        let first: Print =
            serde_json::from_str(r#"{"repo":"/r","head":null,"refs":"","worktree":""}"#).unwrap();
        assert_eq!(first.head, None);
    }
}
