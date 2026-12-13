//! Comments sent to agents, and asks for a summary: each send is
//! followed until the agent answers. A comment's answer is added to its
//! thread as a reply. A summary arrives by itself: the agent writes it
//! with `kopling summary`.
//!
//! The agent's state says when it's done, and its session's transcript
//! says what it answered: see `kopling_agents::answer`. Sends are kept
//! here, in memory: the app shows them while it waits.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kopling_agents::{Host, Hosts, Kind, State};
use serde::Serialize;

use crate::state::AppState;
use crate::watch::Change;

/// How often a send is checked.
const EVERY: Duration = Duration::from_secs(1);
/// How long an agent may stay free with the prompt in its session and no
/// answer after it, before there's none. Transcripts can lag a little.
const QUIET: Duration = Duration::from_secs(15);
/// How long the transcript must stay the same before its last answer is
/// taken, when the agent's terminal can't tell whether it's busy. Longer
/// than a usual tool run.
const STILL: Duration = Duration::from_secs(60);
/// How long a prompt may take to show in the session at all.
const ARRIVE: Duration = Duration::from_secs(60);
/// When to stop following a send.
const GIVE_UP: Duration = Duration::from_secs(6 * 60 * 60);
/// How long a send that ended without an answer still shows.
const KEEP: Duration = Duration::from_secs(30 * 60);

/// Where a send is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    /// Sent: the agent hasn't started yet, or is at it.
    Working,
    /// The agent waits for you, in its pane.
    Blocked,
    /// Its answer is on the thread, or it's done writing the summary.
    Answered,
    /// It ended without an answer: `why` says how.
    NoAnswer,
}

/// What a send is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "about", rename_all = "snake_case")]
pub(crate) enum About {
    /// A comment, and its thread's first comment.
    Comment { comment: u64, thread: u64 },
    /// A summary of the change.
    Summary,
}

/// One send, as the app sees it.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Delivery {
    /// Counts up from 1, while the server runs.
    pub id: u64,
    #[serde(flatten)]
    pub about: About,
    #[serde(skip)]
    pub repo: PathBuf,
    pub host: Host,
    pub pane: String,
    pub kind: Kind,
    #[serde(skip)]
    pub session: Option<String>,
    #[serde(skip)]
    pub prompt: String,
    pub status: Status,
    pub why: Option<String>,
    /// You stopped waiting: the app may send again. An answer that comes
    /// later is still added.
    pub stopped: bool,
    #[serde(skip)]
    ended: Option<Instant>,
}

impl Delivery {
    /// The app waits on it: nothing else goes to its agent until it ends.
    fn waiting(&self) -> bool {
        matches!(self.status, Status::Working | Status::Blocked) && !self.stopped
    }
}

/// The agents kopling can reach, and what it sent them.
pub(crate) struct Agents {
    pub hosts: Hosts,
    sends: Mutex<Vec<Delivery>>,
    next: AtomicU64,
}

impl Agents {
    pub(crate) fn new(hosts: Hosts) -> Self {
        Self {
            hosts,
            sends: Mutex::new(Vec::new()),
            next: AtomicU64::new(1),
        }
    }

    fn sends(&self) -> std::sync::MutexGuard<'_, Vec<Delivery>> {
        self.sends.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The sends in `repo` the app should still show: being answered, or
    /// ended without an answer not long ago.
    pub(crate) fn in_repo(&self, repo: &Path) -> Vec<Delivery> {
        let mut sends = self.sends();
        sends.retain(|d| d.ended.is_none_or(|t| t.elapsed() < KEEP));
        sends.iter().filter(|d| d.repo == repo).cloned().collect()
    }

    /// The send the agent in `pane` is still answering, if one is.
    pub(crate) fn busy(&self, host: Host, pane: &str) -> Option<Delivery> {
        self.sends()
            .iter()
            .find(|d| d.host == host && d.pane == pane && d.waiting())
            .cloned()
    }

    /// Stops waiting on the send `id`.
    pub(crate) fn stop(&self, id: u64) -> bool {
        let mut sends = self.sends();
        let Some(d) = sends.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        d.stopped = true;
        true
    }

    fn update(&self, id: u64, f: impl FnOnce(&mut Delivery)) {
        if let Some(d) = self.sends().iter_mut().find(|d| d.id == id) {
            f(d);
            if !matches!(d.status, Status::Working | Status::Blocked) && d.ended.is_none() {
                d.ended = Some(Instant::now());
            }
        }
    }
}

/// A send just made, to follow.
pub(crate) struct Sent {
    pub about: About,
    pub repo: PathBuf,
    pub host: Host,
    pub pane: String,
    pub kind: Kind,
    pub session: Option<String>,
    pub prompt: String,
}

/// Starts following a send, until its answer is on the thread.
pub(crate) fn follow(state: Arc<AppState>, sent: Sent) {
    let delivery = Delivery {
        id: state.agents.next.fetch_add(1, Ordering::Relaxed),
        about: sent.about,
        repo: sent.repo,
        host: sent.host,
        pane: sent.pane,
        kind: sent.kind,
        session: sent.session,
        prompt: sent.prompt,
        status: Status::Working,
        why: None,
        stopped: false,
        ended: None,
    };
    {
        let mut sends = state.agents.sends();
        // A comment sent again replaces its last send.
        sends.retain(|d| d.about != delivery.about || d.about == About::Summary);
        sends.push(delivery.clone());
    }
    let _ = state.changes.send(Change::Agents);
    tokio::spawn(async move {
        let mut watch = Watch::new(&delivery, Instant::now());
        let mut shutdown = state.shutdown.clone();
        loop {
            tokio::select! {
                _ = tokio::time::sleep(EVERY) => {}
                _ = shutdown.wait_for(|stop| *stop) => return,
            }
            let seen = {
                let hosts = state.agents.hosts.clone();
                let d = delivery.clone();
                let transcript = watch.transcript.clone();
                tokio::task::spawn_blocking(move || look(&hosts, &d, transcript)).await
            };
            let Ok(seen) = seen else { continue };
            if seen.transcript.is_some() {
                watch.transcript = seen.transcript.clone();
            }
            let step = watch.step(&seen, Instant::now());
            let before = state
                .agents
                .sends()
                .iter()
                .find(|d| d.id == delivery.id)
                .map(|d| d.status);
            match step {
                Step::Wait(status) => {
                    if before != Some(status) {
                        state.agents.update(delivery.id, |d| d.status = status);
                        let _ = state.changes.send(Change::Agents);
                    }
                }
                Step::Answer(_) if delivery.about == About::Summary => {
                    // The summary came, or didn't, by `kopling summary`.
                    state
                        .agents
                        .update(delivery.id, |d| d.status = Status::Answered);
                    let _ = state.changes.send(Change::Agents);
                    return;
                }
                Step::Answer(text) => {
                    let author = delivery.kind.name().to_string();
                    let About::Comment { thread, .. } = delivery.about else {
                        return;
                    };
                    let saved = tokio::task::spawn_blocking(move || {
                        kopling_comments::Store::open()?.reply(
                            thread,
                            &author,
                            &text,
                            kopling_comments::Source::Cli,
                        )
                    })
                    .await;
                    match saved {
                        Ok(Ok(_)) => state.agents.update(delivery.id, |d| {
                            d.status = Status::Answered;
                        }),
                        Ok(Err(e)) => {
                            kopling_log::warn!("couldn't add the agent's answer: {e:#}");
                            state.agents.update(delivery.id, |d| {
                                d.status = Status::NoAnswer;
                                d.why = Some(format!("Its answer couldn't be saved: {e:#}"));
                            });
                        }
                        Err(_) => {}
                    }
                    let _ = state.changes.send(Change::Agents);
                    return;
                }
                Step::End(why) => {
                    state.agents.update(delivery.id, |d| {
                        d.status = Status::NoAnswer;
                        d.why = Some(why);
                    });
                    let _ = state.changes.send(Change::Agents);
                    return;
                }
            }
        }
    });
}

/// What a look at the agent found.
#[derive(Debug, Clone, Default)]
struct Seen {
    /// `None`: the pane is gone, or runs no agent.
    state: Option<State>,
    /// It runs another session now.
    other_session: bool,
    transcript: Option<PathBuf>,
    /// The prompt shows in the transcript.
    arrived: bool,
    answer: Option<String>,
    /// How long the transcript is, to tell when it stops changing.
    size: Option<u64>,
}

/// Looks at the agent and its transcript. Blocks.
fn look(hosts: &Hosts, d: &Delivery, transcript: Option<PathBuf>) -> Seen {
    let agent = hosts.get(d.host, &d.pane);
    let other_session = match (&agent, &d.session) {
        (Some(a), Some(want)) => a.session.as_ref().is_some_and(|s| s != want),
        _ => false,
    };
    let transcript = transcript
        .or_else(|| {
            let session = d
                .session
                .as_deref()
                .or(agent.as_ref()?.session.as_deref())?;
            d.kind.transcript(session, &hosts.home)
        })
        .or_else(|| {
            // No session to go by, like pi or Codex in Rex: the session
            // in its folder that the prompt shows in.
            let cwd = agent.as_ref().map_or(d.repo.as_path(), |a| a.cwd.as_path());
            d.kind.transcript_with(cwd, &hosts.home, &d.prompt)
        });
    let (arrived, answer, size) = match &transcript {
        Some(path) => {
            kopling_agents::answer::refresh(d.kind, path);
            (
                kopling_agents::answer::arrived(d.kind, path, &d.prompt),
                kopling_agents::answer::read(d.kind, path, &d.prompt),
                std::fs::metadata(path).ok().map(|m| m.len()),
            )
        }
        None => (false, None, None),
    };
    Seen {
        state: agent.map(|a| a.state),
        other_session,
        transcript,
        arrived,
        answer,
        size,
    }
}

/// What to do after a look.
#[derive(Debug, PartialEq)]
enum Step {
    Wait(Status),
    Answer(String),
    End(String),
}

/// What's known about a send, between looks.
struct Watch {
    kind: Kind,
    started: Instant,
    transcript: Option<PathBuf>,
    /// The agent was seen at work since the send.
    worked: bool,
    /// Since when the agent has been free, with the prompt in its session
    /// and nothing after it.
    quiet_since: Option<Instant>,
    /// The transcript's size, and since when it has been that size.
    still: Option<(u64, Instant)>,
}

impl Watch {
    fn new(d: &Delivery, now: Instant) -> Self {
        Self {
            kind: d.kind,
            started: now,
            transcript: None,
            worked: false,
            quiet_since: None,
            still: None,
        }
    }

    fn step(&mut self, seen: &Seen, now: Instant) -> Step {
        let name = self.kind.name();
        let Some(state) = seen.state else {
            return Step::End(format!("{name} isn't running any more."));
        };
        if seen.other_session {
            return Step::End("Another session runs in that pane now.".to_string());
        }
        if now - self.started > GIVE_UP {
            return Step::End(format!("{name} didn't answer for 6 hours."));
        }
        if state == State::Untold {
            return self.untold(seen, now);
        }
        match state {
            State::Working => {
                self.worked = true;
                self.quiet_since = None;
                return Step::Wait(Status::Working);
            }
            State::Blocked => {
                self.worked = true;
                return Step::Wait(Status::Blocked);
            }
            _ => {}
        }
        if !state.free() {
            // Unknown, or an error: it may still answer.
            return Step::Wait(Status::Working);
        }
        if let Some(answer) = &seen.answer {
            return Step::Answer(answer.clone());
        }
        if seen.transcript.is_none() {
            // Nothing to read the answer from: done once it worked.
            if self.worked {
                return Step::End(format!("{name} is done. Its answer is in its pane."));
            }
            if now - self.started > ARRIVE {
                return Step::End(format!("{name} never started on it."));
            }
            return Step::Wait(Status::Working);
        }
        if !seen.arrived {
            if now - self.started > ARRIVE {
                return Step::End(format!("The prompt never showed in {name}'s session."));
            }
            return Step::Wait(Status::Working);
        }
        let quiet = *self.quiet_since.get_or_insert(now);
        if now - quiet > QUIET {
            return Step::End(format!("{name} finished without an answer."));
        }
        Step::Wait(Status::Working)
    }

    /// When its terminal can't tell whether it's busy, only the transcript
    /// says: its last answer, once it has stopped changing.
    fn untold(&mut self, seen: &Seen, now: Instant) -> Step {
        let name = self.kind.name();
        if seen.transcript.is_none() || !seen.arrived {
            if now - self.started > ARRIVE {
                return Step::End(format!("{name}'s answer is in its pane."));
            }
            return Step::Wait(Status::Working);
        }
        let size = seen.size.unwrap_or_default();
        let since = match self.still {
            Some((s, since)) if s == size => since,
            _ => {
                self.still = Some((size, now));
                now
            }
        };
        match &seen.answer {
            Some(answer) if now - since > STILL => Step::Answer(answer.clone()),
            _ => Step::Wait(Status::Working),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(now: Instant) -> Watch {
        Watch {
            kind: Kind::ClaudeCode,
            started: now,
            transcript: None,
            worked: false,
            quiet_since: None,
            still: None,
        }
    }

    fn seen(state: State) -> Seen {
        Seen {
            state: Some(state),
            transcript: Some("/t.jsonl".into()),
            arrived: true,
            ..Seen::default()
        }
    }

    #[test]
    fn its_answer_comes_once_its_free() {
        let t = Instant::now();
        let mut w = watch(t);
        // Still at its last turn, or just starting: no answer yet.
        assert_eq!(w.step(&seen(State::Done), t), Step::Wait(Status::Working));
        assert_eq!(
            w.step(&seen(State::Working), t),
            Step::Wait(Status::Working)
        );
        let mut busy = seen(State::Working);
        busy.answer = Some("Reading the file first.".into());
        assert_eq!(w.step(&busy, t), Step::Wait(Status::Working));
        let mut done = seen(State::Done);
        done.answer = Some("Done.".into());
        assert_eq!(w.step(&done, t), Step::Answer("Done.".into()));
    }

    #[test]
    fn blocked_waits_for_you() {
        let t = Instant::now();
        let mut w = watch(t);
        assert_eq!(
            w.step(&seen(State::Blocked), t),
            Step::Wait(Status::Blocked)
        );
    }

    #[test]
    fn a_gone_agent_or_another_session_ends_it() {
        let t = Instant::now();
        let gone = Seen::default();
        assert!(matches!(watch(t).step(&gone, t), Step::End(_)));
        let mut other = seen(State::Idle);
        other.other_session = true;
        assert!(matches!(watch(t).step(&other, t), Step::End(_)));
    }

    #[test]
    fn free_with_nothing_said_ends_after_a_while() {
        let t = Instant::now();
        let mut w = watch(t);
        assert_eq!(w.step(&seen(State::Idle), t), Step::Wait(Status::Working));
        let later = t + QUIET + Duration::from_secs(1);
        assert!(matches!(w.step(&seen(State::Idle), later), Step::End(_)));
    }

    #[test]
    fn a_prompt_that_never_arrives_ends_it() {
        let t = Instant::now();
        let mut w = watch(t);
        let mut not_yet = seen(State::Idle);
        not_yet.arrived = false;
        assert_eq!(w.step(&not_yet, t), Step::Wait(Status::Working));
        assert!(matches!(
            w.step(&not_yet, t + ARRIVE + Duration::from_secs(1)),
            Step::End(_)
        ));
    }

    #[test]
    fn without_a_transcript_done_is_after_it_worked() {
        let t = Instant::now();
        let mut w = watch(t);
        let blind = |state| Seen {
            state: Some(state),
            ..Seen::default()
        };
        assert_eq!(w.step(&blind(State::Idle), t), Step::Wait(Status::Working));
        assert_eq!(
            w.step(&blind(State::Working), t),
            Step::Wait(Status::Working)
        );
        assert!(
            matches!(w.step(&blind(State::Done), t), Step::End(why) if why.contains("is done"))
        );
    }

    #[test]
    fn untold_answers_once_the_transcript_is_still() {
        let t = Instant::now();
        let mut w = watch(t);
        let at = |size, answer: Option<&str>| Seen {
            size: Some(size),
            answer: answer.map(str::to_string),
            ..seen(State::Untold)
        };
        // Said something, and still writing.
        assert_eq!(
            w.step(&at(10, Some("Reading.")), t),
            Step::Wait(Status::Working)
        );
        let a = t + STILL - Duration::from_secs(1);
        assert_eq!(
            w.step(&at(20, Some("Done.")), a),
            Step::Wait(Status::Working)
        );
        // The same size for a while: that's its answer.
        assert_eq!(
            w.step(&at(20, Some("Done.")), a + STILL + Duration::from_secs(1)),
            Step::Answer("Done.".into())
        );
    }

    #[test]
    fn untold_with_nothing_said_keeps_waiting() {
        let t = Instant::now();
        let mut w = watch(t);
        let quiet = Seen {
            size: Some(5),
            ..seen(State::Untold)
        };
        assert_eq!(w.step(&quiet, t), Step::Wait(Status::Working));
        assert_eq!(w.step(&quiet, t + STILL * 10), Step::Wait(Status::Working));
    }

    #[test]
    fn untold_without_a_transcript_points_to_the_pane() {
        let t = Instant::now();
        let mut w = watch(t);
        let blind = Seen {
            state: Some(State::Untold),
            ..Seen::default()
        };
        assert_eq!(w.step(&blind, t), Step::Wait(Status::Working));
        assert!(matches!(
            w.step(&blind, t + ARRIVE + Duration::from_secs(1)),
            Step::End(why) if why.contains("in its pane")
        ));
    }
}
