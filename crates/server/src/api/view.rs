//! How the page looks, saved in the settings file.

use axum::http::StatusCode;
use axum::response::{Json, Response};

use super::respond;
use crate::view;

/// The saved view. The page has it inside it; the desktop app asks.
pub(super) async fn get() -> Response {
    respond(
        tokio::task::spawn_blocking(|| Ok(crate::settings::read().view)).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// Saves what the page changed about how it looks.
pub(super) async fn change(Json(change): Json<view::Change>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || view::change(change)).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}
