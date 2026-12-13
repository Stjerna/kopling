//! Finding repos to open: the recent ones, and the folders on disk.

use std::path::{Path, PathBuf};

use anyhow::bail;
use axum::Json;
use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use super::respond;
use crate::{recent, settings};

#[derive(Deserialize)]
pub(super) struct RecentQuery {
    /// Every repo kept, the ones that are gone too, for the desktop
    /// app's start page. Without it, the newest few that are there.
    #[serde(default)]
    all: bool,
}

/// Repos opened before, newest first, leaving out ones that are gone.
/// With `all`, every one kept, gone or not.
pub(super) async fn recent(Query(query): Query<RecentQuery>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let list = recent::read();
            if query.all {
                return Ok(list);
            }
            let list: Vec<_> = list
                .into_iter()
                .filter(|p| p.is_dir())
                .take(recent::MAX)
                .collect();
            Ok(list)
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct ForgetBody {
    path: PathBuf,
}

/// Takes a repo off the recent list.
pub(super) async fn forget(Json(body): Json<ForgetBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || recent::forget(&body.path)).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct BrowseQuery {
    /// Folder to list. Empty or missing lists the home folder; `~` works.
    path: Option<String>,
}

#[derive(Serialize)]
struct FolderList {
    path: PathBuf,
    parent: Option<PathBuf>,
    /// True when `path` is the top of a git repo.
    repo: bool,
    folders: Vec<FolderEntry>,
}

#[derive(Serialize)]
struct FolderEntry {
    name: String,
    path: PathBuf,
    repo: bool,
}

/// Folders listed at most, so a huge folder stays quick.
const MAX_FOLDERS: usize = 2000;

/// The folders in a folder, for picking a repo. Names only, no files.
pub(super) async fn browse(Query(query): Query<BrowseQuery>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let home = std::env::home_dir();
            let asked = query.path.unwrap_or_default();
            let asked = asked.trim();
            // No path: the folder set to start in, while it is there.
            let start = settings::read()
                .repos_dir
                .filter(|dir| dir.is_dir())
                .or_else(|| home.clone());
            let path = match (asked, asked.strip_prefix("~/"), &home) {
                ("", _, _) => start.unwrap_or_default(),
                ("~", _, Some(home)) => home.clone(),
                (_, Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(asked),
            };
            if !path.is_absolute() {
                bail!("use a full path, like /home/you/code or ~/code");
            }
            let path = std::fs::canonicalize(&path)
                .map_err(|_| anyhow::anyhow!("{} does not exist", path.display()))?;
            if !path.is_dir() {
                bail!("{} is not a folder", path.display());
            }
            let is_repo = |p: &Path| p.join(".git").exists();
            let mut folders: Vec<FolderEntry> = std::fs::read_dir(&path)?
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.path().is_dir())
                .filter_map(|entry| {
                    let name = entry.file_name().into_string().ok()?;
                    // Hidden folders are rarely repos, and there are many.
                    if name.starts_with('.') {
                        return None;
                    }
                    let path = entry.path();
                    Some(FolderEntry {
                        repo: is_repo(&path),
                        name,
                        path,
                    })
                })
                .take(MAX_FOLDERS)
                .collect();
            folders.sort_by_key(|f| f.name.to_lowercase());
            Ok(FolderList {
                repo: is_repo(&path),
                parent: path.parent().map(Path::to_path_buf),
                path,
                folders,
            })
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}
