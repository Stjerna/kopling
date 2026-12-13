//! Keeps other websites out: requests must name this server, come from
//! its own page, and carry a session token.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::session;
use crate::state::AppState;

/// Header programs send their session token in. Tabs use a cookie.
const TOKEN_HEADER: &str = "x-canvas-token";

/// Only answers requests addressed to this server by name. This stops DNS
/// rebinding, where a website points its own domain at 127.0.0.1.
pub(crate) async fn check_host(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    let port = state.port;
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    match host {
        Some(host) if allowed.iter().any(|a| a == host) => next.run(request).await,
        _ => (StatusCode::FORBIDDEN, "unexpected Host header").into_response(),
    }
}

/// Only answers our own page, or programs that aren't browsers. Browsers
/// say which site sent a request, and websites can't change that. Other
/// localhost ports count as another site: they might be anyone's.
pub(crate) async fn check_origin(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Response {
    let header = |name: &str| headers.get(name).and_then(|h| h.to_str().ok());
    // `none` is a URL typed in the address bar.
    let site_ok = header("sec-fetch-site").is_none_or(|s| s == "same-origin" || s == "none");
    // For older browsers, which don't send `sec-fetch-site`.
    let port = state.port;
    let ours = [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
    ];
    let origin_ok = header(header::ORIGIN.as_str()).is_none_or(|o| ours.iter().any(|a| a == o));
    if site_ok && origin_ok {
        next.run(request).await
    } else {
        (StatusCode::FORBIDDEN, "request from another website").into_response()
    }
}

/// Checks the session token, from the header or from the tab's cookie.
pub(crate) async fn check_token(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Response {
    let header = headers.get(TOKEN_HEADER).and_then(|h| h.to_str().ok());
    let cookie = format!("{}=", session::cookie_name(state.port));
    let cookie = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(cookie.as_str()));
    if header
        .or(cookie)
        .is_some_and(|token| state.sessions.valid(token))
    {
        next.run(request).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            "no session: start one at /api/session",
        )
            .into_response()
    }
}
