//! The plain settings in settings.json, for the Settings dialog: port,
//! idle time, updates and language servers. Under `/api/settings`. The
//! rest have their own routes, like `/api/theme`.

use std::collections::BTreeMap;

use anyhow::Context;
use axum::extract::Json;
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::respond;
use crate::settings;
use kopling_comments::prompts::{Kind, Prompts};

#[derive(Serialize)]
pub(super) struct Plain {
    key: &'static str,
    /// What the file says, or `null` when it is left out or has a mistake.
    value: Option<Value>,
    default: Value,
    /// Only a new server uses it: after `kopling stop`.
    restart: bool,
}

#[derive(Serialize)]
pub(super) struct Status {
    /// The settings file's path.
    file: Option<String>,
    /// What is wrong in it, one line each.
    problems: Vec<String>,
    settings: Vec<Plain>,
    /// Your shortcuts, each as a list of keys. The page checks them.
    keys: BTreeMap<String, Vec<String>>,
}

fn status() -> Status {
    Status {
        file: settings::path().map(|p| p.display().to_string()),
        problems: settings::problems(),
        settings: settings::PLAIN
            .iter()
            .map(|p| Plain {
                key: p.key,
                value: settings::plain_value(p.key),
                default: (p.default)(),
                restart: p.restart,
            })
            .collect(),
        keys: settings::read()
            .keys
            .iter()
            .map(|(action, keys)| (action.clone(), keys.list()))
            .collect(),
    }
}

pub(super) async fn get() -> Response {
    respond(
        tokio::task::spawn_blocking(|| Ok(status())).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct Change {
    key: String,
    /// `null` leaves it out of the file: its default.
    value: Option<Value>,
}

/// Sets one setting, or resets it, and answers with them all.
pub(super) async fn set(Json(change): Json<Change>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            settings::set_plain(&change.key, change.value)?;
            Ok(status())
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

#[derive(Deserialize)]
pub(super) struct KeysChange {
    action: String,
    /// `null` leaves it out of the file: its default. `[]` turns it off.
    keys: Option<Vec<String>>,
}

/// Sets one shortcut's keys, or resets it, and answers with all settings.
pub(super) async fn set_keys(Json(change): Json<KeysChange>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            settings::set_keys(&change.action, change.keys)?;
            Ok(status())
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// A config file the page can open.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum File {
    Settings,
    SummaryPrompt,
    CommentPrompt,
    ReplyPrompt,
}

#[derive(Deserialize)]
pub(super) struct OpenBody {
    file: File,
}

/// A prompt's file, and kopling's own to start a new one with.
fn prompt_file(kind: Kind) -> (Option<std::path::PathBuf>, String) {
    (Prompts::open().path(kind), format!("{}\n", kind.builtin()))
}

/// Opens a config file in the picked editor, so it can be changed by
/// hand. Starts an empty one when there is none.
pub(super) async fn open(Json(body): Json<OpenBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (path, empty) = match body.file {
                File::Settings => (settings::path(), "{}\n".to_string()),
                File::SummaryPrompt => prompt_file(Kind::Summary),
                File::CommentPrompt => prompt_file(Kind::Comment),
                File::ReplyPrompt => prompt_file(Kind::Reply),
            };
            let path = path.context("could not find a config folder")?;
            if !path.exists() {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(&path, empty)?;
            }
            crate::open_in_editor(&path)
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}
