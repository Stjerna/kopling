//! Reading: each card's number in the reading order, reviewed marks,
//! **R**, **N**, **P**, Shift with **H J K L** or the arrows, the
//! progress button in the top bar and the bar over an open file.
//!
//! Marks are kept by the server (`/api/reviewed`), so every tab shares
//! them. A mark holds a hash of the file's diff, so a file that changes
//! again counts as unreviewed.
//!
//! - [`logic`]: hashes, the next file, the bar's words. No GPUI.
//! - [`bar`]: the bar over an open file.

pub mod bar;
pub mod logic;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::*;
use kopling_canvas::NodeKind;

use crate::api;
use crate::cards::{self, Mark};
use crate::keys::{self, FileDown, FileLeft, FileRight, FileUp, NextFile, PreviousFile, Review};
use crate::order::workspace_order;
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;
use logic::Way;

/// The reading's share of a tab's model.
#[derive(Default)]
pub struct State {
    /// The stored marks, by canvas path: the hash of the diff then.
    marks: HashMap<String, String>,
    /// Each changed file's mark now, by canvas path, and the graphs it
    /// was worked out from.
    now: HashMap<String, String>,
    graphs: Vec<usize>,
    /// The view the order was worked out for.
    view: usize,
    /// The changed files on the canvas, in the order to review them:
    /// step by step, then the rest in reading order
    /// (`summary::steps::review_order`).
    pub order: Arc<Vec<String>>,
    /// Each file's number in it, from 1.
    numbers: HashMap<String, usize>,
    /// The files in `order` whose mark matches their diff now.
    reviewed: Arc<HashSet<String>>,
    /// Goes up whenever `reviewed` changes, for the filters to tell.
    pub stamp: u64,
}

impl State {
    /// Works out again which files are reviewed.
    fn recount(&mut self) {
        let now = logic::reviewed(&self.order, &self.marks, &self.now);
        if now != *self.reviewed {
            self.reviewed = Arc::new(now);
            self.stamp += 1;
        }
    }
}

impl Model {
    /// Works the reading order out again, as when the summary's steps
    /// change.
    pub(crate) fn reading_stale(&mut self) {
        self.reading.view = 0;
        self.sync_reading();
    }

    /// Brings the reading order and the marks up to date with
    /// the view. Cheap when nothing changed: the filters call it before
    /// they work out what passes.
    pub(crate) fn sync_reading(&mut self) {
        let Some(view) = self.view.clone() else {
            return;
        };
        let graphs: Vec<usize> = self
            .repos
            .iter()
            .map(|r| r.graph.as_ref().map_or(0, |g| Arc::as_ptr(g) as usize))
            .collect();
        let mut changed = false;
        if self.reading.graphs != graphs {
            let mut now = HashMap::new();
            for repo in &self.repos {
                let Some(graph) = &repo.graph else { continue };
                for f in &graph.files {
                    // Graphs have their repo key in front already.
                    let path = f.path().to_string();
                    now.insert(path, logic::mark_of(f));
                }
            }
            self.reading.now = now;
            self.reading.graphs = graphs;
            changed = true;
        }
        let id = Arc::as_ptr(&view) as usize;
        if self.reading.view != id {
            self.reading.view = id;
            // Step by step, then the files no step names.
            let reading = workspace_order(&view.repos, &view.files, &view.edges);
            let order = crate::summary::steps::review_order(&self.summary.steps, &reading);
            self.reading.numbers = order
                .iter()
                .enumerate()
                .map(|(i, p)| (p.clone(), i + 1))
                .collect();
            self.reading.order = Arc::new(order);
            changed = true;
        }
        if changed {
            self.reading.recount();
        }
    }

    /// Reads the marks from the server, off the main thread. After each
    /// load, so a tick in another tab shows here too.
    pub(crate) fn load_marks(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        // Each repo's marks, with its key in front of its paths.
        let repos: Vec<(String, String)> = self
            .repos
            .iter()
            .map(|r| (r.path.clone(), r.key.clone()))
            .collect();
        let work =
            cx.background_spawn(async move {
                let mut all = Vec::new();
                for (repo, key) in repos {
                    let marks = api::reviewed::get(&server, &repo)?;
                    all.extend(marks.into_iter().map(|(path, mark)| {
                        (crate::repos::workspace::prefixed(&key, &path), mark)
                    }));
                }
                anyhow::Ok(all)
            });
        cx.spawn(async move |this, cx| {
            let marks = match work.await {
                Ok(marks) => marks,
                Err(e) => return kopling_log::warn!("couldn't read the reviewed marks: {e:#}"),
            };
            let _ = this.update(cx, |m, cx| {
                m.reading.marks = marks.into_iter().collect();
                m.reading.recount();
                m.refilter(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether `path` can be marked reviewed: a changed file in the
    /// reading order.
    pub fn can_review(&self, path: &str) -> bool {
        self.reading.now.contains_key(path)
    }

    /// The files marked reviewed, by canvas path.
    pub fn reviewed_set(&self) -> &HashSet<String> {
        &self.reading.reviewed
    }

    /// The reading order without the files the filters leave out. **N**
    /// and **P** walk it.
    pub fn walk(&self) -> Vec<String> {
        let now = self.filtered();
        let passing = now.walk.as_ref().unwrap_or(&now.passing);
        self.reading
            .order
            .iter()
            .filter(|p| passing.contains(*p) || self.selected.as_ref() == Some(*p))
            .cloned()
            .collect()
    }

    /// Ticks `path` reviewed, or takes the tick off, and keeps it on the
    /// server.
    pub fn set_reviewed(&mut self, path: &str, on: bool, cx: &mut Context<Self>) {
        let Some(mark) = self.reading.now.get(path).cloned() else {
            return;
        };
        let Some(at) = self.at(path) else {
            return;
        };
        let (repo, own) = (at.repo, at.path);
        let sent = on.then(|| mark.clone());
        if on {
            self.reading.marks.insert(path.to_string(), mark);
        } else {
            self.reading.marks.remove(path);
        }
        self.reading.recount();
        if on {
            self.tick_done_steps(path, cx);
            self.tick_flags_of(path, cx);
        }
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = api::reviewed::set(&server, &repo, &own, sent.as_deref()) {
                kopling_log::warn!("couldn't save the reviewed mark: {e:#}");
            }
        })
        .detach();
        self.refilter(cx);
        cx.notify();
    }

    /// Ticks every file in the reading order, or takes every tick off.
    /// One call to the server per repo.
    pub fn set_all_reviewed(&mut self, on: bool, cx: &mut Context<Self>) {
        let mut sends: HashMap<String, std::collections::BTreeMap<String, Option<String>>> =
            HashMap::new();
        let order = self.reading.order.clone();
        for path in order.iter() {
            let Some(mark) = self.reading.now.get(path).cloned() else {
                continue;
            };
            let Some(at) = self.at(path) else {
                continue;
            };
            let sent = on.then(|| mark.clone());
            if on {
                self.reading.marks.insert(path.clone(), mark);
            } else {
                self.reading.marks.remove(path);
            }
            sends.entry(at.repo).or_default().insert(at.path, sent);
        }
        self.reading.recount();
        if on {
            for path in order.iter() {
                self.tick_done_steps(path, cx);
                self.tick_flags_of(path, cx);
            }
        }
        let server = self.server.clone();
        cx.background_spawn(async move {
            for (repo, set) in sends {
                if let Err(e) = api::reviewed::set_many(&server, &repo, &set) {
                    kopling_log::warn!("couldn't save the reviewed marks: {e:#}");
                }
            }
        })
        .detach();
        self.refilter(cx);
        cx.notify();
    }

    /// Ticks a file or takes the tick off. Ticking it opens the next file
    /// not yet reviewed.
    pub fn review_file(&mut self, path: &str, on: bool, cx: &mut Context<Self>) {
        let mut done = self.reading.reviewed.as_ref().clone();
        self.set_reviewed(path, on, cx);
        if on {
            done.insert(path.to_string());
            self.open_next(Some(path), &done, cx);
        }
    }

    /// Opens the next file after `from` not yet reviewed. Once the picked
    /// step is done, that is in the next step not done.
    pub fn open_next(
        &mut self,
        from: Option<&str>,
        done: &HashSet<String>,
        cx: &mut Context<Self>,
    ) {
        let walk = self.walk();
        if let Some(next) = logic::next_unreviewed(&walk, from, done) {
            return self.select(Some(next.to_string()), cx);
        }
        let Some(step) = self.picked_step() else {
            return;
        };
        let steps = self.steps();
        let i = steps.iter().position(|s| s.id == step.id).unwrap_or(0);
        let order: HashSet<&String> = self.reading.order.iter().collect();
        let open = |q: &String| !done.contains(q) && order.contains(q);
        let after = steps[i + 1..]
            .iter()
            .chain(&steps[..i])
            .find(|s| s.paths.iter().any(open))
            .cloned();
        let Some(after) = after else {
            return;
        };
        let first = after.paths.iter().find(|q| open(q)).cloned();
        self.show_step(Some(after), cx);
        self.select(first, cx);
    }

    /// **N** and **P**: the next or the previous file in the walk.
    fn step_file(&mut self, forward: bool, cx: &mut Context<Self>) {
        // On the Standard view's page, in the page's order.
        let walk = match self.standard.on {
            true => self.standard.files.clone(),
            false => self.walk(),
        };
        let at = self
            .selected
            .as_ref()
            .and_then(|s| walk.iter().position(|p| p == s));
        let to = match (at, forward) {
            (None, true) => walk.first(),
            (Some(i), true) => walk.get(i + 1),
            (Some(i), false) if i > 0 => walk.get(i - 1),
            _ => None,
        };
        if let Some(to) = to.cloned() {
            self.select(Some(to), cx);
        }
    }

    /// **R**: ticks the open file, or takes the tick off.
    fn review_open(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.selected.clone() else {
            return;
        };
        if self.walk().contains(&path) {
            let on = !self.reading.reviewed.contains(&path);
            self.review_file(&path, on, cx);
        }
    }

    /// Shift with **H J K L** or the arrows: opens the nearest file card
    /// that way.
    fn move_to_file(&mut self, way: Way, cx: &mut Context<Self>) {
        let (Some(world), Some(from)) = (&self.world, &self.selected) else {
            return;
        };
        let cards: Vec<(&str, (f32, f32))> = world
            .nodes
            .iter()
            .filter_map(|n| match &n.kind {
                NodeKind::File { path, .. } => Some((
                    path.as_str(),
                    (n.at.x + n.at.w / 2.0, n.at.y + n.at.h / 2.0),
                )),
                _ => None,
            })
            .collect();
        if let Some(to) = logic::nearest(&cards, from, way).map(str::to_string) {
            self.select(Some(to), cx);
        }
    }
}

/// The reading number on a file's card, or ✓ once reviewed, and a
/// reviewed card's name in the muted color.
pub fn mark(model: &Model, path: &str, pal: &Palette, marks: &mut cards::Marks) {
    let Some(n) = model.reading.numbers.get(path) else {
        return;
    };
    let reviewed = model.reading.reviewed.contains(path);
    marks.lead.push(if reviewed {
        Mark {
            text: "✓".into(),
            color: pal.surface,
            fill: Some(pal.added),
            border: Some(pal.added),
        }
    } else {
        Mark {
            text: n.to_string().into(),
            color: pal.text,
            fill: Some(pal.surface_2),
            border: Some(pal.border),
        }
    });
    marks.muted |= reviewed;
}

impl Model {
    /// A card's number, in words for its note: "Number 3 in reading
    /// order".
    pub fn reading_note(&self, path: &str) -> Option<String> {
        let n = self.reading.numbers.get(path)?;
        Some(if self.reading.reviewed.contains(path) {
            format!("Reviewed. Number {n} in reading order")
        } else {
            format!("Number {n} in reading order")
        })
    }
}

/// **N**, **P**, **R**, and Shift with **H J K L** or the arrows.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &NextFile, _, cx| {
        m.step_file(true, cx)
    }))
    .on_action(keys::on(model, |m, _: &PreviousFile, _, cx| {
        m.step_file(false, cx)
    }))
    // With no file open, R reviews the pull request on the canvas.
    .on_action(keys::on(model, |m, _: &Review, window, cx| {
        if m.selected.is_some() {
            m.review_open(cx)
        } else {
            m.review_pull_request(window, cx);
        }
    }))
    .on_action(keys::on(model, |m, _: &FileLeft, _, cx| {
        m.move_to_file(Way::Left, cx)
    }))
    .on_action(keys::on(model, |m, _: &FileDown, _, cx| {
        m.move_to_file(Way::Down, cx)
    }))
    .on_action(keys::on(model, |m, _: &FileUp, _, cx| {
        m.move_to_file(Way::Up, cx)
    }))
    .on_action(keys::on(model, |m, _: &FileRight, _, cx| {
        m.move_to_file(Way::Right, cx)
    }))
}

/// The top bar's "3 of 12 reviewed", with a bar that fills. A click
/// opens the next file to read. A spot: `progress`.
pub fn progress(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let total = m.reading.order.len();
    if total == 0 {
        return None;
    }
    let done = m.reading.reviewed.len();
    let all = done == total;
    let menu_model = model.clone();
    let model = model.clone();
    let filled = 48.0 * done as f32 / total as f32;
    let bar = div()
        .w(px(48.0))
        .h(px(6.0))
        .rounded_full()
        .bg(pal.surface_2)
        .overflow_hidden()
        .child(div().h_full().w(px(filled)).bg(pal.added));
    let icon = svg()
        .path("icons/circle-check.svg")
        .size(px(15.0))
        .flex_none()
        .text_color(if all { pal.added } else { pal.muted });
    let words = format!("{done}/{total}");
    let button = div()
        .id("progress")
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px(px(10.0))
        .py(px(4.0))
        .rounded_full()
        .border_1()
        .border_color(pal.border)
        .text_size(px(13.0))
        .text_color(if all { pal.added } else { pal.text })
        .child(icon)
        .child(bar)
        .child(words)
        .tooltip(move |window, cx| {
            let reviewed = if all {
                "All reviewed.".to_string()
            } else {
                format!("{done} of {total} reviewed.")
            };
            let note = logic::progress_note(
                &crate::shortcuts::label(cx, "next-file"),
                &crate::shortcuts::label(cx, "previous-file"),
                &crate::shortcuts::label(cx, "review"),
            );
            gpui_kit::component::tooltip::Tooltip::new(format!("{reviewed} {note}"))
                .build(window, cx)
        });
    let button = if all {
        button
    } else {
        button
            .cursor_pointer()
            .hover(|el| el.border_color(pal.accent))
            .on_click(move |_, _, cx| {
                model.update(cx, |m, cx| {
                    let from = m.selected.clone();
                    let done = m.reading.reviewed.as_ref().clone();
                    m.open_next(from.as_deref(), &done, cx);
                })
            })
    };
    // Right-click: tick every file, or take every tick off.
    let button = button.context_menu({
        let model = menu_model;
        move |menu, _, _| {
            let mut menu = menu;
            if !all {
                menu = menu.item(crate::right_click::act(
                    "Mark all reviewed",
                    &model,
                    |m, cx| m.set_all_reviewed(true, cx),
                ));
            }
            if done > 0 {
                menu = menu.item(crate::right_click::act(
                    "Mark all not reviewed",
                    &model,
                    |m, cx| m.set_all_reviewed(false, cx),
                ));
            }
            menu
        }
    });
    Some(spot(button, "progress").into_any_element())
}
