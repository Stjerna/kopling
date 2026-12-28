//! The HTTP API the UI calls. Each file holds one group of routes and
//! stays thin: the work happens in the crates and modules it calls.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use axum::Router;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};

use crate::guard;
use crate::state::AppState;

pub(crate) use comments::AUTHOR;
/// The change requests waiting for your review, on each code host the
/// build has, apart: one host failing leaves the other's alone.
#[cfg(any(feature = "github", feature = "gitlab"))]
pub(crate) fn review_requested() -> ByHost {
    vec![
        #[cfg(feature = "github")]
        (kopling_hosts::HostKind::GitHub, github::review_requested()),
        #[cfg(feature = "gitlab")]
        (kopling_hosts::HostKind::GitLab, gitlab::review_requested()),
    ]
}
/// Your own open change requests, with their reviews, the same way.
#[cfg(any(feature = "github", feature = "gitlab"))]
pub(crate) fn authored() -> ByHost {
    vec![
        #[cfg(feature = "github")]
        (kopling_hosts::HostKind::GitHub, github::authored()),
        #[cfg(feature = "gitlab")]
        (kopling_hosts::HostKind::GitLab, gitlab::authored()),
    ]
}
/// Each code host's change requests, or why it has none.
#[cfg(any(feature = "github", feature = "gitlab"))]
type ByHost = Vec<(
    kopling_hosts::HostKind,
    Result<Vec<kopling_hosts::home::HomePullRequest>>,
)>;
pub(crate) use lsp::InstallState;

mod agents;
mod canvas;
mod comments;
mod desktop;
mod editor;
mod features;
mod git;
#[cfg(feature = "github")]
mod github;
#[cfg(feature = "gitlab")]
mod gitlab;
mod host;
mod live;
mod lsp;
mod onboarding;
mod picker;
mod prompts;
mod reviewed;
mod server;
mod session;
mod settings;
mod summary;
mod theme;
mod tutorial;
mod view;
mod whats_new;

/// Every route, behind the origin check. All but `/api/session` need a
/// session token too.
pub(crate) fn router(state: Arc<AppState>) -> Router<Arc<AppState>> {
    let routes = Router::new()
        .route("/api/repo", get(canvas::repo_info))
        .route("/api/graph", get(canvas::graph))
        .route("/api/commits", get(canvas::commits))
        .route("/api/history", get(canvas::history))
        .route("/api/history/search", get(canvas::history_search))
        .route("/api/snippets", get(canvas::snippets))
        .route("/api/blame", get(canvas::blame))
        .route("/api/references", get(canvas::references))
        .route("/api/definitions", get(canvas::definitions))
        .route("/api/events", get(live::events))
        .route("/api/comments", get(comments::list))
        .route("/api/comments/add", post(comments::add))
        .route("/api/comments/reply", post(comments::reply))
        .route("/api/comments/edit", post(comments::edit))
        .route("/api/comments/delete", post(comments::delete))
        .route("/api/comments/resolve", post(comments::resolve))
        .route("/api/agents", get(agents::list))
        .route("/api/agents/send", post(agents::send))
        .route("/api/agents/summary", post(agents::summary))
        .route("/api/agents/sends", get(agents::sends))
        .route("/api/agents/stop", post(agents::stop))
        .route("/api/agents/start", post(agents::start))
        .route("/api/summary", get(summary::get))
        .route("/api/summary/clear", post(summary::clear))
        .route("/api/lsp/plan", get(lsp::install_plan))
        .route("/api/lsp/install", post(lsp::install))
        .route("/api/lsp/installs", get(lsp::installs))
        .route("/api/lsp/trust", post(lsp::trust))
        .route("/api/recent", get(picker::recent))
        .route("/api/recent/forget", post(picker::forget))
        .route("/api/browse", get(picker::browse))
        .route("/api/git/fetch", post(git::fetch))
        .route("/api/git/worktrees", get(git::worktrees))
        .route("/api/git/pull", post(git::pull))
        .route("/api/git/push", post(git::push))
        .route("/api/git/commit", post(git::commit))
        .route("/api/git/discard", post(git::discard))
        .route("/api/git/undo-discard", post(git::undo_discard))
        .route("/api/editors", get(editor::editors))
        .route("/api/editor", post(editor::choose))
        .route("/api/open", post(editor::open))
        .route("/api/theme", get(theme::themes).post(theme::choose))
        .route("/api/theme/save", post(theme::save))
        .route("/api/view", get(view::get).post(view::change))
        .route("/api/reviewed", get(reviewed::get).post(reviewed::change))
        .route("/api/settings", get(settings::get).post(settings::set))
        .route("/api/settings/open", post(settings::open))
        .route("/api/settings/keys", post(settings::set_keys))
        .route("/api/agent-prompts", get(prompts::get).post(prompts::set))
        .route("/api/whats-new", get(whats_new::unseen))
        .route("/api/whats-new/seen", post(whats_new::seen))
        .route("/api/tutorial", get(tutorial::status))
        .route("/api/tutorial/seen", post(tutorial::seen))
        .route("/api/tutorial/start", post(tutorial::start))
        .route("/api/tutorial/touch", post(tutorial::touch))
        .route("/api/onboarding", get(onboarding::status))
        .route("/api/onboarding/seen", post(onboarding::seen))
        .route(
            "/api/onboarding/agents-offered",
            post(onboarding::agents_offered),
        )
        .route("/api/agent-setup", get(onboarding::agent_tools))
        .route("/api/agent-setup/plan", post(onboarding::agent_plan))
        .route("/api/agent-setup/run", post(onboarding::agent_run))
        .route("/api/server", get(server::status))
        .route("/api/server/open", post(server::open))
        .route("/api/server/ready", post(server::ready))
        .route("/api/server/stop", post(server::stop))
        .route("/api/desktop", get(desktop::listen))
        .route("/api/desktop/open", post(desktop::open))
        .route("/api/desktop/pulls", post(desktop::pulls))
        .route("/api/desktop/notifications", post(desktop::mark))
        .route("/api/features", get(features::list));
    let routes = routes.merge(host::routes());
    #[cfg(feature = "gitlab")]
    let routes = routes.merge(gitlab::routes());
    #[cfg(feature = "github")]
    let routes = routes.merge(github::routes());
    routes
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            guard::check_token,
        ))
        .route("/api/session", post(session::start))
        .route_layer(middleware::from_fn_with_state(state, guard::check_origin))
}

/// Which repo a request is about: any path inside it.
#[derive(Deserialize)]
pub(crate) struct RepoQuery {
    pub(crate) repo: PathBuf,
}

/// JSON on success. Errors become `status` with the message as the body.
pub(crate) fn respond<T: Serialize>(
    result: Result<Result<T>, tokio::task::JoinError>,
    status: StatusCode,
) -> Response {
    match result {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(e)) => (status, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}
