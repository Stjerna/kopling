//! The files the viewer marked as reviewed, under `/api/reviewed`. The
//! desktop app's tabs share them. See `crate::reviewed`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use serde::Deserialize;

use super::{RepoQuery, respond};
use crate::reviewed;
use crate::state::AppState;

/// The repo's marks: each path, and the hash of its diff when ticked.
pub(super) async fn get(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, _) = state.open(&at.repo)?;
            Ok(reviewed::read(&open.root))
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

#[derive(Deserialize)]
pub(super) struct ChangeBody {
    /// Marks to set, by path in the repo. `null` takes one off.
    set: BTreeMap<String, Option<String>>,
}

/// Sets or takes off marks. Answers with the repo's marks now.
pub(super) async fn change(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ChangeBody>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, _) = state.open(&at.repo)?;
            reviewed::change(&open.root, body.set)
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}
