//! Git actions and worktrees.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Result, bail};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use git2::Repository;
use kopling_git::actions::Outcome;
use serde::{Deserialize, Serialize};

use super::{RepoQuery, respond};
use crate::state::{AppState, OpenRepo};

/// Runs a git action on the repo, one at a time per repo.
pub(super) async fn git_action<T: Serialize + Send + 'static>(
    state: Arc<AppState>,
    path: PathBuf,
    action: impl FnOnce(&OpenRepo, &Repository) -> Result<T> + Send + 'static,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, repo) = state.open(&path)?;
            let Ok(_busy) = open.busy.try_lock() else {
                bail!("another git action is still running in this repo");
            };
            action(&open, &repo)
        })
        .await,
        StatusCode::CONFLICT,
    )
}

pub(super) async fn fetch(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    git_action(state, at.repo, |_, repo| kopling_git::actions::fetch(repo)).await
}

pub(super) async fn pull(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    git_action(state, at.repo, |_, repo| kopling_git::actions::pull(repo)).await
}

pub(super) async fn push(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    git_action(state, at.repo, |_, repo| kopling_git::actions::push(repo)).await
}

/// The repo's worktrees, the main checkout first.
pub(super) async fn worktrees(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            kopling_git::worktree::worktrees(&repo)
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct CommitBody {
    /// Relative to the repo root.
    paths: Vec<PathBuf>,
    message: String,
}

/// Commits the given files as they are on disk.
pub(super) async fn commit(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<CommitBody>,
) -> Response {
    git_action(state, at.repo, move |_, repo| {
        kopling_git::actions::commit(repo, &body.paths, &body.message)
    })
    .await
}

#[derive(Deserialize)]
pub(super) struct PathsBody {
    /// Relative to the repo root.
    paths: Vec<PathBuf>,
}

#[derive(Serialize)]
struct Discarded {
    #[serde(flatten)]
    outcome: Outcome,
    /// True when the discard can be undone.
    undo: bool,
}

/// Throws away uncommitted changes to the given files, keeping a copy to undo.
pub(super) async fn discard(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<PathsBody>,
) -> Response {
    git_action(state, at.repo, move |open, repo| {
        let (outcome, backup) = kopling_git::actions::discard(repo, &body.paths)?;
        let undo = backup.is_some();
        *open.backup.lock().unwrap_or_else(|e| e.into_inner()) = backup;
        Ok(Discarded { outcome, undo })
    })
    .await
}

/// Puts back the files the last discard threw away.
pub(super) async fn undo_discard(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    git_action(state, at.repo, |open, _| {
        let Some(backup) = open.backup.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            bail!("there is no discard to undo");
        };
        backup.restore()
    })
    .await
}
