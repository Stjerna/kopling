//! Picking an editor, and opening files in it.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use serde::Deserialize;

use super::{RepoQuery, respond};
use crate::editor;
use crate::state::AppState;

/// The editors the user can pick from, and the one they picked.
pub(super) async fn editors() -> Response {
    respond(
        tokio::task::spawn_blocking(|| Ok(editor::list())).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// Saves the editor the user picked.
pub(super) async fn choose(Json(choice): Json<editor::Choice>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || editor::choose(choice)).await,
        StatusCode::BAD_REQUEST,
    )
}

#[derive(Deserialize)]
pub(super) struct OpenBody {
    /// Relative to the repo root.
    path: PathBuf,
    /// From 1.
    #[serde(default)]
    line: u32,
    #[serde(default)]
    column: u32,
}

/// Opens a file from the repo, as it is on disk, in the picked editor.
pub(super) async fn open(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<OpenBody>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, _) = state.open(&at.repo)?;
            editor::open(&open.root, &body.path, body.line, body.column)?;
            Ok(())
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}
