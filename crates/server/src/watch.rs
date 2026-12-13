//! One watcher for the whole server: it checks kopling's own files and
//! says when one changes. Tabs hear it through their event streams, so
//! the checking happens once however many tabs are open.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::sync::broadcast;

use crate::state::AppState;

/// How often the watcher checks the files.
const INTERVAL: Duration = Duration::from_secs(1);

/// A file kopling keeps that changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// The comments file, from the canvas or an agent's answer.
    Comments,
    /// The summaries file.
    Summary,
    /// The settings file: settings.json.
    Settings,
    /// A comment sent to an agent moved on: see [`crate::agents`]. Not a
    /// file: the server says so itself.
    Agents,
}

impl Change {
    pub(crate) const ALL: [Change; 4] = [
        Change::Comments,
        Change::Summary,
        Change::Settings,
        Change::Agents,
    ];
}

/// Where changes are sent. Subscribe to hear them.
pub(crate) fn channel() -> broadcast::Sender<Change> {
    broadcast::channel(16).0
}

/// When each file last changed, to tell when it does again.
#[derive(Debug, Default, PartialEq)]
struct Times {
    comments: Option<SystemTime>,
    summaries: Option<SystemTime>,
    config: Vec<Option<SystemTime>>,
}

impl Times {
    fn read() -> Self {
        Self {
            comments: comments_changed(),
            summaries: summaries_changed(),
            config: config_changed(),
        }
    }

    /// What changed from `self` to `now`.
    fn changes(&self, now: &Times) -> Vec<Change> {
        let mut changes = Vec::new();
        if self.comments != now.comments {
            changes.push(Change::Comments);
        }
        if self.summaries != now.summaries {
            changes.push(Change::Summary);
        }
        if self.config != now.config {
            changes.push(Change::Settings);
        }
        changes
    }
}

/// Checks the files until the server stops, and sends what changed.
pub(crate) async fn run(state: Arc<AppState>) {
    let mut shutdown = state.shutdown.clone();
    let mut last = tokio::task::spawn_blocking(Times::read)
        .await
        .unwrap_or_default();
    loop {
        tokio::select! {
            _ = tokio::time::sleep(INTERVAL) => {}
            _ = shutdown.wait_for(|stop| *stop) => return,
        }
        let Ok(now) = tokio::task::spawn_blocking(Times::read).await else {
            continue;
        };
        for change in last.changes(&now) {
            // No one listening is fine: no tab is open.
            let _ = state.changes.send(change);
        }
        last = now;
    }
}

/// When kopling's comments file last changed. `None` before the first.
fn comments_changed() -> Option<SystemTime> {
    kopling_comments::Store::open().ok()?.modified()
}

/// When kopling's summaries file last changed. `None` before the first.
fn summaries_changed() -> Option<SystemTime> {
    kopling_summary::Store::open().ok()?.modified()
}

/// When each config file the Settings dialog shows last changed: `None`
/// for one that isn't there.
fn config_changed() -> Vec<Option<SystemTime>> {
    let prompts = kopling_comments::prompts::Prompts::open().paths();
    std::iter::once(crate::settings::path())
        .chain(prompts)
        .map(|path| std::fs::metadata(path?).ok()?.modified().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> Option<SystemTime> {
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
    }

    #[test]
    fn nothing_changed() {
        let times = Times {
            comments: at(1),
            summaries: None,
            config: vec![at(2), None],
        };
        let same = Times {
            comments: at(1),
            summaries: None,
            config: vec![at(2), None],
        };
        assert!(times.changes(&same).is_empty());
    }

    #[test]
    fn says_each_file_that_changed() {
        let before = Times {
            comments: at(1),
            summaries: None,
            config: vec![at(2), None],
        };
        let after = Times {
            comments: at(3),
            summaries: at(4),
            config: vec![at(2), at(5)],
        };
        assert_eq!(before.changes(&after), Change::ALL[..3]);
    }
}
