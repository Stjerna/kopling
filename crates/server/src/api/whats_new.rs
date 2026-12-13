//! The "What's new" popup after an update.

use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;

use super::respond;

#[derive(Deserialize)]
pub(super) struct WhatsNewQuery {
    /// Every version, not only the ones the user has not seen.
    #[serde(default)]
    all: bool,
}

/// Changelog sections for the "What's new" popup.
pub(super) async fn unseen(Query(q): Query<WhatsNewQuery>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            if q.all {
                return Ok(crate::whats_new::all());
            }
            match kopling_dirs::state_dir() {
                Some(dir) => crate::whats_new::unseen(&dir),
                None => Ok(Vec::new()),
            }
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The user closed the popup, so it waits for the next update.
pub(super) async fn seen() -> Response {
    respond(
        tokio::task::spawn_blocking(|| match kopling_dirs::state_dir() {
            Some(dir) => crate::whats_new::mark_seen(&dir),
            None => Ok(()),
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}
