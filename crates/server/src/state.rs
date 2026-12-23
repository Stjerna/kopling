//! What the server keeps while it runs: its settings, and the repos pages
//! have opened.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use git2::Repository;
use kopling_git::DiffRange;
use kopling_git::actions::Backup;
use kopling_lsp::Pool;

pub struct Config {
    /// Repos the first page opens, together on one canvas. Empty opens the
    /// repo picker instead.
    pub repo_roots: Vec<PathBuf>,
    /// Range each of `repo_roots` opens with. `None` picks one from each
    /// repo's state.
    pub range: Option<DiffRange>,
    /// Port to listen on. 0 picks a free one.
    pub port: u16,
    /// Check links with language servers when the UI asks for it.
    pub lsp: bool,
    /// How long to wait for a language server to finish indexing.
    pub lsp_timeout: Duration,
    /// Run as the background server: say where it is in
    /// [`crate::background::info_file`], and stop when no tab is open.
    pub background: bool,
}

/// A repo some page has opened. Pages name their repo on every request,
/// so tabs on different repos run side by side.
pub(crate) struct OpenRepo {
    pub(crate) root: PathBuf,
    /// Kept between requests so servers index once, not on every refresh.
    pub(crate) pool: Mutex<Pool>,
    /// The newest precise request. Older ones still waiting for the pool
    /// give up, so switching ranges quickly does not queue up slow work.
    pub(crate) latest_precise: AtomicU64,
    /// Held while a git action runs, so two never change the repo at once.
    pub(crate) busy: Mutex<()>,
    /// What the last discard threw away, to undo it. Kept until the next
    /// discard, or until the server stops.
    pub(crate) backup: Mutex<Option<Backup>>,
}

pub(crate) struct AppState {
    pub(crate) config: Config,
    /// By repo root. Language servers stay up until the server stops.
    pub(crate) repos: Mutex<HashMap<PathBuf, Arc<OpenRepo>>>,
    /// Tokens handed out by `/api/session`. Other websites and users
    /// can't get one, so they can't use the repo through this server.
    pub(crate) sessions: crate::session::Sessions,
    pub(crate) port: u16,
    /// Flips to true on Ctrl+C, to end live streams. The server waits for
    /// open connections before it stops, and these never end by themselves.
    pub(crate) shutdown: tokio::sync::watch::Receiver<bool>,
    /// Sends the stop that `shutdown` waits for.
    pub(crate) stop: tokio::sync::watch::Sender<bool>,
    /// The stop is for a newer version, which takes over this link.
    pub(crate) restarting: std::sync::atomic::AtomicBool,
    /// The range each repo opens with, from the run that asked for it.
    /// Other repos pick one from their state.
    pub(crate) launches: Mutex<HashMap<PathBuf, DiffRange>>,
    /// The pane each repo was last opened from, like the agent that
    /// called `open_canvas`: its tab connects comments to the agent there.
    pub(crate) openers: Mutex<HashMap<PathBuf, kopling_agents::Opener>>,
    pub(crate) tabs: Mutex<crate::background::Tabs>,
    /// The desktop app, while it listens for repos to open.
    pub(crate) desktop: crate::desktop::Desktop,
    /// What [`crate::watch`] saw change. Each tab's event stream listens.
    pub(crate) changes: tokio::sync::broadcast::Sender<crate::watch::Change>,
    /// Threads the canvas resolved, by first comment, so resolving one
    /// yourself never notifies you. [`crate::notify`] takes them out.
    pub(crate) canvas_resolved: Mutex<std::collections::HashSet<u64>>,
    /// Language server installs started from a page, by language family.
    pub(crate) installs: Mutex<HashMap<&'static str, crate::api::InstallState>>,
    #[cfg(feature = "github")]
    pub(crate) github: crate::github::GitHubState,
    /// The `glab auth login` the user started, while it runs.
    #[cfg(feature = "gitlab")]
    pub(crate) gitlab_login: Mutex<Option<kopling_hosts::login::Login>>,
    /// The terminals agents run in, and the comments sent to them.
    pub(crate) agents: crate::agents::Agents,
}

impl AppState {
    /// Stops the language servers of the repo at `root`, if it is open,
    /// and takes back the user's word to run them there: see
    /// [`Pool::distrust`]. Waits for a check that runs. The folder itself
    /// may be gone, but not the one it is in.
    pub(crate) fn distrust(&self, root: &Path) {
        let real = |path: &Path| {
            let parent = path.parent().and_then(|p| p.canonicalize().ok());
            Some(parent?.join(path.file_name()?))
        };
        let wanted = real(root);
        let open: Vec<_> = {
            let repos = self.repos.lock().unwrap_or_else(|e| e.into_inner());
            let same = |at: &&Arc<OpenRepo>| at.root == root || real(&at.root) == wanted;
            repos.values().filter(same).cloned().collect()
        };
        for open in open {
            let mut pool = open.pool.lock().unwrap_or_else(|e| e.into_inner());
            pool.distrust();
        }
    }

    /// Opens the repo at `path`, and keeps its language servers for next
    /// time. Blocks, so call it from `spawn_blocking`.
    pub(crate) fn open(&self, path: &Path) -> Result<(Arc<OpenRepo>, Repository)> {
        let repo = kopling_git::open_repo(path)?;
        let root = kopling_git::repo_root(&repo)?;
        let mut repos = self.repos.lock().unwrap_or_else(|e| e.into_inner());
        let open = repos
            .entry(root.clone())
            .or_insert_with(|| {
                crate::recent::remember(&root);
                #[cfg(any(feature = "github", feature = "gitlab"))]
                crate::clones::remember(&root);
                Arc::new(OpenRepo {
                    pool: Mutex::new(Pool::new(&root, self.config.lsp_timeout)),
                    root: root.clone(),
                    latest_precise: AtomicU64::new(0),
                    busy: Mutex::new(()),
                    backup: Mutex::new(None),
                })
            })
            .clone();
        Ok((open, repo))
    }
}
