//! The desktop app's routes. `/api/desktop` is a stream the app holds
//! open while it runs: it hears there which repo to open. A second app
//! hands its repo to the first with `/api/desktop/open`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Json, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::response::sse::{Event, KeepAlive, Sse};
use serde::{Deserialize, Serialize};

use crate::api::respond;
use crate::background::TabGuard;
use crate::desktop::{Place, Pull, ToApp};
use crate::inbox::{self, Mark};
use crate::state::AppState;

/// What the app is asked to open: `repos` together on one canvas.
/// `repo` is the first, for an app that knows only one. `pick` asks it
/// to show its repo picker: a run outside a repo named none. `pull`
/// asks it to download that pull request into `repo` and open it; an
/// app that doesn't know it opens `repo`.
#[derive(Serialize)]
struct Open {
    repo: Option<PathBuf>,
    repos: Vec<PathBuf>,
    pick: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pull: Option<Pull>,
}

/// A notification for the app to show. Clicking it shows `repos`
/// together, or opens `pull` when it has one. `repo` is the first, for
/// an app that knows only one.
#[derive(Serialize)]
struct Notify {
    id: u64,
    time: i64,
    place: Place,
    title: String,
    body: String,
    repo: Option<PathBuf>,
    repos: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pull: Option<Pull>,
}

/// The app listens here while it runs. It hears `notifications` first,
/// with every one kept, for its bell. Then `open` with the repos to open
/// or show, together in one tab, `notify` with a notification to show,
/// `read` when one was clicked elsewhere, and `bye` when the server stops, or `bye` with
/// `replaced` when a newer app listens instead. It counts as a tab, so
/// the server doesn't stop while the app is open.
pub(super) async fn listen(
    State(state): State<Arc<AppState>>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    struct Listening {
        state: Arc<AppState>,
        id: u64,
        rx: tokio::sync::mpsc::UnboundedReceiver<ToApp>,
        done: bool,
        _tab: TabGuard,
    }
    impl Drop for Listening {
        fn drop(&mut self) {
            self.state.desktop.leave(self.id);
        }
    }
    let (id, rx) = state.desktop.listen(inbox::read);
    let start = Listening {
        _tab: TabGuard::new(state.clone()),
        state,
        id,
        rx,
        done: false,
    };
    let stream = futures_util::stream::unfold(start, |mut app| async move {
        if app.done {
            return None;
        }
        let mut shutdown = app.state.shutdown.clone();
        let message = tokio::select! {
            message = app.rx.recv() => Some(message),
            _ = shutdown.wait_for(|stop| *stop) => None,
        };
        let event = match message {
            Some(Some(message)) => {
                let (name, data) = event(message);
                Event::default().event(name).data(data)
            }
            // A newer app listens now. This one stops listening, or the
            // two would take turns.
            Some(None) => {
                app.done = true;
                Event::default().event("bye").data("replaced")
            }
            None => {
                app.done = true;
                Event::default().event("bye").data("stopping")
            }
        };
        Some((Ok(event), app))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// The event's name and data for `message`.
fn event(message: ToApp) -> (&'static str, String) {
    let (name, data) = match message {
        ToApp::Notify(saved, place) => {
            let notify = Notify {
                id: saved.id,
                time: saved.time,
                place,
                title: saved.title,
                body: saved.body,
                repo: saved.repos.first().cloned(),
                repos: saved.repos,
                pull: saved.pull,
            };
            ("notify", serde_json::to_value(notify))
        }
        ToApp::Bell(list) => ("notifications", serde_json::to_value(list)),
        ToApp::Read(id) => ("read", Ok(serde_json::json!({ "id": id }))),
        ToApp::Open(repos) => {
            // None only brings the app to the front; no repos asks for
            // the picker.
            let pick = repos.as_ref().is_some_and(Vec::is_empty);
            let repos = repos.unwrap_or_default();
            let open = Open {
                repo: repos.first().cloned(),
                repos,
                pick,
                pull: None,
            };
            ("open", serde_json::to_value(open))
        }
        ToApp::OpenPull { local, pull } => {
            let open = Open {
                repo: local.clone(),
                repos: local.into_iter().collect(),
                pick: false,
                pull: Some(pull),
            };
            ("open", serde_json::to_value(open))
        }
    };
    (name, data.map(|d| d.to_string()).unwrap_or_default())
}

#[derive(Deserialize)]
pub(super) struct HandOver {
    /// Any path in a repo. Without it, the app only comes to the front.
    repo: Option<PathBuf>,
}

#[derive(Serialize)]
pub(super) struct Taken {
    /// Whether the desktop app took it.
    pub(super) app: bool,
}

/// A second app hands its repo to the one that runs, instead of opening
/// another window. Answers whether one took it.
pub(super) async fn open(
    State(state): State<Arc<AppState>>,
    Json(body): Json<HandOver>,
) -> Json<Taken> {
    let repo = body.repo.map(|path| vec![root_of(&path).unwrap_or(path)]);
    Json(Taken {
        app: state.desktop.send(repo),
    })
}

#[derive(Deserialize)]
pub(super) struct OpenPulls {
    /// Like `github.com/owner/repo#7`.
    pulls: Vec<String>,
}

/// The app says which pull requests its tabs show: no notification asks
/// for a review of one of them.
pub(super) async fn pulls(
    State(state): State<Arc<AppState>>,
    Json(body): Json<OpenPulls>,
) -> Json<serde_json::Value> {
    state.desktop.set_pulls(body.pulls);
    Json(serde_json::json!({}))
}

#[derive(Deserialize)]
pub(super) struct Marked {
    ids: Vec<u64>,
    mark: Mark,
}

/// The app says which notifications you read, or removed from its bell.
pub(super) async fn mark(Json(body): Json<Marked>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            inbox::mark(&body.ids, body.mark)?;
            Ok(serde_json::json!({}))
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The repo's root, so the app finds the tab it already has.
fn root_of(path: &Path) -> Option<PathBuf> {
    kopling_git::repo_root(&kopling_git::open_repo(path).ok()?).ok()
}

/// Whether the app answers for a run that opens `repos`, and opens them
/// there if so. `asked` is false for `--no-open`.
pub(super) fn hand_over(state: &AppState, repos: &[PathBuf], asked: bool) -> bool {
    asked && state.desktop.here() && state.desktop.send(Some(repos.to_vec()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn sent(message: ToApp) -> (&'static str, Value) {
        let (name, data) = event(message);
        (name, serde_json::from_str(&data).unwrap())
    }

    fn pull() -> Pull {
        Pull {
            kind: kopling_hosts::HostKind::GitHub,
            host: "github.com".into(),
            repo: "me/app".into(),
            number: 42,
        }
    }

    #[test]
    fn a_pull_request_rides_along_only_when_there_is_one() {
        let (name, open) = sent(ToApp::Open(Some(vec![PathBuf::from("/a")])));
        assert_eq!(name, "open");
        assert_eq!(open, json!({"repo": "/a", "repos": ["/a"], "pick": false}));

        let saved = inbox::Saved {
            id: 9,
            title: "t".into(),
            body: "b".into(),
            time: 1000,
            read: false,
            repos: vec![PathBuf::from("/a")],
            pull: Some(pull()),
        };
        let (name, list) = sent(ToApp::Bell(vec![saved.clone()]));
        assert_eq!(name, "notifications");
        assert_eq!(list[0]["id"], 9);
        assert_eq!(list[0]["read"], false);
        let (name, notify) = sent(ToApp::Notify(saved, Place::Both));
        assert_eq!(name, "notify");
        assert_eq!(notify["id"], 9);
        assert_eq!(notify["time"], 1000);
        assert_eq!(notify["place"], "both");
        assert_eq!(
            notify["pull"],
            json!({"kind": "github", "host": "github.com", "repo": "me/app", "number": 42})
        );
        assert_eq!(notify["repo"], "/a");
    }

    #[test]
    fn opening_a_pull_request_names_its_copy_for_an_older_app() {
        let (name, open) = sent(ToApp::OpenPull {
            local: Some(PathBuf::from("/a")),
            pull: pull(),
        });
        assert_eq!(name, "open");
        assert_eq!(open["repo"], "/a");
        assert_eq!(open["repos"], json!(["/a"]));
        assert_eq!(open["pull"]["number"], 42);
        // Not cloned: only the pull request, and no picker.
        let (_, open) = sent(ToApp::OpenPull {
            local: None,
            pull: pull(),
        });
        assert_eq!(open["repos"], json!([]));
        assert_eq!(open["pick"], false);
    }
}
