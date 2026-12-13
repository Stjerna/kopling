//! The tutorial: whether to offer it, and its demo repos.

use anyhow::Result;
use axum::Json;
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use super::respond;
use crate::tutorial::{self, Demo};

#[derive(Serialize)]
pub(super) struct Status {
    /// The user was offered the tour already.
    asked: bool,
}

pub(super) async fn status() -> Response {
    respond(
        tokio::task::spawn_blocking(|| -> Result<Status> {
            // The first-run setup asks this itself.
            let asked = kopling_dirs::state_dir()
                .is_none_or(|dir| tutorial::asked(&dir) || !crate::onboarding::seen(&dir));
            Ok(Status { asked })
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The user took the tour or said "Not now": don't offer it again.
pub(super) async fn seen() -> Response {
    respond(
        tokio::task::spawn_blocking(|| match kopling_dirs::state_dir() {
            Some(dir) => tutorial::mark_asked(&dir),
            None => Ok(()),
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct StartBody {
    demo: Demo,
}

/// Builds a demo afresh and returns its repos, to open in a tab.
pub(super) async fn start(Json(body): Json<StartBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || tutorial::build(body.demo)).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// Changes a demo file, for the live step.
pub(super) async fn touch() -> Response {
    respond(
        tokio::task::spawn_blocking(tutorial::touch).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}
