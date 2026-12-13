//! The summary an agent wrote of the changes, with `kopling summary` or
//! the MCP tools: the Summary panel, the flags on cards, and Ask for a
//! summary, which asks the summary's agent to write one.
//!
//! - `data.rs`: what `/api/summary` sends (no GPUI).
//! - `links.rs`: file links like `src/a.rs#L3-L9` (no GPUI).
//! - `checklist.rs`: the flags ticked off (no GPUI).
//! - `writing.rs`: each repo's ask, and its words (no GPUI).
//! - `steps.rs`: the summary's steps (no GPUI). Picking one is here.
//! - `panel.rs`: the Summary panel, on **S**, Ask for a summary, and
//!   Remove….
//! - Here: the tab's summary, kept fresh, the top bar's button, and the
//!   flag on a card.
//!
//! The diff panel shows a file's flags under "The summary says":
//! `diff/sections.rs`.

pub mod checklist;
pub mod data;
pub mod links;
pub mod panel;
pub mod steps;
pub mod writing;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::Duration;

use crate::agents::data::{About, summary_send};
use crate::agents::{For, Then};

use gpui_kit::*;

use crate::api;
use crate::cards::{Mark, Marks};
use crate::graph::DiffRange;
use crate::keys::{self, Fit, NextStep, PickStep, PreviousStep, TickStep, ToggleSummary};
use crate::repo::model::Model;
use crate::server::Server;
use crate::theme::Palette;
use checklist::Checklist;
use data::{Flag, Level, View};
use steps::TabStep;
use writing::Ask;

/// The step being reviewed, and its files.
#[derive(Debug, PartialEq)]
pub struct Picked {
    pub step: TabStep,
    pub paths: HashSet<String>,
}

impl Picked {
    fn new(step: TabStep) -> Self {
        Picked {
            paths: step.paths.iter().cloned().collect(),
            step,
        }
    }
}

/// Remove… on a repo's summary: it asks once first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Removal {
    /// Remove was clicked: it waits for the server.
    pub removing: bool,
    pub error: Option<String>,
}

/// A repo on the canvas, as the panel lists it: its folder, its key, its
/// range and its summary, if it has one.
#[derive(Clone, PartialEq)]
pub struct Part {
    pub repo: String,
    pub key: String,
    pub range: Option<DiffRange>,
    pub view: Option<Rc<View>>,
}

/// The tab's summary, in `Model::summary`.
#[derive(Default)]
pub struct State {
    /// The Summary panel shows.
    pub open: bool,
    /// The first repo's summary of the range that shows, if it has one.
    pub view: Option<Rc<View>>,
    /// Each repo's summary that it has, by the repo's key, with its paths
    /// on the canvas: the key in front.
    pub views: Vec<(String, Rc<View>)>,
    /// The flags by canvas path, "must check" ones first.
    pub flagged: Rc<HashMap<String, Vec<Flag>>>,
    /// Counts up each time `view` changes, so a view can tell.
    pub version: usize,
    /// Each repo's ask for a summary the server doesn't have yet, by
    /// its folder.
    pub asks: HashMap<String, Ask>,
    /// The flags ticked off, of every summary.
    pub checklist: Rc<Checklist>,
    /// Remove… asks, by the repo's folder.
    pub removals: HashMap<String, Removal>,
    /// The card a link under the mouse points at.
    pub lit: Option<String>,
    /// Every summary's steps, in the tab's order.
    pub steps: Rc<Vec<TabStep>>,
    /// The step being reviewed: the canvas shows only its files.
    pub picked: Option<Arc<Picked>>,
    started: bool,
    /// The repos and ranges `views` are of.
    read_for: Option<Vec<(String, DiffRange)>>,
    loading: Option<Task<()>>,
    again: bool,
    _watch: Vec<(Task<()>, Arc<()>)>,
    /// The repos it listens to.
    watched: Vec<String>,
}

impl Model {
    /// Reads the summary, and keeps it fresh when one is written. Once
    /// per tab.
    pub fn start_summary(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.summary.started, true) {
            return;
        }
        self.watch_summary(cx);
        let ticks = cx.background_spawn(async move {
            checklist::file()
                .map(|f| Checklist::read(&f))
                .unwrap_or_default()
        });
        cx.spawn(async move |this, cx| {
            let list = ticks.await;
            let _ = this.update(cx, |m, cx| {
                m.summary.checklist = Rc::new(list);
                m.summary.version += 1;
                cx.notify();
            });
        })
        .detach();
        self.refresh_summary(cx);
    }

    /// Reads the summary of the range that shows again, off the main
    /// thread. Called when a summary changes, and when the changes do:
    /// it may be out of date now.
    pub fn refresh_summary(&mut self, cx: &mut Context<Self>) {
        if !self.summary.started {
            return;
        }
        // One summary per repo, of the range it shows.
        let mut asked = Vec::new();
        let mut keys = Vec::new();
        for r in &self.repos {
            let Some(range) = r.range.clone() else {
                return;
            };
            asked.push((r.path.clone(), range));
            keys.push(r.key.clone());
        }
        if self.summary.loading.is_some() {
            self.summary.again = true;
            return;
        }
        self.watch_summary(cx);
        let server = self.server.clone();
        let list = asked.clone();
        let work = cx.background_spawn(async move {
            list.iter()
                .map(|(path, range)| api::summary::get(&server, path, range))
                .collect::<Vec<_>>()
        });
        self.summary.loading = Some(cx.spawn(async move |this, cx| {
            let results = work.await;
            let _ = this.update(cx, |m, cx| {
                m.summary.loading = None;
                // A failed read keeps what shows, unless it was of
                // other ranges: the next change tries again.
                let other = m.summary.read_for.as_ref() != Some(&asked);
                let failed = results.iter().any(Result::is_err);
                if !failed || other {
                    let views: Vec<(String, View)> = keys
                        .into_iter()
                        .zip(results)
                        .filter_map(|(key, r)| r.ok().flatten().map(|v| (key, v)))
                        .collect();
                    if m.set_summaries(views) {
                        m.sync_steps(cx);
                        cx.notify();
                    }
                }
                m.summary.read_for = Some(asked);
                if std::mem::take(&mut m.summary.again) {
                    m.refresh_summary(cx);
                }
            });
        }));
    }

    /// Listens to each repo on the canvas for new summaries.
    fn watch_summary(&mut self, cx: &mut Context<Self>) {
        let now: Vec<String> = self.repos.iter().map(|r| r.path.clone()).collect();
        if now == self.summary.watched {
            return;
        }
        let server = self.server.clone();
        self.summary._watch = now
            .iter()
            .map(|repo| watch(server.clone(), repo.clone(), cx))
            .collect();
        self.summary.watched = now;
    }

    /// Shows each repo's summary, by its key. True when that changed.
    fn set_summaries(&mut self, views: Vec<(String, View)>) -> bool {
        let views: Vec<(String, View)> = views
            .into_iter()
            .map(|(key, mut v)| {
                for f in &mut v.flags {
                    f.path = data::canvas_path(&key, &f.path);
                }
                for p in &mut v.not_mentioned {
                    *p = data::canvas_path(&key, p);
                }
                for f in v.steps.iter_mut().flat_map(|s| &mut s.files) {
                    f.path = data::canvas_path(&key, &f.path);
                }
                for n in v.steps.iter_mut().flat_map(|s| &mut s.notes) {
                    n.path = data::canvas_path(&key, &n.path);
                }
                v.key = key.clone();
                (key, v)
            })
            .collect();
        let same = views.len() == self.summary.views.len()
            && views
                .iter()
                .zip(&self.summary.views)
                .all(|((k, v), (k2, v2))| k == k2 && v == v2.as_ref());
        if same {
            return false;
        }
        let mut flagged: HashMap<String, Vec<Flag>> = HashMap::new();
        for (_, v) in &views {
            for f in data::sorted(&v.flags) {
                flagged.entry(f.path.clone()).or_default().push(f.clone());
            }
        }
        self.summary.flagged = Rc::new(flagged);
        self.summary.views = views.into_iter().map(|(k, v)| (k, Rc::new(v))).collect();
        self.summary.view = self.summary.views.first().map(|(_, v)| v.clone());
        self.summary.version += 1;
        true
    }

    /// Takes the steps from the summaries again. The picked step follows
    /// to the one it became, and the reading order goes step by step.
    fn sync_steps(&mut self, cx: &mut Context<Self>) {
        let now = steps::steps_of(&self.summary.views);
        if now == *self.summary.steps {
            return;
        }
        let picked = self
            .summary
            .picked
            .as_ref()
            .and_then(|p| steps::follow(&p.step, &now).cloned());
        self.summary.steps = Rc::new(now);
        self.summary.picked = picked.map(|s| Arc::new(Picked::new(s)));
        self.reading_stale();
        self.refilter(cx);
        // The Diff view's cards show the notes.
        if self.options.grouping == kopling_canvas::Grouping::Diff {
            self.lay_out(cx);
        }
    }

    /// Every summary's steps, in the tab's order.
    pub fn steps(&self) -> &[TabStep] {
        &self.summary.steps
    }

    /// The step being reviewed, if one is picked.
    pub fn picked_step(&self) -> Option<&TabStep> {
        self.summary.picked.as_ref().map(|p| &p.step)
    }

    /// Reviews only the step `id`, or the whole change with `None`, and
    /// opens the step's first file. False if that step showed already.
    pub fn pick_step(&mut self, id: Option<&str>, cx: &mut Context<Self>) -> bool {
        if id == self.picked_step().map(|p| p.id.as_str()) {
            return false;
        }
        let step = id.and_then(|id| self.steps().iter().find(|s| s.id == id).cloned());
        let first = step.as_ref().and_then(|s| {
            let changed = self.reading.order.iter().collect::<HashSet<_>>();
            s.paths.iter().find(|p| changed.contains(p)).cloned()
        });
        // A step shows only with its panel: picking one opens it.
        if step.is_some() && !self.summary.open {
            self.summary.open = true;
        }
        self.show_step(step, cx);
        self.selected = None;
        if first.is_some() {
            self.select(first, cx);
        }
        cx.notify();
        true
    }

    /// Shows `step` alone, or the whole change, and fits the canvas to it.
    pub(crate) fn show_step(&mut self, step: Option<TabStep>, cx: &mut Context<Self>) {
        self.summary.picked = step
            .filter(|_| self.view.is_some())
            .map(|s| Arc::new(Picked::new(s)));
        self.refilter(cx);
    }

    /// **.** and **,**: the next or the previous step. Past the last one,
    /// the whole change shows again.
    pub fn step_by(&mut self, forward: bool, cx: &mut Context<Self>) {
        let at = self
            .picked_step()
            .and_then(|p| self.steps().iter().position(|s| s.id == p.id));
        let to =
            steps::neighbor(self.steps().len(), at, forward).map(|i| self.steps()[i].id.clone());
        if to.is_none() && at.is_none() {
            return;
        }
        self.pick_step(to.as_deref(), cx);
    }

    /// The repo folder of the canvas key `key`.
    fn repo_of_key(&self, key: &str) -> Option<String> {
        self.repos
            .iter()
            .find(|r| r.key == key)
            .map(|r| r.path.clone())
    }

    /// The step is ticked off.
    pub fn step_ticked(&self, step: &TabStep) -> bool {
        self.repo_of_key(&step.key).is_some_and(|repo| {
            let summary = checklist::summary_key(&repo, &step.created_at);
            self.summary.checklist.has(&summary, &step.tick_key())
        })
    }

    /// Ticks off each step `path` is in whose changed files are now all
    /// reviewed. A tick taken off by hand comes back only when a file of
    /// the step is reviewed again.
    pub fn tick_done_steps(&mut self, path: &str, cx: &mut Context<Self>) {
        let changed = |p: &str| self.can_review(p);
        let done: Vec<TabStep> = steps::done_by(self.steps(), path, self.reviewed_set(), changed)
            .into_iter()
            .filter(|s| !self.step_ticked(s))
            .cloned()
            .collect();
        for step in done {
            self.tick_step(&step, true, cx);
        }
    }

    /// Ticks a step off, or takes the tick off, and keeps it.
    pub fn tick_step(&mut self, step: &TabStep, on: bool, cx: &mut Context<Self>) {
        let Some(repo) = self.repo_of_key(&step.key) else {
            return;
        };
        let summary = checklist::summary_key(&repo, &step.created_at);
        let mut list = (*self.summary.checklist).clone();
        list.set(&summary, &step.tick_key(), on);
        self.keep_checklist(list, cx);
    }

    /// **S**: opens or closes the Summary panel. Closing it lets go of
    /// the picked step, so the canvas shows every file again.
    pub fn toggle_summary(&mut self, cx: &mut Context<Self>) {
        self.summary.open = !self.summary.open;
        if !self.summary.open {
            self.summary.lit = None;
            // A step shows only with its panel: closing it shows the
            // whole change again.
            if self.summary.picked.is_some() {
                self.show_step(None, cx);
            }
        }
        cx.notify();
    }

    /// Lights the card of the file a link under the mouse points at.
    pub fn light_summary_link(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        if self.summary.lit != path {
            self.summary.lit = path;
            cx.notify();
        }
    }

    /// The flags on the file at `path`, "must check" ones first.
    pub fn summary_flags(&self, path: &str) -> &[Flag] {
        self.summary.flagged.get(path).map_or(&[], Vec::as_slice)
    }

    /// The repos on the canvas, each with its summary, in the tab's
    /// order: the panel's sections.
    pub fn summary_parts(&self) -> Vec<Part> {
        self.repos
            .iter()
            .map(|r| Part {
                repo: r.path.clone(),
                key: r.key.clone(),
                range: r.range.clone(),
                view: self
                    .summary
                    .views
                    .iter()
                    .find(|(k, _)| *k == r.key)
                    .map(|(_, v)| v.clone()),
            })
            .collect()
    }

    /// True while an agent writes `repo`'s summary, or the ask is on
    /// its way.
    pub fn summary_writing(&self, repo: &str) -> bool {
        self.summary.asks.get(repo).is_some_and(|a| a.sending)
            || self
                .agents
                .sends(repo)
                .iter()
                .any(|d| d.about == About::Summary && d.waiting())
    }

    /// Ask for a summary: the summary's agent writes one of the range
    /// that shows, with `kopling summary`. With no agent yet, the picker
    /// opens first; a new session opens first.
    pub fn ask_summary(&mut self, repo: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.summary_writing(&repo) || self.agents.held(&repo, For::Summary).is_some() {
            return;
        }
        let Some(to) = self.agents.connection(&repo, For::Summary).cloned() else {
            let me = cx.entity().downgrade();
            let again = repo.clone();
            let then: Then = Rc::new(move |window: &mut Window, cx: &mut App| {
                let again = again.clone();
                let _ = me.update(cx, |m, cx| m.ask_summary(again, window, cx));
            });
            self.open_picker(repo, For::Summary, Some(then), cx);
            return;
        };
        let Some(range) = self
            .repos
            .iter()
            .find(|r| r.path == repo)
            .and_then(|r| r.range.clone())
        else {
            return;
        };
        self.summary.asks.insert(
            repo.clone(),
            Ask {
                sending: true,
                error: None,
            },
        );
        cx.notify();
        if to.is_new() {
            let me = cx.entity().downgrade();
            let again = repo.clone();
            self.open_pending(
                repo,
                to,
                move |opened, window, cx| {
                    let _ = me.update(cx, |m, cx| match opened {
                        Ok(()) => {
                            m.summary.asks.remove(&again);
                            m.ask_summary(again, window, cx);
                        }
                        Err(e) => m.failed_ask(again, e, cx),
                    });
                },
                window,
                cx,
            );
            return;
        }
        let server = self.server.clone();
        let asked = repo.clone();
        let work =
            cx.background_spawn(async move { api::agents::summary(&server, &asked, &to, &range) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| match result {
                Ok(()) => {
                    m.summary.asks.remove(&repo);
                    m.refresh_sends(cx);
                    cx.notify();
                }
                Err(e) => m.failed_ask(repo, format!("{e:#}"), cx),
            });
        })
        .detach();
    }

    fn failed_ask(&mut self, repo: String, error: String, cx: &mut Context<Self>) {
        self.summary.asks.insert(
            repo,
            Ask {
                sending: false,
                error: Some(error),
            },
        );
        cx.notify();
    }

    /// The agent's ask for `repo`'s summary that the panel shows: being
    /// written, or ended without an answer.
    pub fn summary_send(&self, repo: &str) -> Option<&crate::agents::data::Delivery> {
        summary_send(self.agents.sends(repo))
    }

    /// Ticks off the flags on `path`, once it is reviewed. As with steps,
    /// a tick taken off by hand comes back only when the file is
    /// reviewed again.
    pub fn tick_flags_of(&mut self, path: &str, cx: &mut Context<Self>) {
        let mut list = (*self.summary.checklist).clone();
        let mut changed = false;
        for (key, view) in &self.summary.views {
            let Some(repo) = self.repo_of_key(key) else {
                continue;
            };
            let summary = checklist::summary_key(&repo, &view.created_at);
            for f in view.flags.iter().filter(|f| f.path == path) {
                let flag = checklist::flag_key(f, key);
                if !list.has(&summary, &flag) {
                    list.set(&summary, &flag, true);
                    changed = true;
                }
            }
        }
        if changed {
            self.keep_checklist(list, cx);
        }
    }

    /// Ticks a flag of `view` off, or takes the tick off, and keeps it.
    pub fn tick_flag(&mut self, view: &View, flag: &Flag, on: bool, cx: &mut Context<Self>) {
        let Some(repo) = self
            .repos
            .iter()
            .find(|r| r.key == view.key)
            .map(|r| r.path.clone())
        else {
            return;
        };
        let summary = checklist::summary_key(&repo, &view.created_at);
        let mut list = (*self.summary.checklist).clone();
        list.set(&summary, &checklist::flag_key(flag, &view.key), on);
        self.keep_checklist(list, cx);
    }

    /// Shows `list`, and writes it to its file off the main thread.
    fn keep_checklist(&mut self, list: Checklist, cx: &mut Context<Self>) {
        let json = list.to_json();
        self.summary.checklist = Rc::new(list);
        self.summary.version += 1;
        cx.background_spawn(async move {
            if let Some(file) = checklist::file()
                && let Err(e) = std::fs::write(&file, json)
            {
                kopling_log::warn!("couldn't keep the ticked flags in {}: {e}", file.display());
            }
        })
        .detach();
        cx.notify();
    }

    /// Remove…: asks once first. `None` puts it away: Keep.
    pub fn ask_remove_summary(&mut self, repo: &str, on: bool, cx: &mut Context<Self>) {
        if on {
            self.summary
                .removals
                .insert(repo.to_string(), Removal::default());
        } else {
            self.summary.removals.remove(repo);
        }
        cx.notify();
    }

    /// Remove: removes the repo's summary, to the history, as `kopling
    /// summary clear` does. The panel hears of it like any change.
    pub fn remove_summary(&mut self, repo: String, cx: &mut Context<Self>) {
        let Some(source) = self.repos.iter().find(|r| r.path == repo) else {
            return;
        };
        let Some(range) = source.range.clone() else {
            return;
        };
        let view = self
            .summary
            .views
            .iter()
            .find(|(k, _)| *k == source.key)
            .map(|(_, v)| v.clone());
        self.summary.removals.insert(
            repo.clone(),
            Removal {
                removing: true,
                error: None,
            },
        );
        let server = self.server.clone();
        let asked = repo.clone();
        let work = cx.background_spawn(async move { api::summary::clear(&server, &asked, &range) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| {
                match result {
                    Ok(()) => {
                        m.summary.removals.remove(&repo);
                        if let Some(view) = view {
                            let mut list = (*m.summary.checklist).clone();
                            list.forget(&checklist::summary_key(&repo, &view.created_at));
                            m.keep_checklist(list, cx);
                        }
                        m.refresh_summary(cx);
                    }
                    Err(e) => {
                        m.summary.removals.insert(
                            repo,
                            Removal {
                                removing: false,
                                error: Some(format!("{e:#}")),
                            },
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// Listens to the server's `/api/events` for `summary`, which it sends
/// when a summary is written or cleared, from anywhere. The thread stops
/// when the returned token goes, within 15 seconds.
fn watch(server: Server, repo: String, cx: &mut Context<Model>) -> (Task<()>, Arc<()>) {
    let token = Arc::new(());
    let alive: Weak<()> = Arc::downgrade(&token);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        while alive.strong_count() > 0 {
            let _ = server.stream("/api/events", Some(&repo), |event, _| {
                if alive.strong_count() == 0 {
                    return false;
                }
                match event {
                    "bye" => false,
                    "summary" => tx.send(()).is_ok(),
                    _ => true,
                }
            });
            // The stream ended, maybe with the server: read again once it
            // is back, for what happened meanwhile.
            std::thread::sleep(Duration::from_secs(2));
            if tx.send(()).is_err() {
                return;
            }
        }
    });
    let task = cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let changed = rx.try_iter().count() > 0;
            if changed && this.update(cx, |m, cx| m.refresh_summary(cx)).is_err() {
                return;
            }
        }
    });
    (task, token)
}

/// **Summary** in the top bar, with how many files it flags. It shows
/// once there is a summary, or a pull request's description, or an agent
/// could write one, or while the panel is open.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let s = &m.summary;
    let has_files = m.graph.as_ref().is_some_and(|g| !g.files.is_empty());
    let has_pull = m
        .repos
        .iter()
        .any(|r| m.pull_request_info(&r.path).is_some());
    // With an agent to talk to, the panel asks for a summary and takes
    // comments on the change.
    let can_talk = m.agents.on() && has_files;
    if s.view.is_none() && !s.open && !has_pull && !can_talk {
        return None;
    }
    let model = model.clone();
    Some(
        crate::comments::toggle_icon_button("summary", "icons/file-text.svg", None, s.open, pal)
            .tooltip(crate::widgets::note("Summary", "toggle-summary"))
            .on_click(move |_, _, cx| model.update(cx, |m, cx| m.toggle_summary(cx)))
            .into_any_element(),
    )
}

/// The summary's keys: **S** opens and closes the panel. **.** and
/// **,** go to the next and the previous step, **1** to **9** pick a
/// step, **0** shows the whole change again, or fits the canvas when it
/// shows already. **Shift+R** ticks the picked step off, or takes its
/// tick off.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &ToggleSummary, _, cx| {
        m.toggle_summary(cx)
    }))
    .on_action(keys::on(model, |m, _: &NextStep, _, cx| {
        m.step_by(true, cx)
    }))
    .on_action(keys::on(model, |m, _: &PreviousStep, _, cx| {
        m.step_by(false, cx)
    }))
    .on_action(keys::on(model, |m, _: &TickStep, _, cx| {
        if let Some(step) = m.picked_step().cloned() {
            let on = !m.step_ticked(&step);
            m.tick_step(&step, on, cx);
        }
    }))
    .on_action(keys::on(model, |m, a: &PickStep, window, cx| {
        let id = match a.0 {
            0 => None,
            n => match m.steps().get(n - 1) {
                Some(s) => Some(s.id.clone()),
                None => return,
            },
        };
        if !m.pick_step(id.as_deref(), cx) && a.0 == 0 {
            window.dispatch_action(Box::new(Fit), cx);
        }
    }))
}

/// A flagged file's card shows a flag before its stats, filled for
/// "must check". A card a summary link points at gets a ring.
pub fn mark(model: &Model, path: &str, pal: &Palette, marks: &mut Marks) {
    if let Some(flags) = model.summary.flagged.get(path) {
        let must = flags.iter().any(|f| f.level == Level::Must);
        marks.end.push(Mark {
            text: if must { "⚑" } else { "⚐" }.into(),
            color: if must { pal.text } else { pal.muted },
            fill: None,
            border: None,
        });
    }
    if model.summary.lit.as_deref() == Some(path) {
        marks.ring = Some(pal.accent);
    }
}
