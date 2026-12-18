//! The desktop app, as the server sees it. The app holds a stream open
//! while it runs, and the server sends it repos to open on it. So
//! `kopling` can open repos in the app: one, or several together on one
//! canvas. On macOS it sends notifications there
//! too, for the app to show.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// A pull request for the app to download and open in a tab: a click on
/// the notification that asks for your review of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(not(any(feature = "github", feature = "gitlab")), allow(dead_code))]
pub(crate) struct Pull {
    /// Its code host: a pull request or a merge request.
    pub(crate) kind: kopling_hosts::HostKind,
    pub(crate) host: String,
    /// Like `owner/repo`.
    pub(crate) repo: String,
    pub(crate) number: u64,
}

impl Pull {
    /// Its name in the app's list of open ones: `github.com/owner/repo#7`,
    /// in lower case.
    pub(crate) fn key(&self) -> String {
        format!("{}/{}#{}", self.host, self.repo, self.number).to_lowercase()
    }
}

/// What the app gets.
#[derive(Debug, PartialEq)]
pub(crate) enum ToApp {
    /// Repos to open together, or `None` to only come to the front.
    Open(Option<Vec<PathBuf>>),
    /// A pull request to download into the repo at `local` and open in a
    /// tab. With no `local`, the app asks to clone the repo first.
    #[cfg_attr(any(target_os = "macos", not(unix)), allow(dead_code))]
    OpenPull { local: Option<PathBuf>, pull: Pull },
    /// A notification to show. Clicking it shows `repos` together, or
    /// opens `pull` when it has one.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Notify {
        title: String,
        body: String,
        repos: Vec<PathBuf>,
        pull: Option<Pull>,
    },
}

/// The app that listens now, if one does. The newest one wins.
#[derive(Default)]
pub(crate) struct Desktop {
    app: Mutex<Option<(u64, UnboundedSender<ToApp>)>>,
    next: AtomicU64,
    /// The pull requests open in the app's tabs, by [`Pull::key`]: no
    /// notification asks for a review of one of them.
    pulls: Mutex<HashSet<String>>,
}

impl Desktop {
    /// An app starts to listen. It gets what to open from the receiver,
    /// `None` to only come to the front.
    pub(crate) fn listen(&self) -> (u64, UnboundedReceiver<ToApp>) {
        let (tx, rx) = unbounded_channel();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        *self.app.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, tx));
        (id, rx)
    }

    /// The app with `id` stopped listening. A newer one stays.
    pub(crate) fn leave(&self, id: u64) {
        let mut app = self.app.lock().unwrap_or_else(|e| e.into_inner());
        if app.as_ref().is_some_and(|(now, _)| *now == id) {
            *app = None;
            self.pulls.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    /// The app says which pull requests its tabs show now.
    pub(crate) fn set_pulls(&self, keys: impl IntoIterator<Item = String>) {
        *self.pulls.lock().unwrap_or_else(|e| e.into_inner()) =
            keys.into_iter().map(|k| k.to_lowercase()).collect();
    }

    /// Whether a tab in the app shows `pull`.
    #[cfg_attr(not(any(feature = "github", feature = "gitlab")), allow(dead_code))]
    pub(crate) fn shows(&self, pull: &Pull) -> bool {
        self.pulls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&pull.key())
    }

    /// Whether an app listens.
    pub(crate) fn here(&self) -> bool {
        let app = self.app.lock().unwrap_or_else(|e| e.into_inner());
        app.as_ref().is_some_and(|(_, tx)| !tx.is_closed())
    }

    /// Asks the app to open `repos` together in one tab, or only to come
    /// to the front. False when no app listens.
    pub(crate) fn send(&self, repos: Option<Vec<PathBuf>>) -> bool {
        self.to_app(ToApp::Open(repos))
    }

    /// Asks the app to download `pull` into the repo at `local` and open
    /// it in a tab. False when no app listens.
    #[cfg_attr(any(target_os = "macos", not(unix)), allow(dead_code))]
    pub(crate) fn open_pull(&self, local: Option<PathBuf>, pull: Pull) -> bool {
        self.to_app(ToApp::OpenPull { local, pull })
    }

    /// Tells the app of a notification: it lists it under its bell, and
    /// on macOS shows it too. False when no app listens.
    pub(crate) fn notify(&self, notice: &crate::notify::Notice) -> bool {
        self.to_app(ToApp::Notify {
            title: notice.title.clone(),
            body: notice.body.clone(),
            repos: notice.repos.clone(),
            pull: notice.pull.clone(),
        })
    }

    fn to_app(&self, message: ToApp) -> bool {
        let app = self.app.lock().unwrap_or_else(|e| e.into_inner());
        app.as_ref().is_some_and(|(_, tx)| tx.send(message).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_app_listens_and_an_older_one_leaving_keeps_it() {
        let desktop = Desktop::default();
        assert!(!desktop.here());
        assert!(!desktop.send(None));
        let (old, _old_rx) = desktop.listen();
        let (_new, mut new_rx) = desktop.listen();
        desktop.leave(old);
        assert!(desktop.here());
        assert!(desktop.send(Some(vec![PathBuf::from("/a")])));
        assert_eq!(
            new_rx.try_recv().unwrap(),
            ToApp::Open(Some(vec![PathBuf::from("/a")]))
        );
    }

    #[test]
    fn a_pull_request_open_in_a_tab_is_known_until_the_app_leaves() {
        let desktop = Desktop::default();
        let (id, _rx) = desktop.listen();
        let pull = Pull {
            kind: kopling_hosts::HostKind::GitHub,
            host: "github.com".into(),
            repo: "Me/App".into(),
            number: 7,
        };
        assert!(!desktop.shows(&pull));
        desktop.set_pulls(["github.com/me/app#7".to_string()]);
        assert!(desktop.shows(&pull));
        desktop.leave(id);
        assert!(!desktop.shows(&pull));
    }

    #[test]
    fn an_app_whose_stream_closed_is_gone() {
        let desktop = Desktop::default();
        let (_id, rx) = desktop.listen();
        drop(rx);
        assert!(!desktop.here());
        assert!(!desktop.send(None));
    }
}
