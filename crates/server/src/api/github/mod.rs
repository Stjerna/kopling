//! Every GitHub route: logins and the home screen's lists. All under `/api/github`. A repo's pull requests are
//! in `api/host.rs`, shared with other code hosts.

use std::sync::Arc;

use axum::Router;
use axum::routing::{get, post};

use crate::state::AppState;

mod home;
mod login;

pub(crate) use home::{authored, review_requested};

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/github", get(login::status))
        .route("/api/github/asked", post(login::mark_asked))
        .route(
            "/api/github/login",
            get(login::login_state).post(login::start_login),
        )
        .route("/api/github/login/cancel", post(login::cancel_login))
        .route("/api/github/home/repos", get(home::repos))
        .route("/api/github/home/pull-requests", get(home::pull_requests))
        .route(
            "/api/github/home/filters",
            get(home::get_filters).post(home::set_filters),
        )
        .route("/api/github/home/clone-dir", get(home::get_clone_dir))
        .route("/api/github/home/clone", post(home::clone))
}
