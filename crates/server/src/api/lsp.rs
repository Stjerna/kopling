//! Installing a missing language server from the page. The install runs
//! on its own thread; the page polls for how far it got.

use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use kopling_lsp::Language;
use kopling_lsp::{InstallPlan, InstallStep};
use serde::{Deserialize, Serialize};

use super::{RepoQuery, respond};
use crate::state::AppState;

#[derive(Deserialize)]
pub(super) struct LanguageQuery {
    /// A language family, as the server statuses name it, like "Python".
    language: String,
}

/// Where an install stands.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum InstallState {
    Running { step: Option<InstallStep> },
    Done,
    Failed { error: String },
}

#[derive(Serialize)]
pub(crate) struct ServerInstall {
    language: &'static str,
    #[serde(flatten)]
    state: InstallState,
}

fn language(name: &str) -> Result<Language> {
    kopling_lsp::find_language(name).with_context(|| format!("no language server for {name}"))
}

fn plan(state: &AppState, name: &str) -> Result<InstallPlan> {
    let family = language(name)?;
    if !state.config.lsp {
        anyhow::bail!("language servers are off (--no-lsp)");
    }
    kopling_lsp::install_plan(family)
        .with_context(|| format!("kopling can't install a {name} server here"))
}

/// What installing the language's server would download, to ask first.
pub(super) async fn install_plan(
    State(state): State<Arc<AppState>>,
    Query(query): Query<LanguageQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || plan(&state, &query.language)).await,
        StatusCode::NOT_FOUND,
    )
}

/// Starts installing the language's server, unless it is already
/// installing.
pub(super) async fn install(
    State(state): State<Arc<AppState>>,
    Json(query): Json<LanguageQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let plan = plan(&state, &query.language)?;
            let family = language(&query.language)?;
            {
                let mut installs = state.installs.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(InstallState::Running { .. }) = installs.get(plan.language) {
                    return Ok(plan);
                }
                installs.insert(plan.language, InstallState::Running { step: None });
            }
            let job = state.clone();
            std::thread::spawn(move || run(&job, family));
            Ok(plan)
        })
        .await,
        StatusCode::CONFLICT,
    )
}

/// Turns language servers on for a pull request's worktree, until kopling
/// stops or the worktree gets newer commits. They are off there, as they
/// can run its code.
pub(super) async fn trust(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, _) = state.open(&at.repo)?;
            let mut pool = open.pool.lock().unwrap_or_else(|e| e.into_inner());
            pool.trust();
            Ok(serde_json::json!({}))
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// Every install since the server started, and how far it got.
pub(super) async fn installs(State(state): State<Arc<AppState>>) -> Json<Vec<ServerInstall>> {
    let installs = state.installs.lock().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<ServerInstall> = installs
        .iter()
        .map(|(&language, state)| ServerInstall {
            language,
            state: state.clone(),
        })
        .collect();
    out.sort_by_key(|install| install.language);
    Json(out)
}

fn run(state: &AppState, family: Language) {
    let name = family.family_name();
    let set = |now: InstallState| {
        state
            .installs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name, now);
    };
    let result = kopling_lsp::install(family, |step| {
        set(InstallState::Running { step: Some(step) })
    });
    match result {
        Ok(_) => {
            // Each repo starts the new server on its next link check.
            let repos: Vec<_> = state
                .repos
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .values()
                .cloned()
                .collect();
            for repo in repos {
                repo.pool
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .forget(family);
            }
            set(InstallState::Done);
        }
        Err(e) => set(InstallState::Failed {
            error: format!("{e:#}"),
        }),
    }
}
