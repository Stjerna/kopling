//! Running in the background, like tmux: one server per user, which each
//! `kopling` run finds and reuses. It says where it is in a file,
//! and keeps running until `kopling stop`, unless the user sets a time
//! to stop after the last tab closes.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

/// What a run needs to reach the background server, and to tell whether
/// it suits the run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub pid: u32,
    pub port: u16,
    /// The token requests carry. Older servers wrote theirs here.
    /// Newer ones hand one out at `/api/session`, and runs keep it here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub version: String,
    pub lsp: bool,
    pub lsp_timeout_secs: u64,
}

/// Where the background server writes its [`ServerInfo`].
pub fn info_file() -> Option<PathBuf> {
    Some(kopling_dirs::state_dir()?.join("server.json"))
}

/// Writes `info` so only this user can read it. Writes a temp file first,
/// so readers never see half of it.
pub(crate) fn write_info(file: &Path, info: &ServerInfo) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = file.with_extension("json.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options
        .open(&temp)
        .with_context(|| format!("could not write {}", temp.display()))?;
    std::io::Write::write_all(&mut out, &serde_json::to_vec_pretty(info)?)?;
    std::fs::rename(&temp, file)?;
    Ok(())
}

/// Removes the file, unless a newer server has written its own since.
pub(crate) fn remove_info(file: &Path, pid: u32) {
    let ours = std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<ServerInfo>(&bytes).ok())
        .is_some_and(|info| info.pid == pid);
    if ours {
        let _ = std::fs::remove_file(file);
    }
}

/// How long the server waits with no tab open before it stops. `None`,
/// the default, never stops. `idle_minutes` in the settings file sets it,
/// and 0 means never. KOPLING_IDLE_SECS overrides it, for tests.
fn idle_timeout() -> Option<Duration> {
    if let Some(secs) = std::env::var("KOPLING_IDLE_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        return (secs > 0).then(|| Duration::from_secs(secs));
    }
    let minutes = crate::settings::read().idle_minutes?;
    (minutes > 0).then(|| Duration::from_secs(minutes * 60))
}

/// Open tabs, counted by their event streams.
pub(crate) struct Tabs {
    pub(crate) open: usize,
    /// When the last tab closed, or when the server started.
    idle_since: Instant,
}

impl Tabs {
    pub(crate) fn new() -> Tabs {
        Tabs {
            open: 0,
            idle_since: Instant::now(),
        }
    }
}

/// Counts one tab while it lives. Each event stream holds one.
pub(crate) struct TabGuard(Arc<AppState>);

impl TabGuard {
    pub(crate) fn new(state: Arc<AppState>) -> TabGuard {
        state.tabs.lock().unwrap_or_else(|e| e.into_inner()).open += 1;
        TabGuard(state)
    }
}

impl Drop for TabGuard {
    fn drop(&mut self) {
        let mut tabs = self.0.tabs.lock().unwrap_or_else(|e| e.into_inner());
        tabs.open -= 1;
        if tabs.open == 0 {
            tabs.idle_since = Instant::now();
        }
    }
}

/// Stops the server once no tab has been open for the idle timeout, and no
/// language server install is running. It reads the timeout each time, so
/// `kopling idle-timeout` applies to a running server.
pub(crate) async fn stop_when_idle(state: Arc<AppState>) {
    let mut every = tokio::time::interval(Duration::from_secs(1));
    let mut shutdown = state.shutdown.clone();
    loop {
        tokio::select! {
            _ = every.tick() => {}
            // Let go of the state, so the language servers stop.
            _ = shutdown.wait_for(|stop| *stop) => return,
        }
        let Some(timeout) = idle_timeout() else {
            continue;
        };
        let idle = {
            let tabs = state.tabs.lock().unwrap_or_else(|e| e.into_inner());
            tabs.open == 0 && tabs.idle_since.elapsed() >= timeout
        };
        if idle && !installing(&state) {
            kopling_log::info!("No tab open for {}s, so stopping.", timeout.as_secs());
            let _ = state.stop.send(true);
            return;
        }
    }
}

fn installing(state: &AppState) -> bool {
    let installs = state.installs.lock().unwrap_or_else(|e| e.into_inner());
    installs
        .values()
        .any(|s| matches!(s, crate::api::InstallState::Running { .. }))
}
