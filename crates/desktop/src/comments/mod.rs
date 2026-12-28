//! Line comments: kopling's own, kept by the server, each sent to an
//! agent as you write it (`agents`), and its answers. Only with Rex or
//! Herdr on this computer, and only threads that were sent: older ones
//! stay in the file, unseen.
//!
//! - `data.rs`: what `/api/comments` sends (no GPUI).
//! - `place.rs`: which threads go where, and the panel's list (no GPUI).
//! - `rows.rs`: the threads under their lines, as rows (no GPUI).
//! - `time.rs`: "3 hours ago" (no GPUI).
//! - `panel.rs`: the Comments panel, on **C**.
//! - `sent.rs`: the What was sent dialog.
//! - Here: the tab's comments, kept fresh, and the top bar's button.
//!
//! The diff panel draws the threads under their lines: `diff/comments.rs`.

pub mod data;
pub mod panel;
pub mod place;
pub mod rows;
pub mod sent;
#[cfg(all(test, feature = "shot"))]
mod tests;
pub mod time;

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::keys::{self, ToggleComments};
use crate::repo::model::Model;
use crate::server::{HangUpOnDrop, Hangup, Server};
use crate::theme::Palette;
use crate::widgets::spot;
use data::Thread;

/// The tab's comments, in `Model::comments`.
#[derive(Default)]
pub struct State {
    /// The Comments panel shows.
    pub open: bool,
    /// Every thread in the tab's repos, oldest first, as the server sent
    /// them last, with paths on the canvas: the repo's key in front.
    pub threads: Rc<Vec<Thread>>,
    /// Each repo's threads as the server sent them, with the key they
    /// were put on the canvas with.
    by_repo: Vec<(String, Vec<Thread>)>,
    keys: Vec<String>,
    /// Counts up each time `threads` changes, so a view can tell.
    pub version: usize,
    /// What was sent, open in a dialog.
    pub sent: Option<sent::Shown>,
    started: bool,
    loading: Option<Task<()>>,
    /// They changed while loading: load again after.
    again: bool,
    /// Listens for changes, one per repo; their threads stop when these
    /// go.
    _watch: Vec<(Task<()>, HangUpOnDrop)>,
    /// The repos it listens to.
    watched: Vec<String>,
}

impl Model {
    /// Reads the comments, and keeps them fresh: when `kopling comments`
    /// or another tab writes, and when HEAD moves. Once per tab.
    pub fn start_comments(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.comments.started, true) {
            return;
        }
        self.watch_comments(cx);
        self.start_agents(cx);
        self.refresh_comments(cx);
    }

    /// Reads the comments again, off the main thread.
    pub fn refresh_comments(&mut self, cx: &mut Context<Self>) {
        self.refresh_sends(cx);
        if self.comments.loading.is_some() {
            self.comments.again = true;
            return;
        }
        let server = self.server.clone();
        let repos: Vec<String> = self.repos.iter().map(|r| r.path.clone()).collect();
        let work = cx.background_spawn(async move {
            repos
                .into_iter()
                .map(|repo| api::comments::list(&server, &repo).map(|t| (repo, t)))
                .collect::<anyhow::Result<Vec<_>>>()
        });
        self.comments.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| {
                m.comments.loading = None;
                // A failed read keeps what shows: the next change tries
                // again.
                if let Ok(by_repo) = result
                    && m.comments.by_repo != by_repo
                {
                    m.comments.by_repo = by_repo;
                    m.place_comments(true, cx);
                }
                if std::mem::take(&mut m.comments.again) {
                    m.refresh_comments(cx);
                }
            });
        }));
    }

    pub fn toggle_comments(&mut self, cx: &mut Context<Self>) {
        self.comments.open = !self.comments.open;
        cx.notify();
    }

    /// Listens to each repo on the canvas, and stops for one taken off.
    fn watch_comments(&mut self, cx: &mut Context<Self>) {
        let now: Vec<String> = self.repos.iter().map(|r| r.path.clone()).collect();
        if now == self.comments.watched {
            return;
        }
        let server = self.server.clone();
        self.comments._watch = now
            .iter()
            .map(|repo| watch(server.clone(), repo.clone(), cx))
            .collect();
        self.comments.watched = now;
    }

    /// Puts each repo's threads on the canvas's paths, when they came
    /// (`fresh`) or the repos' keys changed. Called after each load.
    pub(crate) fn place_comments(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.repos.iter().map(|r| r.key.clone()).collect();
        if !fresh && keys == self.comments.keys {
            return;
        }
        if self.comments.started {
            self.watch_comments(cx);
            if !fresh {
                // Repos came or went: read them all again.
                self.refresh_comments(cx);
            }
        }
        let mut threads = Vec::new();
        for (repo, list) in &self.shown_threads() {
            let key = self
                .repos
                .iter()
                .find(|r| r.path == *repo)
                .map_or("", |r| r.key.as_str());
            let on_lines = list.iter().filter(|t| t.root().scope == data::Scope::Line);
            threads.extend(on_lines.map(|t| {
                Thread {
                    comments: t
                        .comments
                        .iter()
                        .map(|c| data::Comment {
                            path: crate::repos::workspace::prefixed(key, &c.path),
                            ..c.clone()
                        })
                        .collect(),
                }
            }));
        }
        self.comments.keys = keys;
        if *self.comments.threads != threads {
            self.comments.threads = Rc::new(threads);
            self.comments.version += 1;
            cx.notify();
        }
    }

    /// Each repo's threads that show: sent to an agent, while Rex or
    /// Herdr is here. Comments written before, only for `kopling
    /// comments`, stay in the file.
    fn shown_threads(&self) -> Vec<(String, Vec<Thread>)> {
        if !self.agents.on() {
            return Vec::new();
        }
        self.comments
            .by_repo
            .iter()
            .map(|(repo, list)| {
                let sent = list.iter().filter(|t| t.root().sent_to.is_some()).cloned();
                (repo.clone(), sent.collect())
            })
            .collect()
    }

    /// The repo's threads on the whole change, sent from the summary,
    /// oldest first.
    pub fn change_threads(&self, repo: &str) -> Vec<Thread> {
        self.shown_threads()
            .into_iter()
            .filter(|(r, _)| r == repo)
            .flat_map(|(_, list)| list)
            .filter(|t| t.root().scope == data::Scope::Change)
            .collect()
    }

    /// How many open threads each file has on the range shown, by its
    /// path on the canvas: as its diff shows them.
    pub fn open_threads(&self) -> HashMap<String, usize> {
        let mut out = HashMap::new();
        // Comments are on the whole range's lines.
        if self.stepping() {
            return out;
        }
        for t in self.comments.threads.iter().filter(|t| !t.resolved()) {
            let (path, range) = (&t.root().path, &t.root().range);
            if self.at(path).is_some_and(|at| at.range.label() == *range) {
                *out.entry(path.clone()).or_default() += 1;
            }
        }
        for t in self.github_panel_threads().iter().filter(|t| !t.resolved) {
            if let Some(r) = self.repos.iter().find(|r| r.path == t.repo) {
                let path = crate::repos::workspace::prefixed(&r.key, &t.root().path);
                *out.entry(path).or_default() += 1;
            }
        }
        out
    }

    /// The comments' threads as the panel lists them.
    pub fn listed_threads(&self) -> Vec<place::Listed> {
        let labels: Vec<String> = self
            .repos
            .iter()
            .map(|r| r.range.as_ref().map(|r| r.label()).unwrap_or_default())
            .collect();
        let parts: Vec<place::Part> = self
            .repos
            .iter()
            .zip(&labels)
            .map(|(r, label)| place::Part {
                repo: &r.path,
                key: &r.key,
                label,
            })
            .collect();
        // Threads on the whole change too: they open the summary.
        let mut threads = place::kopling_threads(&self.shown_threads());
        threads.extend(self.github_panel_threads());
        place::list_threads(
            threads,
            &parts,
            // While stepping, a file may come in a later commit.
            |path| self.file(path).is_some() || self.stepping(),
        )
    }
}

/// Listens to the server's `/api/events` for the repo: `comments` when
/// the comments file changes, `agents` when a send moves on, and `repo`
/// with HEAD. Either reads the comments again. The thread stops at once
/// when the returned guard goes.
fn watch(server: Server, repo: String, cx: &mut Context<Model>) -> (Task<()>, HangUpOnDrop) {
    let hangup = Hangup::default();
    let line = hangup.clone();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut head: Option<Option<String>> = None;
        while !line.done() {
            let _ = server.stream_until(
                &line,
                "/api/events",
                Some(&repo),
                |event, data| match event {
                    "bye" => false,
                    "comments" | "agents" => tx.send(()).is_ok(),
                    "settings" => crate::settings::note_heard(),
                    "repo" => {
                        let now = serde_json::from_str::<serde_json::Value>(data)
                            .ok()
                            .map(|p| p["head"].as_str().map(str::to_string));
                        let before = std::mem::replace(&mut head, now.clone());
                        if before.is_some() && before != now {
                            return tx.send(()).is_ok();
                        }
                        true
                    }
                    _ => true,
                },
            );
            // The stream ended, maybe with the server: read again once it
            // is back, for what happened meanwhile.
            if line.wait(Duration::from_secs(2)) || tx.send(()).is_err() {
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
            if changed && this.update(cx, |m, cx| m.refresh_comments(cx)).is_err() {
                return;
            }
        }
    });
    (task, HangUpOnDrop(hangup))
}

/// **Comments** in the top bar, with how many threads are open. The
/// count sits on its corner, so the buttons next to it stay in place.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let threads = &m.comments.threads;
    // GitHub's threads too, on a pull request.
    let (_, github_open) = m.github_review.counts;
    let open = threads.iter().filter(|t| !t.resolved()).count() + github_open;
    let model = model.clone();
    Some(
        toggle_icon_button(
            "comments",
            crate::icons::COMMENTS,
            Some(open),
            m.comments.open,
            pal,
        )
        .tooltip(crate::widgets::note("Comments", "toggle-comments"))
        .on_click(move |_, _, cx| model.update(cx, |m, cx| m.toggle_comments(cx)))
        .into_any_element(),
    )
}

/// The comments' key: **C** opens and closes the panel.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &ToggleComments, _, cx| {
        m.toggle_comments(cx)
    }))
}

/// A top-bar toggle with an icon and a count: `icon` is its path in the
/// app's icons (`crate::icons`). Its note names it. No count: the icon
/// alone.
pub fn toggle_icon_button(
    name: &'static str,
    icon: &'static str,
    count: Option<usize>,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    let color = if on { pal.text } else { pal.muted };
    let icon = div().child(svg().path(icon).size(px(15.0)).text_color(color));
    toggle_with(name, icon, count, on, pal).px(px(9.0))
}

fn toggle_with(
    name: &'static str,
    label: Div,
    count: Option<usize>,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    spot(
        div()
            .id(name)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(12.0))
            .py(px(3.0))
            .rounded_full()
            .border_1()
            .border_color(pal.border)
            .text_size(px(13.0))
            .cursor_pointer()
            .when(on, |el| {
                el.bg(pal.accent.opacity(0.14)).text_color(pal.text)
            })
            .when(!on, |el| {
                el.text_color(pal.muted).hover(|el| el.text_color(pal.text))
            })
            .child(label)
            // On the corner, as on the bell: the button keeps its width,
            // and none shows at 0.
            .children(count.filter(|n| *n > 0).map(|count| {
                div()
                    .absolute()
                    .top(px(-5.0))
                    .right(px(-5.0))
                    .min_w(px(16.0))
                    .h(px(16.0))
                    .px(px(4.0))
                    .rounded_full()
                    .border_1()
                    .border_color(pal.border)
                    .bg(pal.surface_2)
                    .text_size(px(10.0))
                    .text_color(pal.text)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(count.to_string())
            })),
        name,
    )
}
