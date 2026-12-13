//! Line comments kopling keeps itself, on any range: the canvas lists,
//! writes and resolves them here; the desktop app sends them to agents
//! with `/api/agents`. All
//! under `/api/comments`.

use std::sync::Arc;

use anyhow::Result;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use git2::Repository;
use kopling_comments::{Filter, NewComment, Source, Store};
use kopling_git::DiffRange;
use kopling_git::comments::LineComment;
use serde::Deserialize;

use super::{RepoQuery, respond};
use crate::state::AppState;

/// Who comments from the canvas, in the store.
pub(crate) const AUTHOR: &str = "you";

#[derive(Deserialize)]
pub(super) struct ListQuery {
    repo: std::path::PathBuf,
    /// Threads on the whole change too. The desktop app asks for them.
    #[serde(default)]
    all: bool,
}

/// Every thread in the repo, read or not, oldest first. Not the ones on
/// uncommitted changes since committed: the store still has them.
pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    Query(at): Query<ListQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, repo) = state.open(&at.repo)?;
            let filter = Filter {
                repos: vec![open.root.clone()],
                ..Filter::default()
            };
            let mut threads = Store::open()?.list(&filter)?;
            if !at.all {
                threads.retain(|t| t.root().scope.is_line());
            }
            let head = kopling_git::head_id(&repo)?;
            let uncommitted = DiffRange::Uncommitted.label();
            let dirty = kopling_git::is_dirty(&repo)?;
            threads.retain(|t| {
                let root = t.root();
                match &root.head {
                    Some(on) => Some(on) == head.as_ref(),
                    // Saved before kopling kept HEAD: kept while there
                    // are changes.
                    None => dirty || !root.range.eq_ignore_ascii_case(&uncommitted),
                }
            });
            Ok(threads)
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct AddBody {
    /// The range the page shows, to save the code around the line.
    range: DiffRange,
    /// The range as the page names it, like "PR #7".
    label: String,
    comment: LineComment,
}

/// Adds a comment, with the diff lines around it.
pub(super) async fn add(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<AddBody>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, repo) = state.open(&at.repo)?;
            let changes = kopling_git::changes(&repo, &body.range)?;
            let context = changes
                .files
                .iter()
                .find(|f| on_file(f, &body.comment.path))
                .map(|f| {
                    kopling_comments::context::context(
                        &f.hunks,
                        body.comment.line,
                        body.comment.side,
                    )
                })
                .unwrap_or_default();
            let head = match body.range {
                DiffRange::Uncommitted => kopling_git::head_id(&repo)?,
                _ => None,
            };
            Store::open()?.add(NewComment {
                repo: open.root.clone(),
                remote: remote_url(&repo),
                range: body.label,
                head,
                at: body.comment,
                context,
                author: AUTHOR.to_string(),
            })
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// Whether a comment on `path` is on this file: its new path, or its old
/// one when it was removed.
pub(super) fn on_file(file: &kopling_git::FileChange, path: &str) -> bool {
    let is =
        |p: &Option<std::path::PathBuf>| p.as_deref().is_some_and(|p| p.to_str() == Some(path));
    is(&file.new_path) || (file.new_path.is_none() && is(&file.old_path))
}

/// The main remote's URL, stored to match a moved repo later.
pub(super) fn remote_url(repo: &Repository) -> Option<String> {
    let remote = kopling_git::remote::main_remote(repo).ok()??;
    repo.find_remote(&remote.name)
        .ok()?
        .url()
        .ok()
        .map(str::to_string)
}

#[derive(Deserialize)]
pub(super) struct ReplyBody {
    to: u64,
    body: String,
}

pub(super) async fn reply(Json(body): Json<ReplyBody>) -> Response {
    store_call(move |store| store.reply(body.to, AUTHOR, &body.body, Source::Canvas)).await
}

#[derive(Deserialize)]
pub(super) struct EditBody {
    id: u64,
    body: String,
}

pub(super) async fn edit(Json(body): Json<EditBody>) -> Response {
    store_call(move |store| store.edit(body.id, &body.body)).await
}

#[derive(Deserialize)]
pub(super) struct IdBody {
    id: u64,
}

/// Deletes a comment: on a first comment, its whole thread.
pub(super) async fn delete(Json(body): Json<IdBody>) -> Response {
    store_call(move |store| store.delete(body.id)).await
}

#[derive(Deserialize)]
pub(super) struct ResolveBody {
    id: u64,
    resolved: bool,
}

pub(super) async fn resolve(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ResolveBody>,
) -> Response {
    store_call(move |store| {
        if body.resolved {
            // Before the file changes, so the notifier knows it was you.
            let root = store.thread(body.id)?.root().id;
            let mut by_canvas = state
                .canvas_resolved
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            by_canvas.insert(root);
        }
        store.resolve(body.id, body.resolved, Source::Canvas)
    })
    .await
}

async fn store_call<T: serde::Serialize + Send + 'static>(
    f: impl FnOnce(&Store) -> Result<T> + Send + 'static,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || f(&Store::open()?)).await,
        StatusCode::BAD_REQUEST,
    )
}
