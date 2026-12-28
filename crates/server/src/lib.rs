//! The local server: the API the desktop app reads the changes, comments
//! and settings from.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use axum::middleware;

pub use background::{ServerInfo, info_file};
use state::AppState;
pub use state::Config;

mod agents;
mod api;
mod background;
#[cfg(any(feature = "github", feature = "gitlab"))]
mod clones;
mod desktop;
mod editor;
#[cfg(feature = "github")]
mod github;
mod guard;
mod inbox;
mod log_errors;
mod notify;
mod onboarding;
mod owner;
mod recent;
mod reviewed;
mod session;
mod settings;
mod state;
mod theme;
mod tutorial;
mod view;
mod watch;
mod whats_new;

/// The port the server listens on, unless the user picks one, so
/// `http://localhost:4747` stays the same between runs.
pub const DEFAULT_PORT: u16 = 4747;

/// Seconds to wait for a language server to index, unless the user picks.
pub const DEFAULT_LSP_TIMEOUT: u64 = 120;

/// The port the user picked in the settings file.
pub fn port_setting() -> Option<u16> {
    settings::read().port
}

/// Whether to use language servers, from the settings file. On unless
/// set to false.
pub fn lsp_setting() -> bool {
    settings::read().lsp != Some(false)
}

/// Seconds to wait for a language server to index, from the settings file.
pub fn lsp_timeout_setting() -> Option<u64> {
    settings::read().lsp_timeout
}

/// Whether kopling updates by itself, from the settings file. On unless
/// set to false.
pub fn auto_update_setting() -> bool {
    settings::read().auto_update != Some(false)
}

/// Opens `path` in the editor picked on the page.
pub fn open_in_editor(path: &std::path::Path) -> Result<()> {
    let dir = path.parent().context("a file in no folder")?;
    let name = path.file_name().context("a folder, not a file")?;
    editor::open(dir, std::path::Path::new(name), 1, 1)
}

/// What is wrong in the settings file, one line each.
pub fn settings_problems() -> Vec<String> {
    settings::problems()
}

/// Minutes the background server waits with no tab open before it stops.
/// None keeps it running.
pub fn idle_minutes() -> Option<u64> {
    settings::read().idle_minutes.filter(|&m| m > 0)
}

/// Saves the idle timeout. None keeps the server running. A running
/// server picks it up within a second.
pub fn set_idle_minutes(minutes: Option<u64>) -> Result<()> {
    let mut settings = settings::read();
    settings.idle_minutes = minutes.filter(|&m| m > 0);
    settings::write(&settings)
}

/// Starts the server on localhost and calls `on_ready` with its address.
/// Runs until Ctrl+C, `POST /api/server/stop`, or, in the
/// background, until no tab has been open for the idle timeout, if one is
/// set. Then it stops the language servers.
pub async fn run(config: Config, on_ready: impl FnOnce(&str)) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", config.port))
        .await
        .with_context(|| {
            format!(
                "could not listen on port {}. Pick another with --port, \
                 or with `port` in settings.json",
                config.port
            )
        })?;
    // Before any repo opens and lands in the recent list. Failing is fine:
    // the popup is a convenience.
    if let Some(dir) = kopling_dirs::state_dir() {
        if let Err(e) = whats_new::start(&dir) {
            kopling_log::warn!("couldn't check what's new: {e:#}");
        }
        if let Err(e) = onboarding::start(&dir) {
            kopling_log::warn!("couldn't set up onboarding: {e:#}");
        }
        if let Err(e) = tutorial::start(&dir) {
            kopling_log::warn!("couldn't set up the tutorial: {e:#}");
        }
    }
    let addr: SocketAddr = listener.local_addr()?;
    kopling_log::started(&format!("kopling server on port {}", addr.port()));
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let launches = match &config.range {
        Some(range) => config
            .repo_roots
            .iter()
            .map(|root| (root.clone(), range.clone()))
            .collect(),
        None => HashMap::new(),
    };
    let state = Arc::new(AppState {
        repos: Mutex::new(HashMap::new()),
        sessions: Default::default(),
        port: addr.port(),
        shutdown,
        stop,
        restarting: Default::default(),
        launches: Mutex::new(launches),
        openers: Mutex::new(HashMap::new()),
        tabs: Mutex::new(background::Tabs::new()),
        desktop: Default::default(),
        changes: watch::channel(),
        canvas_resolved: Default::default(),
        installs: Mutex::new(HashMap::new()),
        #[cfg(feature = "github")]
        github: Default::default(),
        #[cfg(feature = "gitlab")]
        gitlab_login: Default::default(),
        agents: agents::Agents::new(kopling_agents::Hosts::find()),
        config,
    });
    let app = api::router(state.clone())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            guard::check_host,
        ))
        .layer(middleware::from_fn(log_errors::log_errors))
        .with_state(state.clone());
    let info_file = state
        .config
        .background
        .then(background::info_file)
        .flatten();
    if let Some(file) = &info_file {
        background::write_info(file, &server_info(&state))?;
    }
    if state.config.background {
        tokio::spawn(background::stop_when_idle(state.clone()));
    }
    tokio::spawn(watch::run(state.clone()));
    let notifier = tokio::spawn(notify::run(state.clone()));
    on_ready(&server_url(state.port));
    let mut stopped = state.shutdown.clone();
    let stop = state.stop.clone();
    // The peer address tells `/api/session` whose connection it is.
    let app = app.into_make_service_with_connect_info::<SocketAddr>();
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = stop_signal() => {}
                _ = stopped.wait_for(|stop| *stop) => {}
            }
            let _ = stop.send(true);
        })
        .await;
    if let Some(file) = &info_file {
        background::remove_info(file, std::process::id());
    }
    // It saves what it has seen, for the next start.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), notifier).await;
    served?;
    // Dropping the pools shuts the language servers down.
    drop(state);
    Ok(())
}

/// The server's address on `port`.
pub fn server_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

fn server_info(state: &AppState) -> ServerInfo {
    ServerInfo {
        pid: std::process::id(),
        port: state.port,
        token: None,
        version: env!("CARGO_PKG_VERSION").to_string(),
        lsp: state.config.lsp,
        lsp_timeout_secs: state.config.lsp_timeout.as_secs(),
    }
}

/// Ctrl+C, or a polite `kill`. A closed terminal is ignored: the
/// background server has none, and must outlive the one that started it.
async fn stop_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut hangup)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::hangup()),
    ) else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return,
            _ = term.recv() => return,
            _ = hangup.recv() => {}
        }
    }
}
