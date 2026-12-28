//! Comments to agents in terminals, under `/api/agents`: which agents
//! run on this computer, sending a comment to one, or asking one for a
//! summary, and following what it does with it. The desktop app keeps
//! which agent a tab talks to.

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use kopling_agents::{Agent, Host, Hosts, Kind};
use kopling_comments::prompt::{self, To, Writing};
use kopling_comments::prompts::{self as templates, Prompts};
use kopling_comments::{Comment, NewComment, Scope, SentTo, Store};
use kopling_git::DiffRange;
use kopling_git::comments::{CommentSide, LineComment};
use serde::{Deserialize, Serialize};

use super::comments::{AUTHOR, on_file, remote_url};
use super::{RepoQuery, respond};
use crate::agents::{About, Delivery, Sent, follow};
use crate::state::AppState;

#[derive(Serialize)]
pub(super) struct Listed {
    /// A terminal kopling knows is on this computer: comments can go to
    /// agents.
    available: bool,
    /// The hosts on this computer that answer, to open a new session
    /// in. One that isn't running isn't offered.
    hosts: Vec<Host>,
    /// The agents installed here, to open a new session of.
    kinds: Vec<Kind>,
    /// Every agent, the repo's own first.
    agents: Vec<Agent>,
    /// Hosts that run but didn't answer: they may have more agents.
    unread: Vec<Host>,
}

/// How to keep a comment once it's sent.
type Keep = Box<dyn FnOnce(SentTo) -> Result<Comment>>;

/// The agents in the terminals here, the repo's own first.
pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, _) = state.open(&at.repo)?;
            let hosts = &state.agents.hosts;
            let (agents, down) = hosts.list(&open.root);
            for d in &down {
                if d.off {
                    kopling_log::debug!("{} gave no agents: {}", d.host.name(), d.why);
                } else {
                    kopling_log::warn!("couldn't read {}'s agents: {}", d.host.name(), d.why);
                }
            }
            Ok(Listed {
                available: hosts.any(),
                hosts: hosts
                    .here()
                    .into_iter()
                    .filter(|h| !down.iter().any(|d| d.host == *h))
                    .collect(),
                kinds: Hosts::installed(),
                agents,
                unread: down.iter().filter(|d| !d.off).map(|d| d.host).collect(),
            })
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The agent a comment goes to, as the tab knows it.
#[derive(Deserialize)]
pub(super) struct Target {
    host: Host,
    pane: String,
    kind: Kind,
    session: Option<String>,
    /// It works outside the repo.
    #[serde(default)]
    elsewhere: bool,
}

/// What you wrote.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Writ {
    /// A first comment on a line.
    Line {
        range: DiffRange,
        label: String,
        path: String,
        line: u32,
        side: CommentSide,
        body: String,
    },
    /// A first comment on the whole change.
    Change {
        range: DiffRange,
        label: String,
        body: String,
    },
    /// An answer in a thread.
    Reply { to: u64, body: String },
}

#[derive(Deserialize)]
pub(super) struct SendBody {
    to: Target,
    comment: Writ,
}

/// Sends a comment to the agent, then keeps it, with where it went. Not
/// kept when it can't be sent: the app keeps your draft.
pub(super) async fn send(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<SendBody>,
) -> Response {
    let state2 = state.clone();
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, repo) = state.open(&at.repo)?;
            let to = body.to;
            if let Some(busy) = state.agents.busy(to.host, &to.pane) {
                bail!(
                    "{} hasn't answered your last comment yet.",
                    busy.kind.name()
                );
            }
            let store = Store::open()?;
            let prompts = Prompts::open();
            let target = To {
                host: host_name(to.host),
                pane: &to.pane,
            };
            let body_text = match &body.comment {
                Writ::Line { body, .. } | Writ::Change { body, .. } | Writ::Reply { body, .. } => {
                    body
                }
            };
            if body_text.trim().is_empty() {
                bail!("Write a comment first.");
            }
            // The prompt, and how to keep the comment once it's sent.
            let (text, whole, keep): (String, bool, Keep) = match body.comment {
                Writ::Line {
                    range,
                    label,
                    path,
                    line,
                    side,
                    body,
                } => {
                    let changes = kopling_git::changes(&repo, &range)?;
                    let context = changes
                        .files
                        .iter()
                        .find(|f| on_file(f, &path))
                        .map(|f| kopling_comments::context::context(&f.hunks, line, side))
                        .unwrap_or_default();
                    let text = prompt::first(
                        &Writing {
                            repo: &open.root,
                            range: &label,
                            scope: Scope::Line,
                            path: &path,
                            line,
                            side,
                            context: &context,
                            body: &body,
                        },
                        &prompts.text(templates::Kind::Comment)?,
                    );
                    let new = NewComment {
                        repo: open.root.clone(),
                        remote: remote_url(&repo),
                        range: label,
                        head: head_on(&repo, &range)?,
                        at: LineComment {
                            path,
                            line,
                            side,
                            body,
                        },
                        context,
                        author: AUTHOR.to_string(),
                    };
                    let store = store.clone();
                    (
                        text,
                        true,
                        Box::new(move |sent| store.add_sent(new, Scope::Line, Some(sent))),
                    )
                }
                Writ::Change { range, label, body } => {
                    let text = prompt::first(
                        &Writing {
                            repo: &open.root,
                            range: &label,
                            scope: Scope::Change,
                            path: "",
                            line: 0,
                            side: CommentSide::New,
                            context: &[],
                            body: &body,
                        },
                        &prompts.text(templates::Kind::Comment)?,
                    );
                    let new = NewComment {
                        repo: open.root.clone(),
                        remote: remote_url(&repo),
                        range: label,
                        head: head_on(&repo, &range)?,
                        at: LineComment {
                            path: String::new(),
                            line: 0,
                            side: CommentSide::New,
                            body,
                        },
                        context: Vec::new(),
                        author: AUTHOR.to_string(),
                    };
                    let store = store.clone();
                    (
                        text,
                        true,
                        Box::new(move |sent| store.add_sent(new, Scope::Change, Some(sent))),
                    )
                }
                Writ::Reply { to: id, body } => {
                    let thread = store.thread(id)?;
                    let root = thread.root().id;
                    let knows = prompt::knows(&thread, target);
                    let text = if knows {
                        prompt::reply(&thread, &body, &prompts.text(templates::Kind::Reply)?)
                    } else {
                        prompt::whole(&thread, &body, &prompts.text(templates::Kind::Comment)?)
                    };
                    let store = store.clone();
                    (
                        text,
                        !knows,
                        Box::new(move |sent| store.reply_to_agent(root, AUTHOR, &body, sent)),
                    )
                }
            };
            if !prompt::fits(&text) {
                bail!("This thread is too long to send to an agent whole.");
            }
            let agent = state.agents.hosts.send(
                to.host,
                &to.pane,
                to.kind,
                to.session.as_deref(),
                &text,
            )?;
            let session = agent.session.or(to.session);
            let comment = keep(SentTo {
                host: host_name(to.host).to_string(),
                pane: to.pane.clone(),
                kind: kind_name(agent.kind).to_string(),
                session: session.clone(),
                elsewhere: to.elsewhere,
                at: kopling_comments::time::now(),
                whole,
                prompt: text.clone(),
            })
            .context("sent, but couldn't keep the comment")?;
            Ok((
                comment,
                Sent {
                    about: About::Summary,
                    repo: open.root.clone(),
                    host: to.host,
                    pane: to.pane,
                    kind: agent.kind,
                    session,
                    prompt: text,
                },
            ))
        })
        .await
        .map(|r| {
            r.map(|(comment, mut sent)| {
                sent.about = About::Comment {
                    comment: comment.id,
                    thread: comment.reply_to.unwrap_or(comment.id),
                };
                follow(state2, sent);
                comment
            })
        }),
        StatusCode::BAD_REQUEST,
    )
}

#[derive(Deserialize)]
pub(super) struct SummaryBody {
    to: Target,
    range: DiffRange,
}

/// Asks the agent to write a summary of the range with `kopling summary`.
/// The summary arrives like any other; the send ends once it's done.
pub(super) async fn summary(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<SummaryBody>,
) -> Response {
    let state2 = state.clone();
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, _) = state.open(&at.repo)?;
            let to = body.to;
            if let Some(busy) = state.agents.busy(to.host, &to.pane) {
                bail!("{} hasn't answered your last ask yet.", busy.kind.name());
            }
            let template = Prompts::open().text(templates::Kind::Summary)?;
            let text =
                kopling_summary::ask::prompt(&open.root, &body.range, to.kind.name(), &template);
            let agent = state.agents.hosts.send(
                to.host,
                &to.pane,
                to.kind,
                to.session.as_deref(),
                &text,
            )?;
            Ok(Sent {
                about: About::Summary,
                repo: open.root.clone(),
                host: to.host,
                pane: to.pane,
                kind: agent.kind,
                session: agent.session.or(to.session),
                prompt: text,
            })
        })
        .await
        .map(|r| {
            r.map(|sent| {
                follow(state2, sent);
            })
        }),
        StatusCode::BAD_REQUEST,
    )
}

/// On uncommitted changes, HEAD's commit: the comment goes once it moves.
fn head_on(repo: &git2::Repository, range: &DiffRange) -> Result<Option<String>> {
    Ok(match range {
        DiffRange::Uncommitted => kopling_git::head_id(repo)?,
        _ => None,
    })
}

fn host_name(host: Host) -> &'static str {
    match host {
        Host::Rex => "rex",
        Host::Herdr => "herdr",
        Host::Tmux => "tmux",
        Host::Kitty => "kitty",
        Host::Wezterm => "wezterm",
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::ClaudeCode => "claude_code",
        Kind::Codex => "codex",
        Kind::Opencode => "opencode",
        Kind::Pi => "pi",
    }
}

/// The sends in the repo the app shows: being answered, or ended without
/// an answer.
pub(super) async fn sends(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || -> Result<Vec<Delivery>> {
            let (open, _) = state.open(&at.repo)?;
            Ok(state.agents.in_repo(&open.root))
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct StopBody {
    /// The send's id.
    id: u64,
}

/// Stops waiting on a send: the app may send to that agent again.
pub(super) async fn stop(
    State(state): State<Arc<AppState>>,
    Json(body): Json<StopBody>,
) -> Json<bool> {
    let stopped = state.agents.stop(body.id);
    let _ = state.changes.send(crate::watch::Change::Agents);
    Json(stopped)
}

#[derive(Deserialize)]
pub(super) struct StartBody {
    host: Host,
    kind: Kind,
    /// A session to open again.
    resume: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Started {
    agent: Agent,
}

/// Opens an agent in a new pane in the repo, and waits until it's ready
/// for a prompt. Returns it, for the tab to talk to.
pub(super) async fn start(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Json(body): Json<StartBody>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, _) = state.open(&at.repo)?;
            let hosts = &state.agents.hosts;
            let pane = hosts.start(body.host, &open.root, body.kind, body.resume.as_deref())?;
            Ok(Started {
                agent: ready(hosts, body.host, &pane, body.kind)?,
            })
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// How long an agent must show, in a terminal that can't tell its
/// state, before it counts as ready: it may still be drawing a question.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// Waits until the new agent in `pane` is ready for a prompt, or asks
/// you something first, like whether to trust the folder. Either way it
/// comes back, once it shows: the tab talks to it from then on.
fn ready(hosts: &Hosts, host: Host, pane: &str, kind: Kind) -> Result<Agent> {
    use kopling_agents::State;
    let start = std::time::Instant::now();
    let mut seen = None;
    let mut untold_since = None;
    loop {
        if let Some(agent) = hosts.get(host, pane).filter(|a| a.kind == kind) {
            let shown = if agent.state == State::Untold {
                untold_since
                    .get_or_insert_with(std::time::Instant::now)
                    .elapsed()
            } else {
                std::time::Duration::ZERO
            };
            if shows_ready(agent.state, shown) {
                return Ok(agent);
            }
            if agent.state != State::Unknown {
                seen = Some(agent);
            }
        }
        if start.elapsed() > std::time::Duration::from_secs(45) {
            return seen.with_context(|| format!("{} didn't start in its new pane.", kind.name()));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// Whether a new agent in `state` may be talked to now. One whose
/// terminal can't tell its state must have shown for `shown` past
/// [`SETTLE`]: its screen says when it asks something, once drawn.
fn shows_ready(state: kopling_agents::State, shown: std::time::Duration) -> bool {
    use kopling_agents::State;
    match state {
        State::Untold => shown >= SETTLE,
        State::Blocked => true,
        s => s.free(),
    }
}

#[cfg(test)]
mod tests {
    use super::{SETTLE, shows_ready};
    use kopling_agents::State;
    use std::time::Duration;

    #[test]
    fn an_untold_agent_is_ready_once_its_screen_settled() {
        assert!(!shows_ready(State::Untold, Duration::ZERO));
        assert!(!shows_ready(
            State::Untold,
            SETTLE - Duration::from_millis(1)
        ));
        assert!(shows_ready(State::Untold, SETTLE));
    }

    #[test]
    fn a_told_agent_is_ready_when_free_or_asking() {
        assert!(shows_ready(State::Idle, Duration::ZERO));
        assert!(shows_ready(State::Blocked, Duration::ZERO));
        assert!(!shows_ready(State::Working, Duration::ZERO));
        assert!(!shows_ready(State::Unknown, Duration::ZERO));
    }
}
