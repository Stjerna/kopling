//! The app and `kopling`: `/api/desktop` tells the server the app is
//! here, and brings it what to open. See `handoff.rs`.

use anyhow::Result;
use serde::Deserialize;

use crate::server::Server;

/// Listens on `/api/desktop`: see [`Server::stream`].
pub fn listen(server: &Server, on_event: impl FnMut(&str, &str) -> bool) -> Result<()> {
    server.stream("/api/desktop", None, on_event)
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
