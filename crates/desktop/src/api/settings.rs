//! Settings: the plain settings in settings.json, the build's modules
//! and the GitHub login.

use anyhow::Result;
use serde_json::{Value, json};

use crate::server::Server;
use crate::settings::data::{ConfigFile, GitHubStatus, Status};

pub fn get(server: &Server) -> Result<Status> {
    server.get("/api/settings", None, "")
}

/// Sets one setting. `None` leaves it out of the file: its default.
pub fn set(server: &Server, key: &str, value: Option<Value>) -> Result<Status> {
    server.post("/api/settings", &json!({ "key": key, "value": value }))
}

/// Opens a config file in the picked editor.
pub fn open_file(server: &Server, file: ConfigFile) -> Result<()> {
    let _: Value = server.post("/api/settings/open", &json!({ "file": file.id() }))?;
    Ok(())
}

/// The build's optional modules, like `github`.
pub fn features(server: &Server) -> Result<Vec<String>> {
    server.get("/api/features", None, "")
}

/// Who is logged in to GitHub.
pub fn github(server: &Server) -> Result<GitHubStatus> {
    server.get("/api/github", None, "")
}

/// Sets one shortcut's keys. `None` leaves it out of the file: its
/// default. An empty list turns it off.
pub fn set_keys(server: &Server, action: &str, keys: Option<Vec<String>>) -> Result<Status> {
    server.post(
        "/api/settings/keys",
        &json!({ "action": action, "keys": keys }),
    )
}
