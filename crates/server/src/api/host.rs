//! A repo's change requests on its code host: GitHub's pull requests,
//! GitLab's merge requests. Listing and downloading them, reviews, and
//! line comments. All under `/api/host`. The repo's main remote says
//! which host answers.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use axum::routing::{get, post};
use git2::Repository;
use kopling_git::comments::{LineComment, ReactionKind};
use kopling_git::remote::main_remote;
use kopling_hosts::{CodeHost, HostKind, ReviewVerdict};
use serde::{Deserialize, Serialize};

use crate::api::git::git_action;
use crate::api::{RepoQuery, respond};
use crate::state::AppState;

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/host", get(kind))
        .route("/api/host/change-requests", get(change_requests))
        .route("/api/host/open", post(open))
        .route("/api/host/refresh", post(refresh))
        .route("/api/host/review-info", get(review_info))
        .route("/api/host/review", post(review))
        .route("/api/host/comments", get(comments))
        .route("/api/host/comment-on-line", post(comment_on_line))
        .route("/api/host/reply-to-comment", post(reply_to_comment))
        .route("/api/host/react-to-comment", post(react_to_comment))
        .route("/api/host/resolve-thread", post(resolve_thread))
        .route("/api/host/worktree", post(worktree))
        .route("/api/host/worktrees", get(worktrees))
        .route("/api/host/worktrees/remove", post(remove_worktree))
}

/// The code host the repo's main remote is on: GitLab when `glab` knows
/// its server, else by its name. `None` when it has no remote with a web
/// page.
pub(crate) fn kind_of(repo: &Repository) -> Result<Option<HostKind>> {
    let Some(remote) = main_remote(repo)? else {
        return Ok(None);
    };
    let Some(url) = remote.web_url else {
        return Ok(None);
    };
    let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    let host = rest.split('/').next().unwrap_or_default();
    #[cfg(feature = "gitlab")]
    if kopling_gitlab::login::configured_hosts()
        .iter()
        .any(|h| h.eq_ignore_ascii_case(host))
    {
        return Ok(Some(HostKind::GitLab));
    }
    Ok(Some(HostKind::of_host(host)))
}

/// The code host that answers for `repo`. GitHub when its remote has no
/// web page, as before there were others: its calls say what is missing.
/// Fails when this build leaves the host out.
pub(crate) fn host_of(repo: &Repository) -> Result<Box<dyn CodeHost>> {
    match kind_of(repo)?.unwrap_or(HostKind::GitHub) {
        #[cfg(feature = "github")]
        HostKind::GitHub => Ok(Box::new(kopling_github::host::GitHub)),
        #[cfg(feature = "gitlab")]
        HostKind::GitLab => Ok(Box::new(kopling_gitlab::host::GitLab)),
        // Reached only in builds that leave a host out.
        #[allow(unreachable_patterns)]
        other => bail!("this kopling was built without {}", other.name()),
    }
}

#[derive(Serialize)]
struct Kind {
    kind: Option<HostKind>,
}

/// Which code host the repo is on, like `{"kind": "github"}`.
async fn kind(State(state): State<Arc<AppState>>, Query(at): Query<RepoQuery>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            Ok(Kind {
                kind: kind_of(&repo)?,
            })
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// The main remote's open change requests.
async fn change_requests(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            host_of(&repo)?.change_requests(&repo)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

#[derive(Deserialize)]
struct OpenBody {
    number: u64,
    /// The branch it would merge into. Asked from the host when missing,
    /// as the home screen's list does not have it.
    base: Option<String>,
}

/// Downloads a change request and returns the range with its changes.
async fn open(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<OpenBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        let host = host_of(repo)?;
        let base = match body.base {
            Some(base) => base,
            None => host.base(repo, body.number)?,
        };
        host.open(repo, body.number, &base)
    })
    .await
}

#[derive(Deserialize)]
struct NumberBody {
    number: u64,
}

/// Downloads a change request again if new commits were pushed to it.
/// Returns its range then, else `null`.
async fn refresh(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<NumberBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        host_of(repo)?.refresh(repo, body.number)
    })
    .await
}

#[derive(Deserialize)]
struct NumberQuery {
    repo: PathBuf,
    number: u64,
}

/// A downloaded change request as the host has it now, and who is
/// logged in.
async fn review_info(
    State(state): State<Arc<AppState>>,
    Query(at): Query<NumberQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            host_of(&repo)?.review_info(&repo, at.number)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

#[derive(Deserialize)]
struct ReviewBody {
    number: u64,
    verdict: ReviewVerdict,
    #[serde(default)]
    body: String,
}

/// Approves a downloaded change request, asks for changes, or comments
/// on it.
async fn review(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ReviewBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        host_of(repo)?.review(repo, body.number, body.verdict, &body.body)
    })
    .await
}

/// The line comments on a change request, as the host has them now.
async fn comments(State(state): State<Arc<AppState>>, Query(at): Query<NumberQuery>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            host_of(&repo)?.comments(&repo, at.number)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

#[derive(Deserialize)]
struct CommentBody {
    number: u64,
    comment: LineComment,
}

/// Posts one line comment on a change request now, outside a review.
async fn comment_on_line(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<CommentBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        host_of(repo)?.comment_on_line(repo, body.number, &body.comment)
    })
    .await
}

#[derive(Deserialize)]
struct ReplyBody {
    number: u64,
    /// The thread's first comment.
    to: u64,
    body: String,
}

/// Answers a line comment on a change request.
async fn reply_to_comment(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ReplyBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        host_of(repo)?.reply(repo, body.number, body.to, &body.body)
    })
    .await
}

#[derive(Deserialize)]
struct ReactBody {
    /// The change request. GitHub doesn't need it.
    #[serde(default)]
    number: u64,
    comment: u64,
    kind: ReactionKind,
    /// False takes the reaction back.
    on: bool,
}

/// Adds the user's reaction to a line comment, or takes it back.
async fn react_to_comment(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ReactBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        host_of(repo)?.react(repo, body.number, body.comment, body.kind, body.on)
    })
    .await
}

#[derive(Deserialize)]
struct ResolveBody {
    number: u64,
    /// The thread's first comment.
    comment: u64,
    /// False opens the thread again.
    on: bool,
}

/// Marks a line comment thread resolved, or opens it again.
async fn resolve_thread(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ResolveBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        host_of(repo)?.resolve(repo, body.number, body.comment, body.on)
    })
    .await
}

/// Downloads a change request, as `open` does, and checks it out in a
/// worktree of its own: for a second one of the repo on one canvas.
/// Returns the worktree's folder and the range.
async fn worktree(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<OpenBody>,
) -> Response {
    let app = state.clone();
    git_action(state, at.repo, move |_, repo| {
        let under = worktrees_dir()?;
        let host = host_of(repo)?;
        let base = match body.base {
            Some(base) => base,
            None => host.base(repo, body.number)?,
        };
        let range = host.open(repo, body.number, &base)?;
        let stop = |root: &Path| app.distrust(root);
        kopling_hosts::worktrees::checkout(repo, host.kind(), body.number, range, &under, stop)
    })
    .await
}

/// Where change requests' worktrees are kept.
fn worktrees_dir() -> Result<PathBuf> {
    kopling_dirs::pr_worktrees_dir().context("no folder to keep worktrees in")
}

/// The change requests' worktrees kopling made, for Settings.
async fn worktrees() -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let under = worktrees_dir()?;
            Ok(kopling_hosts::worktrees::list(&under))
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
struct RemoveWorktreeBody {
    path: PathBuf,
    /// Remove it even with changes made in it.
    #[serde(default)]
    force: bool,
}

/// Removes one of the change requests' worktrees kopling made.
async fn remove_worktree(Json(body): Json<RemoveWorktreeBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let under = worktrees_dir()?;
            kopling_hosts::worktrees::remove(&under, &body.path, body.force)
        })
        .await,
        StatusCode::CONFLICT,
    )
}
