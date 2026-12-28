//! Live mode: the canvas follows the repo as files change.
//!
//! - `news.rs`: what an update changed, and when a change needs a load
//!   (no GPUI).
//! - `panel.rs`: the History panel, on **U**.
//! - Here: the tab's live state, the stream that tells of changes, the
//!   History button in the top bar, the note at the bottom, and the glow
//!   on cards that just changed.
//!
//! Live mode is always on: there is no switch. The stream runs while the
//! tab is open. When it is down, the top bar says Reconnecting….

pub mod news;
pub mod panel;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::api::live::Print;
use crate::cards::Marks;
use crate::graph::{DiffRange, Graph};
use crate::keys::{self, ToggleHistory};
use crate::repo::model::Model;
use crate::server::{HangUpOnDrop, Hangup, Server};
use crate::theme::Palette;
use crate::widgets::{spot, toast};
use news::{Event, Group, MAX_EVENTS, News};

/// How long a file that just changed glows.
const FRESH: Duration = Duration::from_millis(2500);
/// How long the note stays up.
const NOTE: Duration = Duration::from_secs(4);
/// Names to show per group in the note before "and N more".
const MAX_NAMES: usize = 3;

/// The note at the bottom, naming the files an update touched. `n`
/// counts up, so its timer knows it.
pub struct Note {
    pub news: News,
    pub n: u64,
}

/// The tab's live mode, in `Model::live`.
pub struct State {
    /// The event stream is up.
    pub connected: bool,
    /// Each repo's state, by its path, as its stream last sent it.
    latest: HashMap<String, Print>,
    /// The state the canvas last followed, by repo.
    last: HashMap<String, Print>,
    /// A live load was asked for: its answer is news.
    pub(crate) pending: bool,
    /// That load follows a commit of the uncommitted changes.
    committed: bool,
    /// Files that just changed, glowing since `fresh_at`.
    fresh: HashSet<String>,
    fresh_at: Option<Instant>,
    pub note: Option<Note>,
    note_timer: Option<Task<()>>,
    /// Every update since the range was picked, newest first.
    pub history: Vec<Event>,
    pub history_open: bool,
    /// The History's key: the repo and range it is for.
    key: Option<String>,
    /// Other ranges' History, by key, for going back to them.
    kept: HashMap<String, Vec<Event>>,
    /// Updates so far, for each one's `n`.
    count: u64,
    /// Listens for changes in each repo on the canvas, by its path; a
    /// thread stops when its entry goes.
    watching: Vec<(String, (Task<()>, HangUpOnDrop))>,
}

impl State {
    /// Live mode for the tab of `repo`. Starts listening at once.
    pub fn new(server: Server, repo: String, cx: &mut Context<Model>) -> State {
        State {
            connected: true,
            latest: HashMap::new(),
            last: HashMap::new(),
            pending: false,
            committed: false,
            fresh: HashSet::new(),
            fresh_at: None,
            note: None,
            note_timer: None,
            history: Vec::new(),
            history_open: false,
            key: None,
            kept: HashMap::new(),
            count: 0,
            watching: vec![(repo.clone(), watch(server, repo, cx))],
        }
    }

    /// Makes `paths` glow, as a step does with the files it touched.
    pub fn glow(&mut self, paths: HashSet<String>) {
        self.fresh = paths;
        self.fresh_at = Some(Instant::now());
    }

    /// How far a glow has faded: 0 at its start, 1 once gone.
    fn fade(&self) -> Option<f32> {
        let t = self.fresh_at?.elapsed().as_secs_f32() / FRESH.as_secs_f32();
        (t < 1.0).then_some(t)
    }
}

/// What the stream thread tells the tab.
enum Heard {
    /// A repo's state: when the stream opens, and when it changes.
    Print(String, Print),
    /// The stream went down. It tries again soon.
    Down,
}

/// Listens to the server's `/api/events` for `repo`, on a thread of its
/// own, until the returned guard goes. Then it stops at once.
fn watch(server: Server, repo: String, cx: &mut Context<Model>) -> (Task<()>, HangUpOnDrop) {
    let hangup = Hangup::default();
    let (tx, rx) = std::sync::mpsc::channel::<Heard>();
    let line = hangup.clone();
    std::thread::spawn(move || {
        while !line.done() {
            let _ = api::live::events(&server, &line, &repo, |print| {
                tx.send(Heard::Print(repo.clone(), print)).is_ok()
            });
            // The stream ended, maybe with the server: try again soon.
            // A restarted server is found by the app, and `server`
            // follows it.
            if line.done() || tx.send(Heard::Down).is_err() || line.wait(Duration::from_secs(2)) {
                return;
            }
        }
    });
    let task = cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let heard: Vec<Heard> = drain(&rx);
            if !heard.is_empty() && this.update(cx, |m, cx| m.hear(heard, cx)).is_err() {
                return;
            }
        }
    });
    (task, HangUpOnDrop(hangup))
}

fn drain(rx: &Receiver<Heard>) -> Vec<Heard> {
    rx.try_iter().collect()
}

impl Model {
    /// What the stream said since the last time.
    fn hear(&mut self, heard: Vec<Heard>, cx: &mut Context<Self>) {
        for h in heard {
            match h {
                Heard::Print(repo, print) => {
                    self.live.connected = true;
                    self.live.latest.insert(repo, print);
                }
                Heard::Down => self.live.connected = false,
            }
        }
        self.follow_latest(cx);
        cx.notify();
    }

    /// Loads quietly when the repo changed in a way the range shows.
    fn follow_latest(&mut self, cx: &mut Context<Self>) {
        let (mut load, mut committed, mut moved) = (false, false, false);
        for (i, source) in self.repos.iter().enumerate() {
            let Some(next) = self.live.latest.get(&source.path).cloned() else {
                continue;
            };
            let Some(range) = source.range.as_ref() else {
                // Still loading the first time: that load shows it.
                self.live.last.insert(source.path.clone(), next);
                continue;
            };
            let last = self.live.last.get(&source.path);
            let step = news::step(range, last, &next);
            // Steps are the first repo's only.
            moved |= i == 0 && last.is_some_and(|l| l.head != next.head || l.refs != next.refs);
            load |= step.load;
            committed |= step.committed;
            self.live.last.insert(source.path.clone(), next);
        }
        if moved {
            self.refresh_steps(cx);
        }
        // While stepping, the canvas stays on its commit; only the list
        // of commits updates.
        if load && !self.stepping() {
            self.live.pending = true;
            self.live.committed |= committed;
            self.reload(cx);
        }
    }

    /// Listens to each repo on the canvas, and stops for one taken off.
    fn watch_live(&mut self, cx: &mut Context<Self>) {
        let now: Vec<String> = self.repos.iter().map(|r| r.path.clone()).collect();
        let watched: Vec<&String> = self.live.watching.iter().map(|(p, _)| p).collect();
        if watched
            .iter()
            .map(|p| p.as_str())
            .eq(now.iter().map(String::as_str))
        {
            return;
        }
        let mut old = std::mem::take(&mut self.live.watching);
        for path in now {
            let w = match old.iter().position(|(p, _)| *p == path) {
                Some(i) => old.swap_remove(i).1,
                None => watch(self.server.clone(), path.clone(), cx),
            };
            self.live.watching.push((path, w));
        }
        // Repos taken off: forget what their streams said.
        let paths: HashSet<&str> = self.repos.iter().map(|r| r.path.as_str()).collect();
        self.live.latest.retain(|p, _| paths.contains(p.as_str()));
        self.live.last.retain(|p, _| paths.contains(p.as_str()));
    }

    pub fn toggle_history(&mut self, cx: &mut Context<Self>) {
        self.live.history_open = !self.live.history_open;
        cx.notify();
    }

    /// Forgets the updates in History.
    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        self.live.history.clear();
        cx.notify();
    }

    /// Takes the note down.
    pub fn dismiss_note(&mut self, cx: &mut Context<Self>) {
        self.live.note = None;
        self.live.note_timer = None;
        cx.notify();
    }

    /// Opens History from the note, and takes the note down.
    fn history_from_note(&mut self, cx: &mut Context<Self>) {
        self.live.history_open = true;
        self.dismiss_note(cx);
    }

    /// A live update from `before` to `after`: what changed glows, the
    /// note names the files, and History keeps it. Notes add up while
    /// one shows.
    fn announce(&mut self, news: News, cx: &mut Context<Self>) {
        let live = &mut self.live;
        live.fresh = news.added.iter().chain(&news.changed).cloned().collect();
        live.fresh_at = Some(Instant::now());
        if news.is_empty() {
            return;
        }
        live.count += 1;
        let n = live.count;
        let shown = live.note.take();
        live.note = Some(Note {
            news: news::merge_news(shown.as_ref().map(|s| &s.news), news.clone()),
            n,
        });
        live.history.insert(
            0,
            Event {
                news,
                time: crate::comments::time::now(),
                n,
            },
        );
        live.history.truncate(MAX_EVENTS);
        live.note_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE).await;
            let _ = this.update(cx, |m, cx| {
                if m.live.note.as_ref().is_some_and(|note| note.n == n) {
                    m.live.note = None;
                    cx.notify();
                }
            });
        }));
    }
}

/// Called by `Model::loaded` with what a load brought, before it shows.
/// A new range starts its History over; a live load tells what changed;
/// any other load, like Refresh, takes the note down.
pub fn loaded(m: &mut Model, range: &DiffRange, graph: &Graph, cx: &mut Context<Model>) {
    m.watch_live(cx);
    let key = news::history_key(&m.repo().path, range);
    if m.live.key.as_ref() != Some(&key) {
        let live = &mut m.live;
        if let Some(old) = live.key.replace(key.clone()) {
            live.kept.insert(old, std::mem::take(&mut live.history));
        }
        live.history = live.kept.remove(&key).unwrap_or_default();
        // The repo as it is now is where the new range starts.
        live.last = live.latest.clone();
        live.pending = false;
        live.committed = false;
        live.note = None;
        live.fresh.clear();
        return;
    }
    if !std::mem::take(&mut m.live.pending) {
        m.live.note = None;
        return;
    }
    let Some(before) = m.graph.clone() else {
        return;
    };
    let news = news::live_news(&before.files, &graph.files);
    m.announce(news, cx);
    // Uncommitted changes were committed: their History is done.
    if std::mem::take(&mut m.live.committed) {
        m.live.history.clear();
    }
}

/// The glow on the card of a file that just changed, fading out.
pub fn mark(model: &Model, path: &str, pal: &Palette, marks: &mut Marks) {
    let Some(t) = model.live.fade() else { return };
    if model.live.fresh.contains(path) {
        let ease = 1.0 - (1.0 - t).powi(3);
        marks.ring = Some(pal.accent.opacity(0.55 * (1.0 - ease)));
    }
}

/// Whether a glow is fading: the canvas draws each frame till it ends.
pub fn glowing(model: &Model) -> bool {
    model.live.fade().is_some() && !model.live.fresh.is_empty()
}

/// **U** opens and closes History.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &ToggleHistory, _, cx| {
        m.toggle_history(cx)
    }))
}

/// **History** in the top bar, with how many updates it has. The
/// count sits on its corner, so the buttons next to it stay in place.
pub fn history_button(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let live = &model.read(cx).live;
    let model = model.clone();
    let count = live.history.len();
    Some(
        crate::comments::toggle_icon_button(
            "history",
            crate::icons::HISTORY,
            Some(count),
            live.history_open,
            pal,
        )
        .tooltip(crate::widgets::note("History", "toggle-history"))
        .on_click(move |_, _, cx| model.update(cx, |m, cx| m.toggle_history(cx)))
        .into_any_element(),
    )
}

/// Reconnecting… in the top bar, while the stream that tells of changes
/// is down. Nothing while it is up: live mode is always on.
pub fn reconnecting(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    if m.live.connected || !m.shown_range().is_some_and(news::can_follow) {
        return None;
    }
    let dot = div()
        .flex_none()
        .size(px(8.0))
        .rounded_full()
        .bg(pal.modified);
    Some(
        div()
            .id("live")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .text_size(px(13.0))
            .text_color(pal.modified)
            .child(dot)
            .when(!crate::repo::top_bar::short(), |el| {
                el.child("Reconnecting…")
            })
            .tooltip(|window, cx| {
                gpui_kit::component::tooltip::Tooltip::new("Lost the connection to kopling")
                    .build(window, cx)
            })
            .into_any_element(),
    )
}

/// The color of a group's label.
fn group_color(group: Group, pal: Palette) -> Hsla {
    match group {
        Group::Added => pal.added,
        Group::Changed => pal.modified,
        Group::Removed => pal.muted,
    }
}

/// A group's label: small capitals.
fn group_label(group: Group, pal: Palette) -> Div {
    div()
        .flex_none()
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(group_color(group, pal))
        .child(group.label())
}

/// The file's name, after its last `/`.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The note at the bottom: the files the last updates touched, with
/// History and a ×.
pub fn toast_of(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let note = model.read(cx).live.note.as_ref()?;
    let lines = note.news.groups().map(|(group, paths)| {
        let more = paths.len().saturating_sub(MAX_NAMES);
        div()
            .flex()
            .items_baseline()
            .gap(px(6.0))
            .min_w_0()
            .child(group_label(group, pal))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .child(
                        paths
                            .iter()
                            .take(MAX_NAMES)
                            .map(|p| file_name(p))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
            )
            .when(more > 0, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_color(pal.muted)
                        .child(format!("and {more} more")),
                )
            })
    });
    // New and changed files the filters leave out.
    let passing = &model.read(cx).filtered().passing;
    let filtered = note.news.filtered_out(|p| passing.contains(p));
    let filtered = (filtered > 0).then(|| {
        div()
            .flex()
            .items_baseline()
            .gap(px(6.0))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.accent)
                    .child("Filtered out"),
            )
            .child(filtered.to_string())
    });
    let open = model.clone();
    let history = spot(
        div()
            .id("live-history")
            .flex_none()
            .px(px(4.0))
            .text_size(px(13.0))
            .text_color(pal.accent)
            .cursor_pointer()
            .hover(|el| el.underline())
            .child("History")
            .tooltip(crate::widgets::note(
                "See every update so far",
                "toggle-history",
            ))
            .on_click(move |_, _, cx| open.update(cx, |m, cx| m.history_from_note(cx))),
        "live-history",
    );
    let body = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .children(lines)
                .children(filtered),
        )
        .child(history);
    let model = model.clone();
    let close =
        Box::new(move |_: &mut Window, cx: &mut App| model.update(cx, |m, cx| m.dismiss_note(cx)));
    Some(toast("close-live-note", pal.added, pal, close, body).into_any_element())
}
