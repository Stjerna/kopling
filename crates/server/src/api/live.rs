//! Live mode: one event stream per tab.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::{RawQuery, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use kopling_git::Fingerprint;
use serde::Serialize;
use tokio::sync::broadcast;

use crate::background::TabGuard;
use crate::state::AppState;
use crate::watch::Change;

/// How often live mode checks the repo, at least. Slow repos are checked
/// less often: see [`events`].
const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Every `repo=` value in a query string. The page names one per repo it
/// shows; serde's query parsing keeps only one.
fn repo_params(query: &str) -> Vec<String> {
    query
        .split('&')
        .filter_map(|pair| pair.strip_prefix("repo="))
        .map(|value| {
            let value = value.replace('+', " ");
            percent_encoding::percent_decode_str(&value)
                .decode_utf8_lossy()
                .into_owned()
        })
        .collect()
}

/// A repo's state, named by the path the page asked with.
#[derive(Serialize)]
struct RepoPrint {
    repo: String,
    #[serde(flatten)]
    print: Fingerprint,
}

/// One stream per tab, since browsers allow only a few open connections
/// per site across all tabs. For each repo the page names, it sends the
/// repo's [`Fingerprint`] now and again whenever it changes, for live mode;
/// the UI decides whether the change matters for its range. Always, it
/// says `bye` when the server stops, so tabs can close themselves. Its
/// data is `restarting` when a newer version takes over the link: tabs
/// wait for it and reload. It says `comments` when kopling's comments
/// file changes, from the canvas or an agent's answer, `agents` when a
/// comment or an ask for a summary sent to an agent moves on, `summary`
/// when a summary does, and `settings` when settings.json does.
pub(super) async fn events(
    State(state): State<Arc<AppState>>,
    RawQuery(query): RawQuery,
) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    struct Poll {
        state: Arc<AppState>,
        repos: Arc<Vec<String>>,
        last: HashMap<String, Fingerprint>,
        /// Changes found but not sent yet: one event per repo.
        pending: std::collections::VecDeque<Event>,
        wait: Duration,
        /// When to check the repos next. Now, at first.
        next: tokio::time::Instant,
        /// What [`crate::watch`] saw change in kopling's own files.
        changes: broadcast::Receiver<Change>,
        done: bool,
        /// Keeps the background server up while the tab is open.
        _tab: TabGuard,
    }
    let start = Poll {
        changes: state.changes.subscribe(),
        _tab: TabGuard::new(state.clone()),
        state,
        repos: Arc::new(repo_params(query.as_deref().unwrap_or(""))),
        wait: POLL_INTERVAL,
        last: HashMap::new(),
        pending: Default::default(),
        next: tokio::time::Instant::now(),
        done: false,
    };
    let stream = futures_util::stream::unfold(start, |mut poll| async move {
        if poll.done {
            return None;
        }
        let mut shutdown = poll.state.shutdown.clone();
        loop {
            if *shutdown.borrow() {
                poll.done = true;
                // Browsers drop events with no data, so it needs some.
                let why = if poll.state.restarting.load(Ordering::Relaxed) {
                    "restarting"
                } else {
                    "stopping"
                };
                let bye = Event::default().event("bye").data(why);
                return Some((Ok(bye), poll));
            }
            if let Some(event) = poll.pending.pop_front() {
                return Some((Ok(event), poll));
            }
            if poll.repos.is_empty() {
                let _ = shutdown.wait_for(|stop| *stop).await;
                continue;
            }
            tokio::select! {
                _ = tokio::time::sleep_until(poll.next) => {}
                _ = shutdown.changed() => continue,
                change = poll.changes.recv() => {
                    match change {
                        Ok(change) => poll.pending.push_back(change_event(change)),
                        // Some were missed: say everything may have changed.
                        Err(broadcast::error::RecvError::Lagged(_)) => poll
                            .pending
                            .extend(Change::ALL.map(change_event)),
                        Err(broadcast::error::RecvError::Closed) => {}
                    }
                    continue;
                }
            }
            let started = std::time::Instant::now();
            let repos = poll.repos.clone();
            let read = tokio::task::spawn_blocking(move || {
                repos
                    .iter()
                    .map(|path| {
                        let repo = kopling_git::open_repo(Path::new(path)).ok()?;
                        kopling_git::fingerprint(&repo).ok()
                    })
                    .collect::<Vec<_>>()
            })
            .await;
            // Slow repos are checked less often, so polling stays cheap.
            poll.wait = POLL_INTERVAL.max(started.elapsed() * 10);
            poll.next = tokio::time::Instant::now() + poll.wait;
            let Ok(prints) = read else { continue };
            for (repo, print) in poll.repos.clone().iter().zip(prints) {
                let Some(print) = print else { continue };
                if poll.last.get(repo) == Some(&print) {
                    continue;
                }
                let data = RepoPrint {
                    repo: repo.clone(),
                    print: print.clone(),
                };
                poll.pending.push_back(
                    Event::default()
                        .event("repo")
                        .data(serde_json::to_string(&data).unwrap_or_default()),
                );
                poll.last.insert(repo.clone(), print);
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// The event a tab hears when one of kopling's files changes.
fn change_event(change: Change) -> Event {
    let name = match change {
        Change::Comments => "comments",
        Change::Summary => "summary",
        Change::Settings => "settings",
        Change::Agents => "agents",
    };
    Event::default().event(name).data("changed")
}
