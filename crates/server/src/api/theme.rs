//! Themes: the picked one, changed colors, and theme files.

use axum::http::StatusCode;
use axum::response::{Json, Response};

use super::respond;
use crate::theme;

/// The picked theme, the changed colors, and the user's theme files.
pub(super) async fn themes() -> Response {
    respond(
        tokio::task::spawn_blocking(|| Ok(theme::list())).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// Saves the picked theme and the changed colors.
pub(super) async fn choose(Json(choice): Json<theme::Choice>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || theme::choose(choice)).await,
        StatusCode::BAD_REQUEST,
    )
}

/// Saves a theme as a new theme file, and picks it.
pub(super) async fn save(Json(new): Json<theme::NewTheme>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || theme::save(new)).await,
        StatusCode::BAD_REQUEST,
    )
}
