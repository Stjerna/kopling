//! Which optional modules this build has, so the UI shows only those.

use axum::response::Json;

/// Like `["github", "gitlab"]`.
pub(super) async fn list() -> Json<Vec<&'static str>> {
    Json(vec![
        #[cfg(feature = "github")]
        "github",
        #[cfg(feature = "gitlab")]
        "gitlab",
    ])
}
