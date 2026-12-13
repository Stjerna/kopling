//! Writes every server error (5xx) to the log, so it is still there after
//! the page that showed it is gone. The error text is all the page gets:
//! the log has the method and path too, but never the query or the body
//! that was sent.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;

/// The most of an error's text that goes in the log.
const MAX_BODY: usize = 64 * 1024;

pub(crate) async fn log_errors(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let response = next.run(request).await;
    if !response.status().is_server_error() {
        return response;
    }
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, MAX_BODY).await.unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    kopling_log::error!("{method} {path}: {} {}", parts.status.as_u16(), text.trim());
    Response::from_parts(parts, Body::from(bytes))
}
