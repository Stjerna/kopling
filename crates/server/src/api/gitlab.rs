//! GitLab logins, through `glab`. All under `/api/gitlab`. A repo's
//! merge requests go through `/api/host`, like GitHub's pull requests.

use std::sync::Arc;

use anyhow::{Result, bail};
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{Json, Response};
use axum::routing::{get, post};
use kopling_gitlab::home;
use kopling_gitlab::login::{self, GitLabAccount};
use kopling_hosts::home::{HomePullRequest, HomeRepo, MyPullRequests, Narrow, add_authors};
use kopling_hosts::login::LoginState;
use serde::{Deserialize, Serialize};

use crate::api::respond;
use crate::clones;
use crate::state::AppState;

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/gitlab", get(status))
        .route("/api/gitlab/login", get(login_state).post(start_login))
        .route("/api/gitlab/login/cancel", post(cancel_login))
        .route("/api/gitlab/home/repos", get(repos))
        .route("/api/gitlab/home/pull-requests", get(pull_requests))
        .route("/api/gitlab/home/clone-dir", get(clone_dir))
        .route("/api/gitlab/home/clone", post(clone))
}

/// The hosts `glab` is logged in to.
#[derive(Serialize)]
struct GitLabStatus {
    /// False when the `glab` command is missing.
    installed: bool,
    accounts: Vec<GitLabAccount>,
}

async fn status() -> Response {
    respond(
        tokio::task::spawn_blocking(|| {
            let logins = login::logins();
            Ok(GitLabStatus {
                installed: logins.installed,
                accounts: logins.accounts,
            })
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
struct LoginBody {
    /// Like `gitlab.com`, or a self-hosted server.
    host: String,
}

/// The code the user enters on the website to log in.
#[derive(Serialize)]
struct LoginCode {
    host: String,
    code: String,
    /// Where to enter it.
    url: String,
}

/// Starts `glab auth login` for a host. Stops any login still running.
async fn start_login(State(state): State<Arc<AppState>>, Json(body): Json<LoginBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            // Dropping the old one stops it.
            state
                .gitlab_login
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            let login = login::start_login(body.host.trim())?;
            let code = LoginCode {
                host: login.host.clone(),
                code: login.code.clone(),
                url: login.url.clone(),
            };
            *state.gitlab_login.lock().unwrap_or_else(|e| e.into_inner()) = Some(login);
            Ok(code)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

/// Where the running login stands. Forgets it once it is over.
async fn login_state(State(state): State<Arc<AppState>>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || -> Result<LoginState> {
            let mut slot = state.gitlab_login.lock().unwrap_or_else(|e| e.into_inner());
            let Some(login) = slot.as_mut() else {
                bail!("no login is running");
            };
            let now = login.state();
            if now != LoginState::Waiting {
                slot.take();
            }
            Ok(now)
        })
        .await,
        StatusCode::CONFLICT,
    )
}

/// Stops the running login, if any.
async fn cancel_login(State(state): State<Arc<AppState>>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            state
                .gitlab_login
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            Ok(())
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The servers to ask. Fails when `glab` is missing or logged out.
fn hosts() -> Result<Vec<String>> {
    let logins = login::logins();
    if !logins.installed {
        bail!("GitLab's CLI (glab) is not installed");
    }
    if logins.accounts.is_empty() {
        bail!("not logged in to GitLab");
    }
    Ok(logins.accounts.into_iter().map(|a| a.host).collect())
}

/// What narrows the merge requests waiting for your review: the same
/// filters as GitHub's, where the build has them. "Only ones asked of
/// you" is how GitLab lists them anyway.
fn narrow() -> Narrow {
    #[cfg(feature = "github")]
    {
        let f = crate::settings::read().pull_request_filters;
        Narrow {
            hide_drafts: f.hide_drafts,
            authors: f.authors,
            hide_authors: f.hide_authors,
        }
    }
    #[cfg(not(feature = "github"))]
    Narrow::default()
}

/// Sets each one's copy here, as the home screen finds it.
fn find_copies<'a>(
    items: impl Iterator<Item = (&'a str, &'a str, &'a mut Option<std::path::PathBuf>)>,
) {
    let items: Vec<_> = items.collect();
    let wanted: Vec<(&str, &str)> = items.iter().map(|(h, r, _)| (*h, *r)).collect();
    let copies = clones::local_copies(clones::clone_dir().as_deref(), &wanted);
    for (host, repo, local) in items {
        *local = clones::find(&copies, host, repo);
    }
}

/// The merge requests waiting for your review, on every GitLab server,
/// narrowed by the filters, with their repo's copy here. For
/// notifications.
pub(crate) fn review_requested() -> Result<Vec<HomePullRequest>> {
    let narrow = narrow();
    let mut all = Vec::new();
    for host in hosts()? {
        all.extend(home::review_requested(&host, &narrow)?);
    }
    find_copies(
        all.iter_mut()
            .map(|pr| (pr.host.as_str(), pr.repo.as_str(), &mut pr.local)),
    );
    Ok(all)
}

/// Your own open merge requests on every GitLab server, with who approved
/// them or asked for changes, and their repo's copy here. For
/// notifications.
pub(crate) fn authored() -> Result<Vec<HomePullRequest>> {
    let mut all = Vec::new();
    for host in hosts()? {
        all.extend(home::authored(&host)?);
    }
    find_copies(
        all.iter_mut()
            .map(|pr| (pr.host.as_str(), pr.repo.as_str(), &mut pr.local)),
    );
    Ok(all)
}

/// Your projects on every GitLab server.
async fn repos() -> Response {
    respond(
        tokio::task::spawn_blocking(|| {
            let mut list: Vec<HomeRepo> = Vec::new();
            for host in hosts()? {
                list.extend(home::my_repos(&host)?);
            }
            find_copies(
                list.iter_mut()
                    .map(|r| (r.host.as_str(), r.repo.as_str(), &mut r.local)),
            );
            Ok(list)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

/// The merge requests waiting for your review, and yours, on every
/// GitLab server.
async fn pull_requests() -> Response {
    respond(
        tokio::task::spawn_blocking(|| {
            let narrow = narrow();
            let mut all = MyPullRequests::default();
            for host in hosts()? {
                let mrs = home::my_merge_requests(&host, &narrow)?;
                all.review_requested.extend(mrs.review_requested);
                all.authored.extend(mrs.authored);
                add_authors(&mut all.authors, mrs.authors);
            }
            find_copies(
                all.review_requested
                    .iter_mut()
                    .chain(&mut all.authored)
                    .map(|pr| (pr.host.as_str(), pr.repo.as_str(), &mut pr.local)),
            );
            all.review_requested
                .sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            all.authored.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            Ok(all)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

/// The folder projects are cloned into: the same as GitHub's.
#[derive(Serialize)]
struct CloneDir {
    path: Option<std::path::PathBuf>,
}

async fn clone_dir() -> Response {
    respond(
        tokio::task::spawn_blocking(|| {
            Ok(CloneDir {
                path: clones::clone_dir(),
            })
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
struct CloneBody {
    /// Like `gitlab.com`.
    host: String,
    /// Like `group/app`.
    repo: String,
    /// The folder to clone into. Remembered for next time.
    into: String,
}

/// Clones a project and returns its folder.
async fn clone(Json(body): Json<CloneBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let into = crate::settings::expand(&body.into)?;
            let path = home::clone(body.host.trim(), body.repo.trim(), &into)?;
            clones::remember(&path);
            // The clone worked; a folder that wasn't saved is only a
            // convenience.
            if let Err(e) = crate::settings::update(move |s| s.clone_dir = Some(into)) {
                kopling_log::warn!("couldn't save the clone folder: {e:#}");
            }
            Ok(path)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}
