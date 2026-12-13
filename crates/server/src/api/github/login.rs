//! GitHub logins, through the GitHub CLI. Pull requests and reviews only
//! show for repos on a host the user is logged in to.

use std::sync::Arc;

use anyhow::{Result, bail};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{Json, Response};
use kopling_github::login::{self, GitHubAccount, LoginState};
use serde::{Deserialize, Serialize};

use crate::api::respond;
use crate::state::AppState;

/// The hosts `gh` is logged in to, and whether the user was asked to log in.
#[derive(Serialize)]
pub(crate) struct GitHubStatus {
    /// False when the `gh` command is missing.
    installed: bool,
    accounts: Vec<GitHubAccount>,
    /// True once the user saw the first "Connect to GitHub" prompt.
    asked: bool,
}

pub(super) async fn status() -> Response {
    respond(
        tokio::task::spawn_blocking(|| {
            let logins = login::logins();
            Ok(GitHubStatus {
                installed: logins.installed,
                accounts: logins.accounts,
                // The first-run setup asks this itself.
                asked: crate::github::asked()
                    || kopling_dirs::state_dir().is_some_and(|d| !crate::onboarding::seen(&d)),
            })
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The user answered the first prompt, so it does not come back.
pub(super) async fn mark_asked() -> Response {
    respond(
        tokio::task::spawn_blocking(crate::github::mark_asked).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct LoginBody {
    /// Like `github.com`, or a GitHub Enterprise server.
    host: String,
}

/// The code the user enters on the website to log in.
#[derive(Serialize)]
pub(crate) struct LoginCode {
    host: String,
    /// Like `F465-FE52`.
    code: String,
    /// Where to enter it.
    url: String,
}

/// Starts `gh auth login` for a host. Stops any login still running.
pub(super) async fn start_login(
    State(state): State<Arc<AppState>>,
    Json(body): Json<LoginBody>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            // Dropping the old one stops it.
            state
                .github
                .login
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            let login = login::start_login(body.host.trim())?;
            let code = LoginCode {
                host: login.host.clone(),
                code: login.code.clone(),
                url: login.url.clone(),
            };
            *state.github.login.lock().unwrap_or_else(|e| e.into_inner()) = Some(login);
            Ok(code)
        })
        .await,
        StatusCode::BAD_GATEWAY,
    )
}

/// Where the running login stands. Forgets it once it is over.
pub(super) async fn login_state(State(state): State<Arc<AppState>>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || -> Result<LoginState> {
            let mut slot = state.github.login.lock().unwrap_or_else(|e| e.into_inner());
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
pub(super) async fn cancel_login(State(state): State<Arc<AppState>>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            state
                .github
                .login
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            Ok(())
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}
