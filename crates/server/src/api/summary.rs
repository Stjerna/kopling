//! The summary of the changes a page shows, which an agent wrote with
//! `kopling summary`. Under `/api/summary`.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use kopling_summary::{Key, Store, View, diff_hash};

use super::canvas::GraphQuery;
use super::{RepoQuery, respond};
use crate::state::AppState;

/// The repo's summary of the range, or `null`.
pub(super) async fn get(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(query): Query<GraphQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let range = query.range()?;
            let (_, repo) = state.open(&at.repo)?;
            let key = Key::read(&repo, &range)?;
            let Some(summary) = Store::open()?.get(&key)? else {
                return Ok(None);
            };
            let changes = kopling_git::changes(&repo, &range)?;
            // Saved before kopling kept HEAD: once nothing is left
            // uncommitted, it was likely committed.
            if key.head.is_some() && summary.head.is_none() && changes.files.is_empty() {
                return Ok(None);
            }
            let changed: Vec<String> = changes
                .files
                .iter()
                .map(|f| f.path().to_string_lossy().into_owned())
                .collect();
            Ok(Some(View::new(
                summary,
                &diff_hash(&changes.files),
                changed.iter().map(String::as_str),
            )))
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// Removes the repo's summary of the range, to the history. The page
/// hears of it through the live stream.
pub(super) async fn clear(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(query): Query<GraphQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let range = query.range()?;
            let (_, repo) = state.open(&at.repo)?;
            let key = Key::read(&repo, &range)?;
            Ok(Store::open()?.clear(&key)?.is_some())
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}
