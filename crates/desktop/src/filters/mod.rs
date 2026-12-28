//! The filters: **F** opens a panel on the right that narrows what the
//! canvas shows. Fade keeps filtered-out files in place, faded; Hide
//! takes them off the canvas, which lays out again.
//!
//! - [`logic`]: what passes, with no GPUI.
//! - [`panel`]: the panel.
//!
//! The model keeps the full view in `view`. This works out what passes
//! ([`Outcome`]), and [`Model::view_to_lay_out`] hands the layout the
//! view with only that when hiding. The canvas asks [`Outcome::fades`]
//! and [`Outcome::fades_link`] per card and line.

pub mod logic;
pub mod panel;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::*;
use kopling_canvas::{Link, NodeKind, Options, View, build_view};

use crate::api::view::{self, SavedView};
use crate::graph::{DiffRange, Graph, LspState};
use crate::keys::{self, CloseUp, ToggleFilters};
use crate::repo::model::Model;
use crate::saved_view::{self, Saved};
use logic::{Facts, Filters, Given};
pub use panel::FilterPanel;

/// Each changed file's facts, by its path on the canvas.
type FactsByPath = Arc<HashMap<String, Facts>>;

/// The filters' part of a tab's model.
#[derive(Default)]
pub struct State {
    /// The panel shows. Kept in the saved view, as `filters_open`.
    pub open: bool,
    pub filters: Filters,
    /// What passes now. See [`Model::refilter`].
    now: Arc<Outcome>,
    /// What `now` was worked out from.
    from: Option<From>,
    /// Each changed file's facts, by its path on the canvas, and the
    /// graphs they came from.
    facts: Option<(Vec<usize>, FactsByPath)>,
    /// The view laid out last, and the paths it was narrowed to, if it
    /// was.
    laid: Option<(Arc<View>, Option<HashSet<String>>)>,
    /// The range seen last: a new one ends the focus.
    range: Option<DiffRange>,
    /// Layouts that fit the view again, like Hide coming on or off. The
    /// canvas fits when this changes.
    pub refits: u64,
    /// Close-up: the canvas shows only the open file and its links, and
    /// the panel is wide. **Z**.
    pub close_up: bool,
}

/// What an outcome was worked out from, to tell when to work it out again.
#[derive(PartialEq)]
struct From {
    view: usize,
    filters: Filters,
    selected: Option<String>,
    /// The reading's stamp, which goes up when a mark changes.
    reviewed: u64,
    /// The picked step of the summary.
    part: Option<usize>,
}

/// What the filters leave on the canvas now.
#[derive(Default)]
pub struct Outcome {
    /// Filtered-out files fade: the filters leave something out, in Fade.
    fade: bool,
    /// The paths that pass, the open file too.
    pub passing: HashSet<String>,
    /// In close-up, the paths **N** and **P** walk: what the panel's own
    /// filters pass. Else `None`: they walk `passing`.
    pub walk: Option<HashSet<String>>,
    /// Boxes that hold a path that passes: its home and each one around it.
    lit: HashSet<String>,
    /// Each closed group of the same edit, by its card's id: whether a
    /// file in it passes.
    batches: HashMap<String, bool>,
    /// Link kinds left out, and the changed files, whose links they are.
    hidden_kinds: BTreeSet<String>,
    changed: HashSet<String>,
    /// Hide is on and the filters leave something out, or a part is
    /// picked: the canvas shows only what passes.
    pub hiding: bool,
    /// What the filters leave out, like "3 files faded".
    pub label: Option<String>,
    /// Files and outside files left out, for the ☰ menu.
    pub left_out: usize,
    /// What the panel counts.
    pub counts: Arc<Counts>,
    /// How many files use each changed file's changed code.
    pub users: Arc<HashMap<String, usize>>,
}

impl Outcome {
    /// What the layout gets when hiding: what passes.
    pub fn kept(&self) -> Option<HashSet<String>> {
        self.hiding.then(|| self.passing.clone())
    }

    /// Whether the card or box `id`, of `kind`, shows faded.
    pub fn fades(&self, id: &str, kind: &NodeKind) -> bool {
        if !self.fade {
            return false;
        }
        match kind {
            NodeKind::File { path, .. }
            | NodeKind::Ghost { path }
            | NodeKind::Server { path }
            | NodeKind::Symbol { path, .. } => !self.passing.contains(path),
            NodeKind::Batch { .. } => !self.batches.get(id).copied().unwrap_or(true),
            NodeKind::Dir { dir, .. } => !self.lit.contains(dir.as_str()),
            NodeKind::Repo { .. } => {
                let key = id.strip_prefix("repo:").unwrap_or(id);
                !self.lit.contains(key)
            }
        }
    }

    /// Whether a line shows faded: an end is filtered out, or its kind is.
    pub fn fades_link(&self, link: &Link) -> bool {
        if !self.fade {
            return false;
        }
        let out = |path: &str| !path.starts_with("batch:") && !self.passing.contains(path);
        out(&link.from)
            || out(&link.to)
            || (self.changed.contains(&link.from)
                && self.hidden_kinds.contains(logic::link_kind(&link.uses)))
    }
}

/// What the panel counts, from the canvas before the filters.
#[derive(Default)]
pub struct Counts {
    pub statuses: Vec<(String, usize)>,
    pub languages: Vec<(String, usize)>,
    /// By name, not by count.
    pub folders: Vec<(String, usize)>,
    pub kinds: Vec<(String, usize)>,
    pub changes: Vec<(String, usize)>,
    /// Links from changed files, by kind.
    pub links: Vec<(String, usize)>,
    pub comment_only: usize,
    pub unused: usize,
    pub has_symbols: bool,
    /// Files with changed functions to show.
    pub functions: usize,
    /// Outside files there are, shown or not.
    pub outside: usize,
    /// Links from changed files where none of the names used changed,
    /// shown or not.
    pub unchanged_links: usize,
    pub generated: usize,
    /// Tests, fixtures, mocks and stories, shown or not.
    pub tests: usize,
    /// Files whose changed code at least 1, 3 and 10 files use, and all.
    pub used: [usize; 4],
    /// Language servers: one is ready, or none is on.
    pub lsp_ready: bool,
}

/// The steps of the "Exported to" filter.
pub const USER_STEPS: [usize; 4] = [0, 1, 3, 10];

impl Counts {
    fn of(
        view: &View,
        facts: &HashMap<String, Facts>,
        users: &HashMap<String, usize>,
        graphs: &[&Graph],
        outside: usize,
    ) -> Counts {
        let blank = Facts::default();
        let fact = |f: &kopling_canvas::File| facts.get(f.path()).unwrap_or(&blank);
        let files = &view.files;
        let mut folders = logic::tally(files, |f| vec![logic::dir_of(f.path()).to_string()]);
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        let changed: HashSet<&str> = files.iter().map(|f| f.path()).collect();
        let from_changed: Vec<_> = view
            .edges
            .iter()
            .filter(|e| changed.contains(e.from.as_str()))
            .collect();
        let used_at_least = |n: usize| {
            files
                .iter()
                .filter(|f| users.get(f.path()).copied().unwrap_or(0) >= n)
                .count()
        };
        Counts {
            statuses: logic::tally(files, |f| vec![f.status.clone()]),
            languages: logic::tally(files, |f| vec![fact(f).language.clone()]),
            folders,
            kinds: logic::tally(files, |f| fact(f).kinds()),
            changes: logic::tally(files, |f| fact(f).changes()),
            links: logic::tally(&from_changed, |e| {
                vec![logic::link_kind(&e.uses).to_string()]
            }),
            comment_only: files.iter().filter(|f| fact(f).comment_only).count(),
            unused: files.iter().filter(|f| fact(f).unused).count(),
            has_symbols: files.iter().any(|f| !f.symbols.is_empty()),
            functions: files.iter().filter(|f| !f.symbols.is_empty()).count(),
            outside,
            unchanged_links: from_changed
                .iter()
                .filter(|e| !e.uses.iter().any(|u| u.changed))
                .count(),
            generated: graphs
                .iter()
                .map(|g| g.files.iter().filter(|f| f.generated).count())
                .sum(),
            tests: graphs
                .iter()
                .map(|g| g.files.iter().filter(|f| f.test && !f.generated).count())
                .sum(),
            used: USER_STEPS.map(used_at_least),
            lsp_ready: graphs
                .iter()
                .flat_map(|g| &g.lsp)
                .any(|l| l.state == LspState::Ready),
        }
    }
}

impl Model {
    /// The files marked as reviewed, for **Leave out › Reviewed files**.
    /// The reading's, which calls [`Model::refilter`] when a mark changes.
    pub fn reviewed_paths(&self) -> HashSet<String> {
        self.reviewed_set().clone()
    }

    /// What the filters leave on the canvas now.
    pub fn filtered(&self) -> &Arc<Outcome> {
        &self.filters.now
    }

    /// The view on the canvas now: with only what passes, when hiding.
    /// Find-a-file lists its files.
    pub fn on_canvas(&self) -> Option<&Arc<View>> {
        match &self.filters.laid {
            Some((view, _)) => Some(view),
            None => self.view.as_ref(),
        }
    }

    /// What the ☰ menu says while filters are on: like "3 files faded",
    /// or "on" when they leave nothing out. `None` with no filters.
    pub fn filtered_label(&self) -> Option<String> {
        self.filters.filters.filtering().then(|| {
            self.filters
                .now
                .label
                .clone()
                .unwrap_or_else(|| "on".into())
        })
    }

    /// Opens the filter panel, or closes it, and keeps that for next time.
    pub fn toggle_filters(&mut self, cx: &mut Context<Self>) {
        self.filters.open = !self.filters.open;
        let open = self.filters.open;
        cx.default_global::<Saved>().0.filters_open = Some(open);
        let change = SavedView {
            filters_open: Some(open),
            ..SavedView::default()
        };
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = view::save(&server, &change, &[]) {
                kopling_log::warn!("couldn't save the filter panel: {e:#}");
            }
        })
        .detach();
        cx.notify();
    }

    /// Sets the filters. The canvas fades, or lays out again when hiding.
    pub fn set_filters(&mut self, filters: Filters, cx: &mut Context<Self>) {
        if self.filters.filters != filters {
            self.filters.filters = filters;
            self.refilter(cx);
        }
    }

    /// Changes the filters with `f`.
    pub fn change_filters(&mut self, f: impl FnOnce(&mut Filters), cx: &mut Context<Self>) {
        let mut next = self.filters.filters.clone();
        f(&mut next);
        self.set_filters(next, cx);
    }

    /// Clears every filter. Fade or Hide stays.
    pub fn reset_filters(&mut self, cx: &mut Context<Self>) {
        let hide = self.filters.filters.hide;
        self.set_filters(Filters::none(hide), cx);
    }

    /// Works out again what passes, if what it comes from changed, and
    /// lays the canvas out again if what it hides changed.
    pub fn refilter(&mut self, cx: &mut Context<Self>) {
        if !self.work_out() {
            return;
        }
        let narrowed = self.filters.laid.as_ref().map(|(_, n)| n.as_ref());
        let wanted = self.filters.now.kept();
        if narrowed.is_some_and(|n| n != wanted.as_ref()) {
            self.filters.refits += 1;
            self.lay_out(cx);
        }
        cx.notify();
    }

    /// The view to lay out: the model's, or with only what passes, when
    /// hiding. `lay_out` in `repo/model.rs` takes it from here.
    pub(crate) fn view_to_lay_out(&mut self) -> Option<Arc<View>> {
        let full = self.view.clone()?;
        self.work_out();
        let (view, narrowed) = match self.filters.now.kept() {
            Some(kept) => {
                let followed = logic::drop_links(&full, &self.filters.filters.links);
                (Arc::new(logic::narrow(&followed, &kept)), Some(kept))
            }
            None => (full, None),
        };
        self.filters.laid = Some((view.clone(), narrowed));
        Some(view)
    }

    /// Works out what passes, if the view, the filters, the open file or
    /// the reviewed marks changed. True if it did.
    fn work_out(&mut self) -> bool {
        let Some(view) = self.view.clone() else {
            return false;
        };
        self.end_stale_focus(&view);
        self.sync_reading();
        let part = self.summary.picked.clone();
        let from = From {
            view: Arc::as_ptr(&view) as usize,
            filters: self.filters_now(&view),
            selected: self.selected.clone(),
            reviewed: self.reading.stamp,
            part: part.as_ref().map(|p| Arc::as_ptr(p) as usize),
        };
        if self.filters.from.as_ref() == Some(&from) {
            return false;
        }
        let same_view = self
            .filters
            .from
            .as_ref()
            .is_some_and(|f| f.view == from.view);
        let reviewed = self.reviewed_paths();
        let facts = self.facts();
        let (counts, users) = if same_view {
            let now = &self.filters.now;
            (now.counts.clone(), now.users.clone())
        } else {
            let users = logic::users_of(&view);
            let graphs: Vec<&Graph> = self
                .repos
                .iter()
                .filter_map(|r| r.graph.as_deref())
                .collect();
            let outside = self
                .workspace
                .as_ref()
                .map_or(0, |w| kopling_canvas::view::find_ghosts(&w.files).len());
            let counts = Counts::of(&view, &facts, &users, &graphs, outside);
            (Arc::new(counts), Arc::new(users))
        };
        let given = Given {
            reviewed: Some(&reviewed),
            users: Some(&users),
            keep: from.selected.as_deref(),
            part: part.as_ref().map(|p| &p.paths),
        };
        let mut now = outcome(&view, &facts, &from.filters, given, counts, users.clone());
        // Close-up hides all but the open file's links: N and P still
        // walk what the panel's own filters pass.
        if self.close_up() {
            let own = &self.filters.filters;
            now.walk = Some(match own.filtering() || part.is_some() {
                true => {
                    let followed = logic::drop_links(&view, &own.links);
                    logic::matching(&followed, &facts, own, given)
                }
                false => view.files.iter().map(|f| f.path().to_string()).collect(),
            });
        }
        self.filters.now = Arc::new(now);
        self.filters.from = Some(from);
        true
    }

    /// Whether close-up is on here: not in Diff, which has no panel.
    pub fn close_up(&self) -> bool {
        self.filters.close_up && self.options.grouping != kopling_canvas::Grouping::Diff
    }

    /// Turns close-up on or off, and lays the canvas out again.
    pub fn toggle_close_up(&mut self, cx: &mut Context<Self>) {
        self.filters.close_up = !self.filters.close_up;
        self.filters.refits += 1;
        self.refilter(cx);
    }

    /// The filters to apply: the panel's, or in close-up, with a focus on
    /// the open file. A closed group's card isn't a file: no focus then.
    fn filters_now(&self, view: &View) -> Filters {
        let open = self.selected.as_deref().filter(|p| {
            view.files.iter().any(|f| f.path() == *p)
                || view.ghosts.iter().any(|g| g.path == *p)
                || view.servers.iter().any(|s| s.path == *p)
        });
        match self.close_up() {
            true => logic::close_up(&self.filters.filters, open),
            false => self.filters.filters.clone(),
        }
    }

    /// Focus ends when its file leaves the canvas, or a new range shows.
    fn end_stale_focus(&mut self, view: &View) {
        let range = self.repo().range.clone();
        if self.filters.range != range {
            self.filters.range = range;
            self.filters.filters.focus = None;
        }
        let gone = self.filters.filters.focus.as_ref().is_some_and(|f| {
            let p = f.path.as_str();
            !view.files.iter().any(|f| f.path() == p)
                && !view.ghosts.iter().any(|g| g.path == p)
                && !view.servers.iter().any(|s| s.path == p)
        });
        if gone {
            self.filters.filters.focus = None;
        }
    }

    /// Each changed file's facts, by its path on the canvas: worked out
    /// again only when a graph is new.
    fn facts(&mut self) -> Arc<HashMap<String, Facts>> {
        let graphs: Vec<usize> = self
            .repos
            .iter()
            .map(|r| r.graph.as_ref().map_or(0, |g| Arc::as_ptr(g) as usize))
            .collect();
        if let Some((seen, facts)) = &self.filters.facts
            && *seen == graphs
        {
            return facts.clone();
        }
        let mut facts = HashMap::new();
        for repo in &self.repos {
            let Some(graph) = &repo.graph else { continue };
            for f in &graph.files {
                // Graphs have their repo key in front already.
                let path = f.path().to_string();
                facts.insert(path, Facts::of(f));
            }
        }
        let facts = Arc::new(facts);
        self.filters.facts = Some((graphs, facts.clone()));
        facts
    }

    /// The view built again with `options`, then laid out. Off the main
    /// thread.
    fn rebuild_view(&mut self, options: Options, cx: &mut Context<Self>) {
        self.options = options;
        self.filters.refits += 1;
        let workspace = match (&self.workspace, self.is_loading()) {
            (Some(w), false) => w.clone(),
            // A load that runs has the old options: load again after it.
            _ => return self.reload(cx),
        };
        let work = cx.background_spawn(async move { build_view(&workspace, options) });
        cx.spawn(async move |this, cx| {
            let view = work.await;
            let _ = this.update(cx, |this, cx| {
                // Switched again meanwhile: that one's view comes.
                if this.options == options {
                    this.view = Some(Arc::new(view));
                    this.lay_out(cx);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// **Show › Outside users**: files outside the diff that use changed
    /// code. Off by default; the view saves the pick, for every tab.
    pub fn toggle_outside(&mut self, cx: &mut Context<Self>) {
        let on = !self.options.show_outside;
        crate::saved_view::save_flag(
            &self.server,
            crate::api::view::SavedView {
                outside: Some(on),
                ..Default::default()
            },
            cx,
        );
        self.rebuild_view(
            Options {
                show_outside: on,
                ..self.options
            },
            cx,
        );
    }

    /// **Show › Unchanged dependencies**: lines between files, and the files
    /// under Imports and Exports, where none of the names used changed.
    /// Off by default; the view saves the pick, for every tab. The cards
    /// stay where they are.
    pub fn toggle_unchanged_links(&mut self, cx: &mut Context<Self>) {
        let on = !self.unchanged_links;
        self.unchanged_links = on;
        crate::saved_view::save_flag(
            &self.server,
            crate::api::view::SavedView {
                unchanged_links: Some(on),
                ..Default::default()
            },
            cx,
        );
        self.lay_out(cx);
        cx.notify();
    }

    /// **Names on lines**: always, on focus, or off. The view saves the
    /// pick, for every tab.
    pub fn set_line_names(&mut self, shown: crate::link_names::Shown, cx: &mut Context<Self>) {
        self.line_names = shown;
        crate::saved_view::save_flag(
            &self.server,
            crate::api::view::SavedView {
                line_names: Some(shown.key().into()),
                ..Default::default()
            },
            cx,
        );
        cx.notify();
    }

    /// **Direction**: which way links run in Flow and Folders. Saved for
    /// every tab.
    pub fn set_direction(&mut self, direction: kopling_canvas::Direction, cx: &mut Context<Self>) {
        if self.direction == direction {
            return;
        }
        self.direction = direction;
        crate::saved_view::save_flag(
            &self.server,
            crate::api::view::SavedView {
                direction: Some(direction),
                ..Default::default()
            },
            cx,
        );
        self.lay_out(cx);
        cx.notify();
    }

    /// **Show › Generated**: lock files, minified files and the like.
    pub fn toggle_generated(&mut self, cx: &mut Context<Self>) {
        self.rebuild_view(
            Options {
                show_generated: !self.options.show_generated,
                ..self.options
            },
            cx,
        );
    }

    /// **Show › Tests**: tests, fixtures, mocks and stories.
    pub fn toggle_tests(&mut self, cx: &mut Context<Self>) {
        self.rebuild_view(
            Options {
                show_tests: !self.options.show_tests,
                ..self.options
            },
            cx,
        );
    }

    /// **Show › Functions**: every file with changed functions opens to
    /// show them, or all close.
    pub fn toggle_functions(&mut self, cx: &mut Context<Self>) {
        self.opened = if self.opened.is_empty() {
            let view = self.view.as_deref();
            view.map_or(Vec::new(), |v| {
                v.files
                    .iter()
                    .filter(|f| !f.symbols.is_empty())
                    .map(|f| f.path().to_string())
                    .collect()
            })
        } else {
            Vec::new()
        };
        self.lay_out(cx);
        cx.notify();
    }
}

/// What passes `filters` on `view`, and what to fade.
fn outcome(
    view: &View,
    facts: &HashMap<String, Facts>,
    filters: &Filters,
    given: Given,
    counts: Arc<Counts>,
    users: Arc<HashMap<String, usize>>,
) -> Outcome {
    // A picked part narrows the canvas even with no filter on.
    let part = given.part.is_some();
    let filtering = filters.filtering() || part;
    let all = || {
        view.files
            .iter()
            .map(|f| f.path())
            .chain(view.ghosts.iter().map(|g| g.path.as_str()))
            .chain(view.servers.iter().map(|s| s.path.as_str()))
    };
    if !filtering {
        return Outcome {
            passing: all().map(str::to_string).collect(),
            counts,
            users,
            ..Outcome::default()
        };
    }
    let followed = logic::drop_links(view, &filters.links);
    let passing = logic::matching(&followed, facts, filters, given);
    let left_out = all().filter(|p| !passing.contains(*p)).count();
    let left_links = view.edges.len() - followed.edges.len();
    // Boxes holding a path that passes, and the boxes around them.
    let mut lit = HashSet::new();
    for (path, home) in &view.homes {
        if !passing.contains(path) {
            continue;
        }
        let mut at = home.as_str();
        loop {
            if !lit.insert(at.to_string()) {
                break;
            }
            match at.rfind('/') {
                Some(i) => at = &at[..i],
                None => break,
            }
        }
        lit.insert(String::new());
    }
    let batches = view
        .batches
        .iter()
        .map(|b| {
            let id = kopling_canvas::batch_id(b.key());
            (id, b.paths.iter().any(|p| passing.contains(p)))
        })
        .collect();
    Outcome {
        fade: !filters.hide,
        lit,
        batches,
        hidden_kinds: filters.links.clone(),
        changed: view.files.iter().map(|f| f.path().to_string()).collect(),
        hiding: filters.hide || part,
        label: logic::left_out_label(left_out, left_links, filters.hide),
        left_out,
        passing,
        walk: None,
        counts,
        users,
    }
}

/// Opens the panel as the saved view left it, when a tab opens.
pub fn start_open(model: &Entity<Model>, cx: &mut App) {
    let open = saved_view::saved(cx).filters_open.unwrap_or(false);
    model.update(cx, |m, _| m.filters.open = open);
}

/// **F** opens the panel or closes it.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &ToggleFilters, _, cx| {
        m.toggle_filters(cx)
    }))
    .on_action(keys::on(model, |m, _: &CloseUp, _, cx| {
        m.toggle_close_up(cx)
    }))
}

#[cfg(all(test, feature = "shot"))]
mod tests;
