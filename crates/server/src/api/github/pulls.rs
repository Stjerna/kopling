//! A repo's pull requests: listing and downloading them, reviews, and
//! line comments.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use kopling_git::comments::{LineComment, ReactionKind};
use kopling_github::comments;
use kopling_github::pulls::{self, ReviewVerdict};
use serde::Deserialize;

use crate::api::git::git_action;
use crate::api::{RepoQuery, respond};
use crate::state::AppState;

/// The main remote's open pull requests, from the GitHub CLI.
pub(super) async fn pull_requests(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            pulls::pull_requests(&repo)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

#[derive(Deserialize)]
pub(super) struct PullRequestBody {
    number: u64,
    /// The branch it would merge into. Asked from GitHub when missing,
    /// as the home screen's list does not have it.
    base: Option<String>,
}

/// Downloads a pull request and returns the range with its changes.
pub(super) async fn open_pull_request(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<PullRequestBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        let base = match body.base {
            Some(base) => base,
            None => pulls::pull_request_base(repo, body.number)?,
        };
        pulls::open_pull_request(repo, body.number, &base)
    })
    .await
}

/// Downloads a pull request, as `open_pull_request` does, and checks it
/// out in a worktree of its own: for a second pull request of the repo on
/// one canvas. Returns the worktree's folder and the range.
pub(super) async fn pull_request_worktree(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<PullRequestBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        let under = worktrees_dir()?;
        let base = match body.base {
            Some(base) => base,
            None => pulls::pull_request_base(repo, body.number)?,
        };
        kopling_github::worktrees::pull_request_worktree(repo, body.number, &base, &under)
    })
    .await
}

/// Where pull requests' worktrees are kept.
fn worktrees_dir() -> anyhow::Result<PathBuf> {
    match kopling_dirs::data_dir() {
        Some(data) => Ok(data.join("pr-worktrees")),
        None => anyhow::bail!("no folder to keep worktrees in"),
    }
}

/// The pull requests' worktrees kopling made, for Settings.
pub(super) async fn pr_worktrees() -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let under = worktrees_dir()?;
            Ok(kopling_github::worktrees::list(&under))
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct RemoveWorktreeBody {
    path: PathBuf,
    /// Remove it even with changes made in it.
    #[serde(default)]
    force: bool,
}

/// Removes one of the pull requests' worktrees kopling made.
pub(super) async fn remove_pr_worktree(Json(body): Json<RemoveWorktreeBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let under = worktrees_dir()?;
            kopling_github::worktrees::remove(&under, &body.path, body.force)
        })
        .await,
        StatusCode::CONFLICT,
    )
}

#[derive(Deserialize)]
pub(super) struct RefreshBody {
    number: u64,
}

/// Downloads a pull request again if new commits were pushed to it.
/// Returns its range then, else `null`.
pub(super) async fn refresh_pull_request(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<RefreshBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        pulls::refresh_pull_request(repo, body.number)
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct ReviewInfoQuery {
    repo: PathBuf,
    number: u64,
}

/// A downloaded pull request as GitHub has it now, and who is logged in.
pub(super) async fn pull_request_review_info(
    State(state): State<Arc<AppState>>,
    Query(at): Query<ReviewInfoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            pulls::pull_request_review_info(&repo, at.number)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

#[derive(Deserialize)]
pub(super) struct ReviewBody {
    number: u64,
    verdict: ReviewVerdict,
    #[serde(default)]
    body: String,
}

/// Approves a downloaded pull request, asks for changes, or comments on it.
pub(super) async fn review_pull_request(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ReviewBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        pulls::review_pull_request(repo, body.number, body.verdict, &body.body)
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct CommentsQuery {
    repo: PathBuf,
    number: u64,
}

/// The line comments on a pull request, as GitHub has them now.
pub(super) async fn pull_request_comments(
    State(state): State<Arc<AppState>>,
    Query(at): Query<CommentsQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            comments::pull_request_comments(&repo, at.number)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

#[derive(Deserialize)]
pub(super) struct CommentBody {
    number: u64,
    comment: LineComment,
}

/// Posts one line comment on a pull request now, outside a review.
pub(super) async fn comment_on_line(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<CommentBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        comments::comment_on_line(repo, body.number, &body.comment)
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct ReplyBody {
    number: u64,
    /// The thread's first comment.
    to: u64,
    body: String,
}

/// Answers a line comment on a pull request.
pub(super) async fn reply_to_comment(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ReplyBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        comments::reply_to_comment(repo, body.number, body.to, &body.body)
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct ReactBody {
    comment: u64,
    kind: ReactionKind,
    /// False takes the reaction back.
    on: bool,
}

/// Adds the user's reaction to a line comment, or takes it back.
pub(super) async fn react_to_comment(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ReactBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        comments::react_to_comment(repo, body.comment, body.kind, body.on)
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct ResolveBody {
    number: u64,
    /// The thread's first comment.
    comment: u64,
    /// False opens the thread again.
    on: bool,
}

/// Marks a line comment thread on a pull request resolved, or opens it again.
pub(super) async fn resolve_thread(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<ResolveBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        comments::resolve_thread(repo, body.number, body.comment, body.on)
    })
    .await
}
