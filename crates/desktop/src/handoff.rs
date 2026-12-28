//! `kopling` opens repos in the app. The app listens on the server's
//! `/api/desktop` while it runs: that tells the server it is here. When a
//! run asks for a repo, the server sends it there, and the app opens it
//! in a tab, or shows the tab it's in, and comes to the front.
//!
//! A second app hands its repos to the first one the same way, and quits.
//!
//! On macOS the server sends notifications there too: see `notifications`.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::api;
use crate::hosts::HostKind;
use crate::inbox::Saved;
use crate::notifications::Notify;
use crate::server::Server;

/// How long to wait before listening again, after the server went away.
const RETRY: Duration = Duration::from_secs(2);

/// What the server asks the app to do.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Open {
    /// The repo's root. None only brings the app to the front.
    pub repo: Option<String>,
    /// Every repo's root, when a run opens several on one canvas. Empty
    /// from a server that names only `repo`.
    #[serde(default)]
    pub repos: Vec<String>,
    /// A run outside a repo: show the repo picker.
    #[serde(default)]
    pub pick: bool,
    /// A pull request to download into `repo` and open in a tab: a click
    /// on the notification that asks for your review of it. With no
    /// `repo`, the repo has no copy here: it asks to clone it first.
    #[serde(default)]
    pub pull: Option<Pull>,
}

/// A pull request on GitHub, or a merge request on GitLab, as a
/// notification names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pull {
    /// Its code host.
    #[serde(default)]
    pub kind: HostKind,
    pub host: String,
    /// Like `owner/repo`.
    pub repo: String,
    pub number: u64,
}

impl Pull {
    /// Its page on the code host.
    pub fn url(&self) -> String {
        let page = match self.kind {
            HostKind::GitHub => "pull",
            HostKind::GitLab => "-/merge_requests",
        };
        format!("https://{}/{}/{page}/{}", self.host, self.repo, self.number)
    }
}

impl Open {
    /// The repos to open together, in one tab. Empty only brings the
    /// app to the front.
    pub fn paths(&self) -> Vec<String> {
        match (&self.repos[..], &self.repo) {
            ([], Some(repo)) => vec![repo.clone()],
            (repos, _) => repos.to_vec(),
        }
    }
}

/// What the listening thread tells the app.
pub enum Asked {
    /// It found the server, maybe a new one after the old one went away.
    /// The app, and every tab, talk to this one from now on.
    Server(Server),
    Open(Open),
    /// A notification to show.
    Notify(Notify),
    /// Every notification the server kept, for the bell.
    Bell(Vec<Saved>),
    /// A system notification the server showed was clicked: it is read.
    Read(u64),
    /// The server it found went away, and none answers now. The window
    /// says so until one is found again.
    Stopped,
}

/// What one event means for the app.
#[derive(Debug, PartialEq)]
enum Heard {
    Open(Open),
    Notify(Notify),
    Bell(Vec<Saved>),
    Read(u64),
    /// The server stops. It may come back, so listen again.
    Gone,
    /// A newer app listens now. Stop listening, or the two take turns.
    Replaced,
    Other,
}

/// The notification a `read` event names.
#[derive(Deserialize)]
struct ReadOne {
    id: u64,
}

fn heard(event: &str, data: &str) -> Heard {
    match (event, data) {
        ("open", data) => match serde_json::from_str(data) {
            Ok(open) => Heard::Open(open),
            Err(_) => Heard::Other,
        },
        ("notify", data) => match serde_json::from_str(data) {
            Ok(notify) => Heard::Notify(notify),
            Err(_) => Heard::Other,
        },
        ("notifications", data) => match serde_json::from_str(data) {
            Ok(list) => Heard::Bell(list),
            Err(_) => Heard::Other,
        },
        ("read", data) => match serde_json::from_str::<ReadOne>(data) {
            Ok(one) => Heard::Read(one.id),
            Err(_) => Heard::Other,
        },
        ("bye", "replaced") => Heard::Replaced,
        ("bye", _) => Heard::Gone,
        _ => Heard::Other,
    }
}

/// Listens on a thread of its own, for as long as the app runs, and
/// sends what to open to `tx`. When the server goes away, it waits for
/// it to come back. It stops when the receiver is gone.
pub fn listen(tx: Sender<Asked>) {
    std::thread::spawn(move || {
        // A server was found, and whether the app heard it went away.
        let (mut found, mut told) = (false, false);
        loop {
            // Found again each time: a new server can take a new port,
            // and the old session ended with the old server.
            match Server::find() {
                Some(server) => {
                    (found, told) = (true, false);
                    if tx.send(Asked::Server(server.clone())).is_err() {
                        return;
                    }
                    match listen_once(&server, &tx) {
                        Ended::Stop => return,
                        Ended::Again => {}
                    }
                }
                // None came back in time: it stopped, not restarted. Not
                // before the first one, which the app may be starting.
                None if found && !told => {
                    told = true;
                    if tx.send(Asked::Stopped).is_err() {
                        return;
                    }
                }
                None => {}
            }
            std::thread::sleep(RETRY);
        }
    });
}

enum Ended {
    Stop,
    Again,
}

fn listen_once(server: &Server, tx: &Sender<Asked>) -> Ended {
    let mut ended = Ended::Again;
    let _ = api::desktop::listen(server, |event, data| {
        let asked = match heard(event, data) {
            Heard::Open(open) => Asked::Open(open),
            Heard::Notify(notify) => Asked::Notify(notify),
            Heard::Bell(list) => Asked::Bell(list),
            Heard::Read(id) => Asked::Read(id),
            Heard::Replaced => {
                ended = Ended::Stop;
                return false;
            }
            Heard::Gone => return false,
            Heard::Other => return true,
        };
        let sent = tx.send(asked).is_ok();
        if !sent {
            ended = Ended::Stop;
        }
        sent
    });
    ended
}

/// Hands `repos` to the app that runs already, if one listens. With no
/// repos, it only brings that app to the front. True when it took them:
/// then this app has nothing to do.
pub fn hand_over(server: &Server, repos: &[String]) -> bool {
    let ask = |repo: Option<String>| api::desktop::open(server, repo.as_deref());
    match repos.split_first() {
        None => ask(None),
        Some((first, rest)) => {
            // Paths are from this folder; the server runs in another.
            let full = |repo: &String| {
                std::fs::canonicalize(repo)
                    .unwrap_or_else(|_| PathBuf::from(repo))
                    .to_string_lossy()
                    .into_owned()
            };
            if !ask(Some(full(first))) {
                return false;
            }
            for repo in rest {
                ask(Some(full(repo)));
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::Place;

    #[test]
    fn events_mean_open_gone_or_replaced() {
        assert_eq!(
            heard("open", r#"{"repo":"/a"}"#),
            Heard::Open(Open {
                repo: Some("/a".into()),
                repos: Vec::new(),
                pick: false,
                pull: None,
            })
        );
        assert_eq!(
            heard("open", r#"{"repo":null}"#),
            Heard::Open(Open {
                repo: None,
                repos: Vec::new(),
                pick: false,
                pull: None,
            })
        );
        // A run outside a repo asks for the picker.
        assert_eq!(
            heard("open", r#"{"repo":null,"repos":[],"pick":true}"#),
            Heard::Open(Open {
                repo: None,
                repos: Vec::new(),
                pick: true,
                pull: None,
            })
        );
        assert_eq!(heard("open", "nonsense"), Heard::Other);
        // Several repos open together on one canvas.
        let Heard::Open(two) = heard("open", r#"{"repo":"/a","repos":["/a","/b"]}"#) else {
            panic!("not an open");
        };
        assert_eq!(two.paths(), ["/a", "/b"]);
        let Heard::Open(old) = heard("open", r#"{"repo":"/a"}"#) else {
            panic!("not an open");
        };
        assert_eq!(old.paths(), ["/a"]);
        assert_eq!(
            heard("notify", r#"{"title":"t","body":"b","repo":"/a"}"#),
            Heard::Notify(Notify {
                title: "t".into(),
                body: "b".into(),
                repo: Some("/a".into()),
                ..Default::default()
            })
        );
        let late = r#"{"id":7,"time":1000,"place":"bell","title":"t","body":"b","repo":null}"#;
        assert_eq!(
            heard("notify", late),
            Heard::Notify(Notify {
                id: Some(7),
                time: Some(1000),
                place: Place::Bell,
                title: "t".into(),
                body: "b".into(),
                ..Default::default()
            })
        );
        let list = r#"[{"id":7,"title":"t","body":"b","time":1000,"read":true,"repos":["/a"]}]"#;
        assert_eq!(
            heard("notifications", list),
            Heard::Bell(vec![Saved {
                id: 7,
                title: "t".into(),
                body: "b".into(),
                time: 1000,
                read: true,
                repos: vec!["/a".into()],
                pull: None,
            }])
        );
        assert_eq!(heard("read", r#"{"id":7}"#), Heard::Read(7));
        let pull = r#"{"repo":"/a","repos":["/a"],"pick":false,
            "pull":{"host":"github.com","repo":"me/app","number":42}}"#;
        let Heard::Open(pull) = heard("open", pull) else {
            panic!("not an open");
        };
        assert_eq!(pull.paths(), ["/a"]);
        assert_eq!(pull.pull.map(|p| p.number), Some(42));
        assert_eq!(heard("notify", "nonsense"), Heard::Other);
        assert_eq!(heard("bye", "stopping"), Heard::Gone);
        assert_eq!(heard("bye", "replaced"), Heard::Replaced);
        assert_eq!(heard("ping", ""), Heard::Other);
    }
}
