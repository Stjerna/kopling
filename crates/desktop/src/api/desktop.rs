//! The app and `kopling`: `/api/desktop` tells the server the app is
//! here, and brings it what to open. See `handoff.rs`.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::server::Server;

/// Listens on `/api/desktop`: see [`Server::stream`].
pub fn listen(server: &Server, on_event: impl FnMut(&str, &str) -> bool) -> Result<()> {
    server.stream("/api/desktop", None, on_event)
}

/// Tells the server which notifications you read or removed, so they
/// are so after a restart too.
pub fn mark(server: &Server, ids: &[u64], mark: Mark) -> Result<()> {
    let body = serde_json::json!({ "ids": ids, "mark": mark });
    server
        .post::<serde_json::Value>("/api/desktop/notifications", &body)
        .map(|_| ())
}

/// What you did with some notifications.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Read,
    Unread,
    Remove,
}

#[derive(Deserialize)]
struct Taken {
    app: bool,
}

/// Asks the app that listens to open `repo`, or only to come to the
/// front. True when an app took it.
pub fn open(server: &Server, repo: Option<&str>) -> bool {
    let body = serde_json::json!({ "repo": repo });
    server
        .post::<Taken>("/api/desktop/open", &body)
        .is_ok_and(|t| t.app)
}
