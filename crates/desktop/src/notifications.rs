//! Notifications on macOS. The server can't show them there: macOS only
//! sends a click back to a real app. So the server sends each one here,
//! on `/api/desktop`, and the app shows it, through GPUI's system
//! notifications. Clicking it shows the tab with its repos, or opens one,
//! as when `kopling` hands the app repos. One that asks for your review
//! of a pull request opens the pull request.
//!
//! It needs the app's bundle, `Kopling.app`: macOS asks once whether it
//! may show notifications. Run as a bare binary, GPUI shows none.
//! Elsewhere the server shows them itself, so here they do nothing.
//!
//! On every system, each one also goes in the bell's list (`inbox`),
//! under the same number as its system notification. The server keeps
//! that list and gives each its number, so both outlast a restart.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::handoff::{Asked, Pull};

/// A notification from the server. Clicking it shows `repos` together,
/// or opens `pull` when it has one. An older server sends only `repo`.
#[derive(Debug, Default, PartialEq, Deserialize)]
pub struct Notify {
    /// Its number. None from an older server, which keeps no list.
    #[serde(default)]
    pub id: Option<u64>,
    /// When it came, in seconds since 1970.
    #[serde(default)]
    pub time: Option<i64>,
    #[serde(default)]
    pub place: Place,
    pub title: String,
    pub body: String,
    pub repo: Option<String>,
    #[serde(default)]
    pub repos: Vec<String>,
    #[serde(default)]
    pub pull: Option<Pull>,
}

impl Notify {
    /// The repos clicking it opens.
    pub fn paths(&self) -> Vec<String> {
        match (&self.repos[..], &self.repo) {
            ([], Some(repo)) => vec![repo.clone()],
            (repos, _) => repos.to_vec(),
        }
    }
}

/// Where a notification shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Under the bell, and as a system notification.
    #[default]
    Both,
    /// Only under the bell: one that came while the server was off.
    Bell,
    /// Only as a system notification: how many of those there are.
    Popup,
}

/// Numbers for notifications from an older server, which sends none.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// What a click needs rides in the notification's tag, as JSON: the
/// repos, the pull request, and its number, `n`.
#[derive(Serialize, Deserialize)]
struct Tag {
    repos: Vec<String>,
    #[serde(default)]
    pull: Option<Pull>,
    n: u64,
}

fn tag(paths: &[String], pull: Option<&Pull>, n: u64) -> String {
    let tag = Tag {
        repos: paths.to_vec(),
        pull: pull.cloned(),
        n,
    };
    serde_json::to_string(&tag).unwrap_or_default()
}

/// Sends clicks on `clicks`, as the repos to open. Before the window
/// opens: a click that launched the app comes in then. The bell's list
/// marks the one clicked read.
pub fn start(clicks: Sender<Asked>, cx: &mut App) {
    cx.on_system_notification_response(move |response, cx| {
        kopling_log::info!("notification clicked: {:?}", response.tag);
        if let Some(n) = number(&response.tag) {
            crate::inbox::read(n, cx);
        }
        let _ = clicks.send(clicked(&response.tag));
    });
}

/// A number for a notification that came with none.
pub fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The number in a notification's tag.
fn number(tag: &str) -> Option<u64> {
    serde_json::from_str::<Tag>(tag).ok().map(|t| t.n)
}

/// Shows `notify`, numbered `n`. Only on macOS: elsewhere the server
/// shows them.
pub fn show(notify: &Notify, n: u64, cx: &App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let paths = notify.paths();
    kopling_log::info!("notification shown: {:?}, for {paths:?}", notify.title);
    cx.show_system_notification(SystemNotification {
        tag: tag(&paths, notify.pull.as_ref(), n).into(),
        title: notify.title.clone().into(),
        body: notify.body.clone().into(),
        actions: Vec::new(),
    });
}

/// What a click on a notification with `tag` asks: its pull request,
/// the tab with its repos, or only the app, for a repo that isn't on
/// this computer.
fn clicked(tag: &str) -> Asked {
    let (repos, pull) = match serde_json::from_str::<Tag>(tag) {
        Ok(tag) => (tag.repos, tag.pull),
        // From an app before the pull request rode along: the repos one
        // a line, then the number on a line that starts with `#`.
        Err(_) => {
            let repos = tag
                .lines()
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(str::to_string)
                .collect();
            (repos, None)
        }
    };
    Asked::Open(crate::handoff::Open {
        repo: None,
        repos,
        pick: false,
        pull,
    })
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's prelude has a `test` of its own.
    use super::{clicked, number, tag};
    use crate::handoff::{Asked, Open, Pull};

    fn open(tag: &str) -> Open {
        match clicked(tag) {
            Asked::Open(open) => open,
            _ => panic!("not an open"),
        }
    }

    #[test]
    fn a_click_opens_its_repos_or_only_brings_the_app_up() {
        let paths = vec!["/a".to_string(), "/b".to_string()];
        let both = open(&tag(&paths, None, 3));
        assert_eq!(both.paths(), ["/a", "/b"]);
        assert_eq!(both.pull, None);
        let none = open(&tag(&[], None, 4));
        assert!(none.paths().is_empty());
        assert!(!none.pick);
    }

    #[test]
    fn a_click_on_a_review_request_opens_its_pull_request() {
        let pull = Pull {
            kind: Default::default(),
            host: "github.com".into(),
            repo: "me/app".into(),
            number: 42,
        };
        let cloned = open(&tag(&["/a".to_string()], Some(&pull), 5));
        assert_eq!(cloned.paths(), ["/a"]);
        assert_eq!(cloned.pull.as_ref(), Some(&pull));
        // Not cloned here: the pull request alone.
        let not_cloned = open(&tag(&[], Some(&pull), 6));
        assert!(not_cloned.paths().is_empty());
        assert_eq!(not_cloned.pull, Some(pull));
    }

    #[test]
    fn a_tag_carries_its_number_for_the_bell() {
        assert_eq!(number(&tag(&[], None, 12)), Some(12));
        assert_eq!(number("/a\n#3"), None);
    }

    #[test]
    fn a_tag_from_an_older_app_still_opens_its_repos() {
        let old = open("/a\n/b\n#3");
        assert_eq!(old.paths(), ["/a", "/b"]);
        assert_eq!(old.pull, None);
    }
}
