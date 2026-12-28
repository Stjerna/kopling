//! Comments go to an agent: the session in a terminal pane that a
//! tab talks to, and the comments it's still answering.
//!
//! - `data.rs`: what `/api/agents` sends, and what's decided from it (no
//!   GPUI).
//! - `picker.rs`: the dialog to choose a session, or open a new one.
//! - Here: the tab's connections, kept in the tab only, and its sends.
//!
//! A tab has a connection per repo for its line comments, and one for
//! the summary's comments: the same, unless you choose another. Closing
//! the tab forgets them. With a default agent and terminal in Settings ›
//! Agents, each repo starts connected to a new session of it, which
//! opens with the first comment. The agent that opened the canvas wins
//! over it. Each comment you write is sent; nothing else
//! goes to that agent until it answers, or you stop waiting.

pub mod data;
pub mod picker;
#[cfg(all(test, feature = "shot"))]
mod tests_ui;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;

use gpui_kit::*;

use crate::api;
use crate::repo::model::{Dialog, Model};
use data::{Agent, Connection, Delivery, Host, Kind, Listed};

/// Which comments a connection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For {
    /// Comments on lines.
    Comments,
    /// Comments on the summary: on the whole change.
    Summary,
    /// Answers in one thread, by its first comment: they go where you
    /// choose for it, else where it went last, else where the tab's
    /// comments go.
    Thread(u64),
}

/// What to do once a session is chosen: send the comment that asked.
pub type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// The picker, while it shows.
pub struct Picker {
    pub repo: String,
    pub for_: For,
    /// Where it goes now, when the tab's connection doesn't say: a
    /// thread's last pane.
    pub current: Option<Connection>,
    /// `None` while it loads.
    /// `Err` when the list couldn't be read: it's in the log.
    pub listed: Option<Result<Listed, ()>>,
    /// The kind a new session would be.
    pub kind: Kind,
    /// A kind was clicked: where to open it shows.
    pub picked: bool,
    /// A new session opening, by what it says.
    pub starting: Option<String>,
    then: Option<Then>,
}

/// The tab's agents, in `Model::agents`.
#[derive(Default)]
pub struct State {
    /// A terminal kopling knows is on this computer. `None` until the
    /// server says.
    pub available: Option<bool>,
    pub hosts: Vec<Host>,
    /// Each repo's connection for line comments.
    connections: HashMap<String, Connection>,
    /// Each repo's own connection for the summary's comments. None:
    /// the same as the line comments'.
    summary: HashMap<String, Connection>,
    /// The pane chosen for a thread's answers, by repo and the thread's
    /// first comment.
    threads: HashMap<(String, u64), Connection>,
    /// Each repo's sends, as the server said last.
    pub sends: HashMap<String, Vec<Delivery>>,
    pub picker: Option<Picker>,
    started: bool,
    /// Repos whose opener was looked for already: once per tab, so a
    /// disconnect stays.
    openers_tried: std::collections::HashSet<String>,
    /// The default terminal and agent from Settings › Agents.
    pub default: Option<(Host, Kind)>,
    /// Repos the default was given to already: once per tab, so a
    /// disconnect stays.
    defaults_given: std::collections::HashSet<String>,
}

impl State {
    /// `repo` has a connection you chose, or its opener's: not none, and
    /// not the default's new session.
    fn has_own(&self, repo: &str) -> bool {
        let default = self
            .default
            .map(|(host, kind)| Connection::new_session(host, kind));
        match self.connections.get(repo) {
            None => false,
            Some(c) => default.as_ref() != Some(c),
        }
    }

    /// Gives each of `repos` with no connection yet a new session of the
    /// default, when there is one and its terminal is here. Once per
    /// repo. Whether any got one.
    fn give_default(&mut self, repos: &[&str]) -> bool {
        let Some((host, kind)) = self.default else {
            return false;
        };
        if !self.hosts.contains(&host) {
            return false;
        }
        let mut changed = false;
        for repo in repos {
            if !self.defaults_given.insert(repo.to_string()) {
                continue;
            }
            if let Entry::Vacant(e) = self.connections.entry(repo.to_string()) {
                e.insert(Connection::new_session(host, kind));
                changed = true;
            }
        }
        changed
    }

    /// Comments can go to agents: kopling's own comments show.
    pub fn on(&self) -> bool {
        self.available == Some(true)
    }

    /// The agent comments `for_` go to in `repo`.
    pub fn connection(&self, repo: &str, for_: For) -> Option<&Connection> {
        match for_ {
            For::Summary => self
                .summary
                .get(repo)
                .or_else(|| self.connections.get(repo)),
            For::Comments => self.connections.get(repo),
            For::Thread(root) => self
                .threads
                .get(&(repo.to_string(), root))
                .or_else(|| self.connections.get(repo)),
        }
    }

    /// Where an answer in `thread` goes: the pane chosen for it, else
    /// the pane it went to last, else where the tab's comments go.
    pub fn reply_to(
        &self,
        repo: &str,
        thread: &crate::comments::data::Thread,
    ) -> Option<Connection> {
        let root = thread.root().id;
        if let Some(c) = self.threads.get(&(repo.to_string(), root)) {
            return Some(c.clone());
        }
        let last = thread
            .comments
            .iter()
            .rev()
            .find_map(|c| c.sent_to.as_ref())
            .and_then(Connection::sent);
        last.or_else(|| self.connections.get(repo).cloned())
    }

    /// Why an answer in `thread` can't go now, or `None` when it can.
    pub fn reply_held(&self, repo: &str, thread: &crate::comments::data::Thread) -> Option<String> {
        let to = self.reply_to(repo, thread)?;
        let d = data::waiting_on(self.sends(repo), &to)?;
        Some(waiting_words(d))
    }

    /// The summary's comments go where the line comments go.
    pub fn summary_same(&self, repo: &str) -> bool {
        !self.summary.contains_key(repo)
    }

    pub fn sends(&self, repo: &str) -> &[Delivery] {
        self.sends.get(repo).map_or(&[], Vec::as_slice)
    }

    /// The comment the agent for `for_` is still answering, if one is.
    pub fn waiting(&self, repo: &str, for_: For) -> Option<&Delivery> {
        data::waiting_on(self.sends(repo), self.connection(repo, for_)?)
    }

    /// Why a comment can't go now, or `None` when it can.
    pub fn held(&self, repo: &str, for_: For) -> Option<String> {
        let d = self.waiting(repo, for_)?;
        Some(waiting_words(d))
    }
}

/// The default terminal and agent in Settings › Agents, when both are
/// set.
fn default_agent(status: &crate::settings::data::Status) -> Option<(Host, Kind)> {
    let word = |key: &str| status.settings.iter().find(|s| s.key == key)?.value.clone();
    let host = serde_json::from_value(word("default_agent.terminal")?).ok()?;
    let kind = serde_json::from_value(word("default_agent.agent")?).ok()?;
    Some((host, kind))
}

/// Why nothing else can go to the agent of `d` yet.
fn waiting_words(d: &Delivery) -> String {
    let last = match d.about {
        data::About::Comment { .. } => "your last comment",
        data::About::Summary => "the summary you asked for",
    };
    format!("Waiting for {}'s answer to {last}.", d.kind.name())
}

impl Model {
    /// Asks the server whether a terminal kopling knows is here, once per
    /// tab.
    pub fn start_agents(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.agents.started, true) {
            return;
        }
        let Some(repo) = self.repos.first().map(|r| r.path.clone()) else {
            return;
        };
        let server = self.server.clone();
        let work = cx.background_spawn(async move {
            let default = api::settings::get(&server)
                .ok()
                .and_then(|s| default_agent(&s));
            (api::agents::list(&server, &repo), default)
        });
        cx.spawn(async move |this, cx| {
            let (listed, default) = work.await;
            let _ = this.update(cx, |m, cx| {
                m.agents.default = default;
                match listed {
                    Ok(l) => {
                        m.agents.available = Some(l.available);
                        m.agents.hosts = l.hosts;
                    }
                    Err(e) => {
                        kopling_log::warn!("couldn't ask for agents: {e:#}");
                        m.agents.available = Some(false);
                    }
                }
                m.give_default_agent(cx);
                // Its comments show now, or not.
                m.place_comments(true, cx);
                m.comments.version += 1;
                m.refresh_sends(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Connects each repo with no connection yet to the agent that
    /// opened it, like the one that called `open_canvas`. You can still
    /// change it, or disconnect.
    pub fn connect_openers(&mut self, cx: &mut Context<Self>) {
        self.give_default_agent(cx);
        let wanted: Vec<(String, api::repo::Opener)> = self
            .repos
            .iter()
            .filter(|r| !self.agents.has_own(&r.path))
            .filter_map(|r| Some((r.path.clone(), r.info.as_ref()?.opener.clone()?)))
            .filter(|(path, _)| !self.agents.openers_tried.contains(path))
            .collect();
        if wanted.is_empty() {
            return;
        }
        for (path, _) in &wanted {
            self.agents.openers_tried.insert(path.clone());
        }
        let server = self.server.clone();
        let work = cx.background_spawn(async move {
            wanted
                .into_iter()
                .filter_map(|(repo, opener)| {
                    let listed = api::agents::list(&server, &repo)
                        .inspect_err(|e| kopling_log::warn!("couldn't ask for agents: {e:#}"))
                        .ok()?;
                    let agent = data::in_pane(&listed.agents, opener.host, &opener.pane)?;
                    Some((repo, Connection::of(agent)))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let found = work.await;
            let _ = this.update(cx, |m, cx| {
                let mut changed = false;
                for (repo, c) in found {
                    // You chose one while it looked: yours stays. The
                    // default gives way.
                    if m.agents.has_own(&repo) {
                        continue;
                    }
                    m.agents.connections.insert(repo, c);
                    changed = true;
                }
                if changed {
                    m.comments.version += 1;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Connects each repo with no connection yet to a new session of the
    /// default agent in the default terminal, when Settings has one and
    /// that terminal is here. Once per repo.
    pub fn give_default_agent(&mut self, cx: &mut Context<Self>) {
        let repos: Vec<&str> = self.repos.iter().map(|r| r.path.as_str()).collect();
        if self.agents.give_default(&repos) {
            self.comments.version += 1;
            cx.notify();
        }
    }

    /// Reads the sends again, for each repo.
    pub fn refresh_sends(&mut self, cx: &mut Context<Self>) {
        if !self.agents.on() {
            return;
        }
        let server = self.server.clone();
        let repos: Vec<String> = self.repos.iter().map(|r| r.path.clone()).collect();
        let work = cx.background_spawn(async move {
            repos
                .into_iter()
                .filter_map(|repo| api::agents::sends(&server, &repo).ok().map(|s| (repo, s)))
                .collect::<HashMap<_, _>>()
        });
        cx.spawn(async move |this, cx| {
            let sends = work.await;
            let _ = this.update(cx, |m, cx| {
                if m.agents.sends != sends {
                    m.agents.sends = sends;
                    m.comments.version += 1;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens the picker, to choose where comments `for_` go in `repo`.
    /// `then` runs once one is chosen: the comment that asked is sent.
    pub fn open_picker(
        &mut self,
        repo: String,
        for_: For,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) {
        self.open_picker_at(repo, for_, None, then, cx);
    }

    /// The picker, with `current` as where it goes now when the tab's
    /// connection doesn't say, like a thread's last pane.
    pub fn open_picker_at(
        &mut self,
        repo: String,
        for_: For,
        current: Option<Connection>,
        then: Option<Then>,
        cx: &mut Context<Self>,
    ) {
        let kind = current
            .as_ref()
            .or_else(|| self.agents.connection(&repo, for_))
            .map(|c| c.kind)
            .or(self.agents.default.map(|d| d.1))
            .unwrap_or(Kind::ClaudeCode);
        self.agents.picker = Some(Picker {
            repo: repo.clone(),
            for_,
            current,
            listed: None,
            kind,
            picked: false,
            starting: None,
            then,
        });
        self.open_dialog(Dialog::Agents, cx);
        self.list_agents(cx);
    }

    /// Reads the picker's list of agents again.
    pub fn list_agents(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.agents.picker else { return };
        let (server, repo) = (self.server.clone(), p.repo.clone());
        let work = cx.background_spawn(async move { api::agents::list(&server, &repo) });
        cx.spawn(async move |this, cx| {
            let listed = work
                .await
                .map_err(|e| kopling_log::warn!("couldn't list the agents: {e:#}"));
            let _ = this.update(cx, |m, cx| {
                if let Some(p) = &mut m.agents.picker {
                    p.listed = Some(listed);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Comments of the picker's kind go to `agent` from now on.
    pub fn choose_agent(&mut self, agent: &Agent, window: &mut Window, cx: &mut Context<Self>) {
        self.connect(Some(Connection::of(agent)), window, cx);
    }

    /// The summary's comments go where the line comments go.
    pub fn choose_same(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.agents.picker else { return };
        let repo = p.repo.clone();
        self.agents.summary.remove(&repo);
        if self.agents.connections.contains_key(&repo) {
            self.finish_picking(window, cx);
        } else {
            // Nowhere yet: choose for both.
            if let Some(p) = &mut self.agents.picker {
                p.for_ = For::Comments;
            }
            cx.notify();
        }
    }

    /// Connects, or with `None` disconnects, what the picker is for.
    fn connect(&mut self, to: Option<Connection>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.agents.picker else { return };
        let (repo, for_) = (p.repo.clone(), p.for_);
        let a = &mut self.agents;
        match (for_, to) {
            (For::Comments, Some(c)) => drop(a.connections.insert(repo, c)),
            (For::Comments, None) => drop(a.connections.remove(&repo)),
            (For::Summary, Some(c)) => drop(a.summary.insert(repo, c)),
            (For::Summary, None) => drop(a.summary.remove(&repo)),
            (For::Thread(root), Some(c)) => drop(a.threads.insert((repo, root), c)),
            (For::Thread(root), None) => drop(a.threads.remove(&(repo, root))),
        }
        self.finish_picking(window, cx);
    }

    /// Closes the picker, and sends the comment that opened it.
    fn finish_picking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then = self.agents.picker.take().and_then(|p| p.then);
        if self.dialog == Some(Dialog::Agents) {
            self.dialog = None;
        }
        self.comments.version += 1;
        cx.notify();
        // After this update: the comment reads the tab's model.
        if let Some(then) = then {
            window.defer(cx, move |window, cx| then(window, cx));
        }
    }

    pub fn disconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.agents.picker {
            p.then = None;
        }
        self.connect(None, window, cx);
    }

    /// The kind a new session in the picker would be.
    pub fn pick_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.agents.picker {
            p.kind = kind;
            p.picked = true;
            cx.notify();
        }
    }

    /// Opens a session of the picker's kind in a new pane in `host`: a
    /// new one, or `resume` again. Connects to it once it shows.
    pub fn start_agent(
        &mut self,
        host: Host,
        resume: Option<(Kind, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = &mut self.agents.picker else {
            return;
        };
        if p.starting.is_some() {
            return;
        }
        let kind = resume.as_ref().map_or(p.kind, |(k, _)| *k);
        p.starting = Some(match &resume {
            Some(_) => format!(
                "Opening the {} session again in {}…",
                kind.name(),
                host.name()
            ),
            None => format!("Opening {} in {}…", kind.name(), host.name()),
        });
        cx.notify();
        let (server, repo) = (self.server.clone(), p.repo.clone());
        let session = resume.map(|(_, s)| s);
        let work = cx.background_spawn(async move {
            api::agents::start(&server, &repo, host, kind, session.as_deref())
        });
        cx.spawn_in(window, async move |this, cx| {
            let started = work.await;
            let _ = this.update_in(cx, |m, window, cx| {
                let Some(p) = &mut m.agents.picker else {
                    return;
                };
                p.starting = None;
                match started {
                    Ok(agent) => m.choose_agent(&agent, window, cx),
                    Err(e) => {
                        kopling_log::warn!(
                            "couldn't open {} in {}: {e:#}",
                            kind.name(),
                            host.name()
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Stops waiting for the answer to the send `id`: the next comment can
    /// go.
    pub fn stop_waiting(&mut self, id: u64, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::agents::stop(&server, id) });
        cx.spawn(async move |this, cx| {
            let _ = work.await;
            let _ = this.update(cx, |m, cx| m.refresh_sends(cx));
        })
        .detach();
    }

    /// The new session of the picker's kind in `host` is where comments
    /// go from now on. It opens with the first comment: see
    /// [`open_pending`](Self::open_pending).
    pub fn choose_new(&mut self, host: Host, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.agents.picker else { return };
        let to = Connection::new_session(host, p.kind);
        self.connect(Some(to), window, cx);
    }

    /// Opens the new session `pending` stands for, and puts it in its
    /// place wherever the tab has it. Then `then` runs, with why it
    /// failed if it did: the comment that asked goes next.
    pub fn open_pending(
        &mut self,
        repo: String,
        pending: Connection,
        then: impl FnOnce(Result<(), String>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = self.server.clone();
        let (r, p) = (repo.clone(), pending.clone());
        let work = cx
            .background_spawn(async move { api::agents::start(&server, &r, p.host, p.kind, None) });
        cx.spawn_in(window, async move |this, cx| {
            let started = work.await.map_err(|e| format!("{e:#}"));
            let _ = this.update_in(cx, |m, window, cx| {
                let done = started.map(|agent| {
                    let real = Connection::of(&agent);
                    let a = &mut m.agents;
                    let maps = [&mut a.connections, &mut a.summary];
                    for map in maps {
                        if map.get(&repo) == Some(&pending) {
                            map.insert(repo.clone(), real.clone());
                        }
                    }
                    for (key, c) in a.threads.iter_mut() {
                        if key.0 == repo && *c == pending {
                            *c = real.clone();
                        }
                    }
                    m.comments.version += 1;
                    cx.notify();
                });
                // After this update: what asked reads the tab's model.
                window.defer(cx, move |window, cx| then(done, window, cx));
            });
        })
        .detach();
    }

    /// A comment went: read the comments and the sends again.
    pub fn sent_to_agent(&mut self, cx: &mut Context<Self>) {
        self.refresh_comments(cx);
        self.refresh_sends(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Connection, Host, Kind, State, default_agent};

    fn state(default: Option<(Host, Kind)>, hosts: &[Host]) -> State {
        State {
            default,
            hosts: hosts.to_vec(),
            ..State::default()
        }
    }

    fn pane(id: &str) -> Connection {
        Connection {
            host: Host::Tmux,
            pane: id.into(),
            kind: Kind::ClaudeCode,
            session: None,
            elsewhere: false,
        }
    }

    #[test]
    fn the_default_is_read_from_settings() {
        let status: crate::settings::data::Status = serde_json::from_value(serde_json::json!({
            "settings": [
                { "key": "default_agent.agent", "value": "claude_code" },
                { "key": "default_agent.terminal", "value": "tmux" },
            ]
        }))
        .unwrap();
        assert_eq!(default_agent(&status), Some((Host::Tmux, Kind::ClaudeCode)));
        // Both are needed.
        let half: crate::settings::data::Status = serde_json::from_value(serde_json::json!({
            "settings": [{ "key": "default_agent.agent", "value": "claude_code" }]
        }))
        .unwrap();
        assert_eq!(default_agent(&half), None);
    }

    #[test]
    fn each_repo_gets_the_default_once() {
        let default = (Host::Tmux, Kind::ClaudeCode);
        let mut s = state(Some(default), &[Host::Tmux]);
        assert!(s.give_default(&["/a", "/b"]));
        let new = Connection::new_session(Host::Tmux, Kind::ClaudeCode);
        assert_eq!(s.connections.get("/a"), Some(&new));
        // Disconnected later: it stays so.
        s.connections.remove("/a");
        assert!(!s.give_default(&["/a"]));
        assert_eq!(s.connections.get("/a"), None);
    }

    #[test]
    fn a_chosen_agent_is_kept() {
        let mut s = state(Some((Host::Tmux, Kind::ClaudeCode)), &[Host::Tmux]);
        s.connections.insert("/a".into(), pane("%3"));
        assert!(!s.give_default(&["/a"]));
        assert_eq!(s.connections.get("/a"), Some(&pane("%3")));
        assert!(s.has_own("/a"));
    }

    #[test]
    fn the_default_is_not_the_repos_own() {
        let mut s = state(Some((Host::Tmux, Kind::ClaudeCode)), &[Host::Tmux]);
        assert!(!s.has_own("/a"));
        s.give_default(&["/a"]);
        assert!(!s.has_own("/a"));
    }

    #[test]
    fn no_default_without_its_terminal() {
        let mut s = state(Some((Host::Kitty, Kind::ClaudeCode)), &[Host::Tmux]);
        assert!(!s.give_default(&["/a"]));
        let mut none = state(None, &[Host::Tmux]);
        assert!(!none.give_default(&["/a"]));
        assert!(none.connections.is_empty());
    }
}
