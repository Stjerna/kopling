//! The background server, as `kopling` runs see it: they check it
//! suits them, hand it repos to open, and stop it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use kopling_git::DiffRange;
use serde::{Deserialize, Serialize};

use super::desktop;
use crate::state::AppState;

#[derive(Serialize)]
pub(super) struct Status {
    version: &'static str,
    pid: u32,
    /// Tabs open now.
    tabs: usize,
    /// Repos some tab has opened, by root.
    repos: Vec<PathBuf>,
}

pub(super) async fn status(State(state): State<Arc<AppState>>) -> Json<Status> {
    let mut repos: Vec<PathBuf> = state
        .repos
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .keys()
        .cloned()
        .collect();
    repos.sort();
    Json(Status {
        version: env!("CARGO_PKG_VERSION"),
        pid: std::process::id(),
        tabs: state.tabs.lock().unwrap_or_else(|e| e.into_inner()).open,
        repos,
    })
}

#[derive(Deserialize)]
pub(super) struct Open {
    /// Repo roots. The run checked each one, and the range in it.
    repos: Vec<PathBuf>,
    range: DiffRange,
    /// The run would open the repos: the desktop app takes them when it
    /// runs. False with `--no-open`.
    #[serde(default)]
    app: bool,
    /// The pane the run came from: see [`kopling_agents::Opener`].
    #[serde(default)]
    opener: Option<kopling_agents::Opener>,
}

/// A run is about to open a tab on `repos`: they start on its range.
/// Answers whether the desktop app opened them. When it didn't, the run
/// starts the app.
pub(super) async fn open(
    State(state): State<Arc<AppState>>,
    Json(open): Json<Open>,
) -> Json<desktop::Taken> {
    {
        let mut launches = state.launches.lock().unwrap_or_else(|e| e.into_inner());
        for root in &open.repos {
            launches.insert(root.clone(), open.range.clone());
        }
    }
    remember_opener(&state, &open.repos, open.opener.clone());
    let app =
        tokio::task::spawn_blocking(move || desktop::hand_over(&state, &open.repos, open.app))
            .await
            .unwrap_or(false);
    Json(desktop::Taken { app })
}

#[derive(Deserialize)]
pub(super) struct Ready {
    /// Repo roots. The run checked each one, and the range in it.
    repos: Vec<PathBuf>,
    range: DiffRange,
    /// What to say. Without it, the summary's first line.
    #[serde(default)]
    message: Option<String>,
    /// The pane the run came from, for the tab the notification opens.
    #[serde(default)]
    opener: Option<kopling_agents::Opener>,
}

#[derive(serde::Serialize)]
pub(super) struct Notified {
    /// False when the settings turned ready notifications off.
    notified: bool,
}

/// `kopling ready`: an agent says its change in `repos` is ready for
/// review. One notification for them all; clicking it opens them on
/// `range`.
pub(super) async fn ready(
    State(state): State<Arc<AppState>>,
    Json(ready): Json<Ready>,
) -> Json<Notified> {
    {
        let mut launches = state.launches.lock().unwrap_or_else(|e| e.into_inner());
        for root in &ready.repos {
            launches.insert(root.clone(), ready.range.clone());
        }
    }
    remember_opener(&state, &ready.repos, ready.opener.clone());
    let notified = tokio::task::spawn_blocking(move || {
        crate::notify::ready(&state, &ready.repos, &ready.range, ready.message.as_deref())
    })
    .await
    .unwrap_or(false);
    Json(Notified { notified })
}

/// Keeps where `repos` were opened from, for their tabs. A run from no
/// pane forgets an older one, so it isn't used for the wrong open.
fn remember_opener(state: &AppState, repos: &[PathBuf], opener: Option<kopling_agents::Opener>) {
    let mut openers = state.openers.lock().unwrap_or_else(|e| e.into_inner());
    for root in repos {
        match &opener {
            Some(o) => drop(openers.insert(root.clone(), o.clone())),
            None => drop(openers.remove(root)),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct StopQuery {
    /// A newer version takes over: tabs wait for it instead of closing.
    #[serde(default)]
    restart: bool,
}

/// Stops the server, as Ctrl+C would. Open tabs close themselves, or
/// with `restart`, wait for the next server and reload.
pub(super) async fn stop(
    State(state): State<Arc<AppState>>,
    Query(query): Query<StopQuery>,
) -> Response {
    state.restarting.store(query.restart, Ordering::Relaxed);
    let _ = state.stop.send(true);
    StatusCode::NO_CONTENT.into_response()
}
