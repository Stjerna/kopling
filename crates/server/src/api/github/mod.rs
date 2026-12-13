//! Every GitHub route: logins, a repo's pull requests, and the home
//! screen's lists. All under `/api/github`.

use std::sync::Arc;

use axum::Router;
use axum::routing::{get, post};

use crate::state::AppState;

mod home;
mod login;
mod pulls;

pub(crate) use home::review_requested;

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/github", get(login::status))
        .route("/api/github/asked", post(login::mark_asked))
        .route(
            "/api/github/login",
            get(login::login_state).post(login::start_login),
        )
        .route("/api/github/login/cancel", post(login::cancel_login))
        .route("/api/github/pull-requests", get(pulls::pull_requests))
        .route(
            "/api/github/open-pull-request",
            post(pulls::open_pull_request),
        )
        .route(
            "/api/github/pull-request-worktree",
            post(pulls::pull_request_worktree),
        )
        .route("/api/github/pr-worktrees", get(pulls::pr_worktrees))
        .route(
            "/api/github/pr-worktrees/remove",
            post(pulls::remove_pr_worktree),
        )
        .route(
            "/api/github/refresh-pull-request",
            post(pulls::refresh_pull_request),
        )
        .route(
            "/api/github/pull-request-review-info",
            get(pulls::pull_request_review_info),
        )
        .route(
            "/api/github/review-pull-request",
            post(pulls::review_pull_request),
        )
        .route(
            "/api/github/pull-request-comments",
            get(pulls::pull_request_comments),
        )
        .route("/api/github/comment-on-line", post(pulls::comment_on_line))
        .route(
            "/api/github/reply-to-comment",
            post(pulls::reply_to_comment),
        )
        .route(
            "/api/github/react-to-comment",
            post(pulls::react_to_comment),
        )
        .route("/api/github/resolve-thread", post(pulls::resolve_thread))
        .route("/api/github/home/repos", get(home::repos))
        .route("/api/github/home/pull-requests", get(home::pull_requests))
        .route(
            "/api/github/home/filters",
            get(home::get_filters).post(home::set_filters),
        )
        .route("/api/github/home/clone-dir", get(home::get_clone_dir))
        .route("/api/github/home/clone", post(home::clone))
}
