//! The home screen: the user's GitHub repos and pull requests on every
//! host `gh` is logged in to, which of them have a copy here, and cloning.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use kopling_github::home::{self, HomePullRequest, HomeRepo, MyPullRequests, PullRequestFilters};
use kopling_github::login;
use serde::{Deserialize, Serialize};

use crate::api::respond;
use crate::github::clones;
use crate::{recent, settings};

/// Where repos are cloned: the folder the user picked last, else next to
/// the newest recent repo, else `~/repos`.
fn clone_dir() -> Option<PathBuf> {
    if let Some(dir) = settings::read().clone_dir {
        return Some(dir);
    }
    let next_to_recent = recent::read()
        .into_iter()
        .find(|p| p.is_dir())
        .and_then(|p| p.parent().map(Path::to_path_buf));
    next_to_recent.or_else(|| Some(std::env::home_dir()?.join("repos")))
}

/// The hosts to ask. None means `gh` is missing or logged out.
fn hosts() -> Result<Vec<String>> {
    let logins = login::logins();
    if !logins.installed {
        bail!("the GitHub CLI (gh) is not installed");
    }
    if logins.accounts.is_empty() {
        bail!("not logged in to GitHub");
    }
    Ok(logins.accounts.into_iter().map(|a| a.host).collect())
}

/// The open pull requests waiting for your review, on every host, with
/// their repo's copy here, as the home screen finds it, narrowed by the
/// same filters. For notifications.
pub(crate) fn review_requested() -> Result<Vec<HomePullRequest>> {
    let filters = settings::read().pull_request_filters;
    let mut all = Vec::new();
    for host in hosts()? {
        all.extend(home::review_requested(&host, &filters)?);
    }
    let wanted: Vec<_> = all
        .iter()
        .map(|pr| (pr.host.as_str(), pr.repo.as_str()))
        .collect();
    let copies = clones::local_copies(clone_dir().as_deref(), &wanted);
    for pr in &mut all {
        pr.local = clones::find(&copies, &pr.host, &pr.repo);
    }
    Ok(all)
}

pub(super) async fn repos() -> Response {
    respond(
        tokio::task::spawn_blocking(|| {
            let mut list: Vec<HomeRepo> = Vec::new();
            for host in hosts()? {
                list.extend(home::my_repos(&host)?);
            }
            let wanted: Vec<_> = list
                .iter()
                .map(|r| (r.host.as_str(), r.repo.as_str()))
                .collect();
            let copies = clones::local_copies(clone_dir().as_deref(), &wanted);
            for repo in &mut list {
                repo.local = clones::find(&copies, &repo.host, &repo.repo);
            }
            Ok(list)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

pub(super) async fn pull_requests() -> Response {
    respond(
        tokio::task::spawn_blocking(|| {
            let filters = settings::read().pull_request_filters;
            let mut all = MyPullRequests::default();
            for host in hosts()? {
                let prs = home::my_pull_requests(&host, &filters)?;
                all.review_requested.extend(prs.review_requested);
                all.authored.extend(prs.authored);
                home::add_authors(&mut all.authors, prs.authors);
            }
            let wanted: Vec<_> = all
                .review_requested
                .iter()
                .chain(&all.authored)
                .map(|pr| (pr.host.as_str(), pr.repo.as_str()))
                .collect();
            let copies = clones::local_copies(clone_dir().as_deref(), &wanted);
            for pr in all.review_requested.iter_mut().chain(&mut all.authored) {
                pr.local = clones::find(&copies, &pr.host, &pr.repo);
            }
            // Newest first, across hosts.
            all.review_requested
                .sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            all.authored.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            Ok(all)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

/// What narrows the pull requests waiting for your review.
pub(super) async fn get_filters() -> Response {
    respond(
        tokio::task::spawn_blocking(|| Ok(settings::read().pull_request_filters)).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// Saves the filters, when each login is one, and answers with them.
pub(super) async fn set_filters(Json(filters): Json<PullRequestFilters>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            filters.check()?;
            let saved = filters.clone();
            settings::update(move |s| s.pull_request_filters = filters)?;
            Ok(saved)
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// The folder repos are cloned into.
#[derive(Serialize)]
pub(crate) struct CloneDir {
    path: Option<PathBuf>,
}

pub(super) async fn get_clone_dir() -> Response {
    respond(
        tokio::task::spawn_blocking(|| Ok(CloneDir { path: clone_dir() })).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct CloneBody {
    /// Like `github.com`.
    host: String,
    /// Like `owner/repo`.
    repo: String,
    /// The folder to clone into. Remembered for next time.
    into: String,
}

/// Clones a repo and returns its folder.
pub(super) async fn clone(Json(body): Json<CloneBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let into = settings::expand(&body.into)?;
            let path = home::clone(body.host.trim(), body.repo.trim(), &into)?;
            clones::remember(&path);
            let mut settings = settings::read();
            settings.clone_dir = Some(into);
            // The clone worked; a folder that wasn't saved is only a convenience.
            if let Err(e) = settings::write(&settings) {
                kopling_log::warn!("couldn't save the clone folder: {e:#}");
            }
            Ok(path)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}
