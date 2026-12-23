//! The one route that needs no token: it hands one out, to programs of the
//! user running the server.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use serde::Serialize;

use crate::state::AppState;

#[derive(Serialize)]
pub(super) struct Session {
    /// For the `x-canvas-token` header.
    token: String,
}

/// Starts a session, if the connection comes from the user running the
/// server.
pub(super) async fn start(
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Response {
    let server = SocketAddr::from((Ipv4Addr::LOCALHOST, state.port));
    let ours = tokio::task::spawn_blocking(move || crate::owner::same_user(peer, server)).await;
    let refused = match ours {
        Ok(Ok(true)) => None,
        Ok(Ok(false)) => Some("only the user who started kopling can open it".to_string()),
        Ok(Err(e)) => Some(format!("could not check who opened the canvas: {e:#}")),
        Err(e) => Some(e.to_string()),
    };
    if let Some(why) = refused {
        return (StatusCode::FORBIDDEN, why).into_response();
    }
    match state.sessions.start() {
        Ok(token) => Json(Session { token }).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response(),
    }
}
