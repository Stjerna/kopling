//! The Standard view's page, drawn: the file tree on the left, and
//! every file's diff in one long list on the right.
//!
//! Each file is a file panel of its own ([`DiffPanel::embedded`]), made
//! once the file comes near the view. Its rows are drawn in the page's
//! list, from its slot on, and it scrolls that list: so ⌘+click,
//! comments, notes, find and blame work as in the file panel.
//!
//! The file at the top is the model's selected file: **N**, **P** and
//! **R** go by it, and picking a file elsewhere scrolls to it.

mod find;

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::logic::{self, Entry, HEAD, Layout, Slot};
use super::{Go, Router};
use crate::diff::scrolling::{ListGlide, keep_row, page_of as page_height};
use crate::diff::{DiffPanel, Embed, Frame, row_height};
use crate::graph::{DiffRange, FileNode};
use crate::keys::{
    self, ArrowNextFile, ArrowPreviousFile, Bottom, FindInFile, NextFile, OpenInEditor, PageDown,
    PageUp, PreviousFile, ScrollDown, ScrollUp, Top, WholeFile,
};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;

/// How far J, K and the arrows scroll, in pixels.
const STEP: f32 = 60.0;
/// The room left and right of the files, and how round their corners are.
const INSET: f32 = 12.0;
const ROUND: f32 = 6.0;
/// Narrower than this, the files show in one column, not side by side.
const SPLIT_MIN: f32 = 760.0;
/// The tree's width before it was dragged, and how narrow and wide it
/// can be. Kept in the saved view as `tree`.
const TREE_W: f32 = 260.0;
const TREE_MIN: f32 = 160.0;
const TREE_MAX: f32 = 640.0;

/// Whether a list this wide has room for side by side. It is zero until
/// the first draw.
fn has_room(width: Pixels) -> bool {
    width == px(0.0) || width >= px(SPLIT_MIN)
}

/// The tree's width now: as dragged, or the default.
fn tree_width(cx: &App) -> f32 {
    crate::saved_view::width("tree", cx)
        .unwrap_or(TREE_W)
        .clamp(TREE_MIN, TREE_MAX)
}

/// A file on the page.
struct Block {
    path: String,
    /// The slot of its first row, under its header. Its panel reads it.
    start: Rc<Cell<usize>>,
    panel: Option<Entity<DiffPanel>>,
    /// Its rows until its panel is made, and the file they were
    /// counted from.
    estimate: usize,
    counted: usize,
    /// A file outside the change that ⌘+click opened: its ✕ closes it.
    visit: bool,
    /// Its matches, while the find bar shows.
    found: Option<find::Found>,
    _observe: Option<Subscription>,
}

impl Block {
    fn new(path: String) -> Block {
        Block {
            path,
            start: Rc::new(Cell::new(0)),
            panel: None,
            estimate: 1,
            counted: 0,
            visit: false,
            found: None,
            _observe: None,
        }
    }
}

/// A spot on the page, by its file: files above it may fold or grow, and
/// it is still the same spot.
struct Place {
    path: String,
    visit: bool,
    /// Slots under the file's first one.
    below: usize,
    /// Pixels into that slot.
    into: f32,
}

/// What is compared: each repo's range, by its path, and the commit
/// stepped to.
#[derive(Default, PartialEq)]
struct Compared {
    ranges: BTreeMap<String, Option<DiffRange>>,
    step: Option<String>,
}

impl Compared {
    fn of(m: &Model) -> Compared {
        Compared {
            ranges: m
                .repos
                .iter()
                .map(|r| (r.path.clone(), r.range.clone()))
                .collect(),
            step: m.step_id(),
        }
    }

    /// Whether `new` compares something else. A repo added or taken off
    /// leaves the others as they were.
    fn differs(&self, new: &Compared) -> bool {
        self.step != new.step
            || self
                .ranges
                .iter()
                .any(|(path, range)| new.ranges.get(path).is_some_and(|r| r != range))
    }
}

/// What a file's header shows, worked out once a frame.
#[derive(Clone)]
struct Head {
    block: usize,
    path: String,
    status: String,
    /// Its open comment threads.
    threads: usize,
    added: u32,
    removed: u32,
    reviewed: bool,
    can_review: bool,
    folded: bool,
    /// Folded for its size: it says so, with a button.
    held: bool,
    visit: bool,
    panel: Option<Entity<DiffPanel>>,
    has_whole: bool,
    whole: bool,
    blame_on: bool,
    has_notes: bool,
    notes_on: bool,
    editor_line: Option<u32>,
}

pub struct Page {
    model: Entity<Model>,
    scroll: UniformListScrollHandle,
    blocks: Vec<Block>,
    layout: Layout,
    /// The changed files the blocks were made from, in page order, and
    /// the order.
    files: Vec<String>,
    order: logic::Order,
    /// Folders folded in the tree.
    folded_dirs: HashSet<String>,
    /// Files folded or opened by hand: `true` is folded.
    folds: HashMap<String, bool>,
    /// The reviewed files, as last seen: a new tick folds its file.
    reviewed: HashSet<String>,
    /// Each file's open comment threads, this frame.
    threads: HashMap<String, usize>,
    /// Find in every file, on ⌘F, while it shows.
    find: Option<find::Find>,
    /// Where **← Back** goes: the spot at the top before each jump.
    trail: Vec<Place>,
    /// A key's scroll on its way, across files.
    glide: ListGlide,
    /// The files show side by side now. Their panels read it.
    split: Rc<Cell<bool>>,
    /// How tall the rows were when it last drew.
    row_h: f32,
    /// What the files outside the change were opened on.
    compared: Compared,
    /// The file at the top, as last told to the model.
    current: Option<String>,
    tree_scroll: ScrollHandle,
    _model: Subscription,
    /// Settings may change the order.
    _saved: Subscription,
    /// A drag of the tree's edge: where the mouse and the width started.
    resize: Option<(Pixels, f32)>,
}

impl Page {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let me = cx.entity().downgrade();
        let router: Router = Rc::new(move |go, cx: &mut App| {
            let me = me.clone();
            // After the panel that asked is done with its update.
            cx.defer(move |cx| {
                let _ = me.update(cx, |p, cx| p.go(go, cx));
            });
        });
        model.update(cx, |m, _| m.standard.router = Some(router));
        let observe = cx.observe(&model, |this, _, cx| this.sync(cx));
        let saved = cx.observe_global::<crate::saved_view::Saved>(|this, cx| {
            if crate::saved_view::file_order(cx) != this.order {
                this.sync(cx);
            }
        });
        let mut page = Page {
            model,
            scroll: UniformListScrollHandle::new(),
            blocks: Vec::new(),
            layout: Layout::default(),
            files: Vec::new(),
            order: logic::Order::default(),
            folded_dirs: HashSet::new(),
            folds: HashMap::new(),
            reviewed: HashSet::new(),
            threads: HashMap::new(),
            find: None,
            trail: Vec::new(),
            glide: ListGlide::default(),
            split: Rc::default(),
            row_h: row_height(),
            compared: Compared::default(),
            current: None,
            tree_scroll: ScrollHandle::new(),
            _model: observe,
            _saved: saved,
            resize: None,
        };
        page.sync(cx);
        page
    }

    /// Brings the files up to date with the model's, and scrolls to the
    /// selected file when it was picked elsewhere.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        if !m.standard.on {
            return;
        }
        // Ticked or not, on R too: it folds or opens by that again.
        let reviewed = m.reviewed_set();
        if *reviewed != self.reviewed {
            for path in reviewed.symmetric_difference(&self.reviewed) {
                self.folds.remove(path);
            }
            self.reviewed = reviewed.clone();
        }
        let walk = m.walk();
        self.order = crate::saved_view::file_order(cx);
        let files = logic::page_order(&walk, self.order, &walk);
        let compared = Compared::of(m);
        // Another range: files opened from outside the change show the
        // old one.
        let stale = self.compared.differs(&compared) && self.blocks.iter().any(|b| b.visit);
        self.compared = compared;
        if stale {
            self.blocks.retain(|b| !b.visit);
        }
        if stale || files != self.files {
            self.rebuild(files.clone(), cx);
        }
        if self.model.read(cx).standard.files != files {
            cx.defer({
                let model = self.model.clone();
                move |cx| model.update(cx, |m, _| m.standard.files = files)
            });
        }
        let selected = self.model.read(cx).selected.clone();
        if selected.is_some()
            && selected != self.current
            && let Some(b) = self.index(selected.as_deref().unwrap_or_default())
        {
            self.current = selected;
            self.relayout(false, cx);
            self.scroll_to_block(b);
        }
        cx.notify();
    }

    /// Makes the blocks for `files`, keeping the panels of files that
    /// stay. A file ⌘+click opened stays under the file it was under, or
    /// the nearest one above that is left. It goes when it is in the
    /// change by now: the page has it then.
    fn rebuild(&mut self, files: Vec<String>, cx: &mut Context<Self>) {
        let mut old: HashMap<String, Block> = HashMap::new();
        // Each with how many of the old files were above it.
        let mut visits: Vec<(usize, Block)> = Vec::new();
        let mut above: Vec<String> = Vec::new();
        for b in self.blocks.drain(..) {
            if b.visit {
                visits.push((above.len(), b));
            } else {
                above.push(b.path.clone());
                old.insert(b.path.clone(), b);
            }
        }
        self.blocks = files
            .iter()
            .map(|p| old.remove(p).unwrap_or_else(|| Block::new(p.clone())))
            .collect();
        for (n, visit) in visits {
            if files.contains(&visit.path) {
                continue;
            }
            let under = above[..n].iter().rev().find_map(|p| self.index(p));
            let mut at = under.map_or(0, |i| i + 1);
            // After the ones already there, to keep their order.
            while self.blocks.get(at).is_some_and(|b| b.visit) {
                at += 1;
            }
            self.blocks.insert(at, visit);
        }
        self.files = files;
        self.relayout(false, cx);
    }

    fn index(&self, path: &str) -> Option<usize> {
        self.blocks.iter().position(|b| b.path == path)
    }

    /// Whether block `b` shows only its header.
    fn folded(&self, b: &Block, cx: &App) -> bool {
        if b.visit {
            return false;
        }
        if let Some(&folded) = self.folds.get(&b.path) {
            return folded;
        }
        let m = self.model.read(cx);
        let changed = m.file(&b.path).map_or(0, |f| f.additions + f.deletions);
        let most = crate::code::of(cx).fold;
        logic::starts_folded(changed, m.reviewed_set().contains(&b.path), most)
    }

    /// Whether block `b` is folded for its size: not by hand, and not
    /// for being reviewed.
    fn held(&self, b: &Block, cx: &App) -> bool {
        self.folded(b, cx)
            && !self.folds.contains_key(&b.path)
            && !self.model.read(cx).reviewed_set().contains(&b.path)
    }

    /// Whether every changed file is folded.
    fn all_folded(&self, cx: &App) -> bool {
        self.blocks.iter().all(|b| b.visit || self.folded(b, cx))
    }

    /// **Fold all** and **Open all**.
    fn fold_all(&mut self, folded: bool, cx: &mut Context<Self>) {
        let top = self.top_block();
        for b in self.blocks.iter().filter(|b| !b.visit) {
            self.folds.insert(b.path.clone(), folded);
        }
        self.relayout(!folded, cx);
        // Folded, the file you were in stays at the top.
        if folded && let Some(b) = top {
            self.scroll_to_block(b);
        }
        cx.notify();
    }

    /// Works out where each file sits again. With `keep`, the line at
    /// the top stays there when files above it change. True when
    /// anything moved.
    fn relayout(&mut self, keep: bool, cx: &mut Context<Self>) -> bool {
        // Rows for files whose panel isn't made yet, from their diff.
        for b in &mut self.blocks {
            if b.panel.is_some() || b.visit {
                continue;
            }
            let Some(file) = self.model.read(cx).file(&b.path).cloned() else {
                continue;
            };
            let id = std::sync::Arc::as_ptr(&file) as usize;
            if b.counted != id {
                b.counted = id;
                b.estimate = match file.note() {
                    Some(_) => 1,
                    None => crate::diff::estimate(&file, self.split.get()).max(1),
                };
            }
        }
        let counts: Vec<usize> = self
            .blocks
            .iter()
            .map(|b| {
                if self.held(b, cx) {
                    logic::HELD
                } else if self.folded(b, cx) {
                    0
                } else if let Some(p) = &b.panel {
                    p.read(cx).count()
                } else {
                    b.estimate
                }
            })
            .collect();
        let layout = Layout::of(counts);
        if layout == self.layout {
            return false;
        }
        let base = self.scroll.0.borrow().base_handle.clone();
        // An offset is zero at the top, and goes down from there.
        let scrolled = -base.offset().y.as_f32();
        let top = (scrolled / row_height()).floor().max(0.0) as usize;
        let into = scrolled - top as f32 * row_height();
        let kept = layout.kept_slot(&self.layout, top);
        self.layout = layout;
        for (i, b) in self.blocks.iter().enumerate() {
            b.start.set(self.layout.body_start(i));
        }
        if keep && let Some(slot) = kept.filter(|&s| s != top) {
            let y = -(px(slot as f32 * row_height()) + px(into));
            let (from, to) = (base.offset(), point(base.offset().x, y));
            base.set_offset(to);
            self.glide.shift(from, to);
        }
        true
    }

    /// Makes the panels of the files near the view.
    fn make_panels(&mut self, cx: &mut Context<Self>) -> bool {
        let base = self.scroll.0.borrow().base_handle.clone();
        let height = base.bounds().size.height.as_f32();
        let height = if height > 0.0 { height } else { 1200.0 };
        let scrolled = -base.offset().y.as_f32();
        let from = ((scrolled - height) / row_height()).max(0.0) as usize;
        let to = ((scrolled + height * 2.0) / row_height()) as usize;
        let mut made = false;
        for i in self.layout.files_within(from, to) {
            if i >= self.blocks.len() {
                continue;
            }
            if self.blocks[i].panel.is_some() || self.folded(&self.blocks[i], cx) {
                continue;
            }
            self.make_panel(i, cx);
            made = true;
        }
        made
    }

    fn make_panel(&mut self, i: usize, cx: &mut Context<Self>) -> Entity<DiffPanel> {
        if let Some(p) = &self.blocks[i].panel {
            return p.clone();
        }
        let embed = Embed {
            path: self.blocks[i].path.clone(),
            start: self.blocks[i].start.clone(),
            split: self.split.clone(),
        };
        let (model, scroll) = (self.model.clone(), self.scroll.clone());
        let panel = cx.new(|cx| DiffPanel::embedded(model, embed, scroll, cx));
        // Its rows changed: the files under it move.
        let observe = cx.observe(&panel, |this, _, cx| {
            this.relayout(true, cx);
            cx.notify();
        });
        self.blocks[i].panel = Some(panel.clone());
        self.blocks[i]._observe = Some(observe);
        panel
    }

    /// Side by side when it is picked and there is room, else one
    /// column. The line at the top stays there.
    fn sync_split(&mut self, cx: &mut Context<Self>) {
        let width = self.scroll.0.borrow().base_handle.bounds().size.width;
        let split = self.model.read(cx).standard.side_by_side && has_room(width);
        if split == self.split.get() {
            return;
        }
        let place = self.place();
        let pilot = self.pilot();
        let line = pilot.as_ref().and_then(|p| p.read(cx).place());
        self.split.set(split);
        for b in &mut self.blocks {
            b.counted = 0;
        }
        self.relayout(false, cx);
        match (pilot, line) {
            (Some(p), Some(line)) => p.update(cx, |p, _| p.go_to_place(Some(line))),
            _ => {
                let base = self.scroll.0.borrow().base_handle.clone();
                if let Some(y) = place.and_then(|p| self.offset_of(&p)) {
                    base.set_offset(point(base.offset().x, y));
                }
            }
        }
    }

    /// The slot at the top of the list.
    fn top_slot(&self) -> usize {
        let base = self.scroll.0.borrow().base_handle.clone();
        let scrolled = -base.offset().y.as_f32();
        ((scrolled + row_height() / 2.0) / row_height())
            .floor()
            .max(0.0) as usize
    }

    /// The file at the top of the list.
    fn top_block(&self) -> Option<usize> {
        let top = self.top_slot().min(self.layout.total.saturating_sub(1));
        self.layout.file_at(top)
    }

    /// The panel of the file at the top: the keys that act on one file
    /// act on it.
    fn pilot(&self) -> Option<Entity<DiffPanel>> {
        self.blocks.get(self.top_block()?)?.panel.clone()
    }

    fn panels(&self) -> impl Iterator<Item = &Entity<DiffPanel>> {
        self.blocks.iter().filter_map(|b| b.panel.as_ref())
    }

    /// Tells the model which file is at the top, once it changed.
    fn tell_current(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.top_block() else {
            return;
        };
        let block = &self.blocks[b];
        if block.visit || self.current.as_deref() == Some(block.path.as_str()) {
            return;
        }
        let path = block.path.clone();
        self.current = Some(path.clone());
        let model = self.model.clone();
        cx.defer(move |cx| model.update(cx, |m, cx| m.select(Some(path), cx)));
    }

    /// Scrolls file `b`'s header to the top.
    fn scroll_to_block(&mut self, b: usize) {
        if let Some(&start) = self.layout.starts.get(b) {
            self.scroll
                .scroll_to_item_strict(start, ScrollStrategy::Top);
        }
    }

    /// A file of the tree was clicked: to its header, opened.
    fn go_to_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(b) = self.index(path) else {
            return;
        };
        if self.folded(&self.blocks[b], cx) {
            self.folds.insert(path.to_string(), false);
        }
        self.current = Some(path.to_string());
        let path = path.to_string();
        self.model.update(cx, |m, cx| m.select(Some(path), cx));
        self.relayout(false, cx);
        self.scroll_to_block(b);
        cx.notify();
    }

    /// Goes where a file asked, with a way back.
    fn go(&mut self, go: Go, cx: &mut Context<Self>) {
        self.trail.extend(self.place());
        match go {
            Go::Jump(jump) => {
                let Some(b) = self.index(&jump.path) else {
                    // A file outside the change: open it on its own.
                    let def = crate::diff::links::Definition {
                        path: jump.path.clone(),
                        name: String::new(),
                        line: jump.lines.first().copied(),
                        confirmed: true,
                        operation: None,
                    };
                    let at = self.model.read(cx).at(&jump.path);
                    let (repo, key, range) = match at {
                        Some(at) => (
                            at.repo.clone(),
                            self.model.read(cx).repo_at(at.index).key.clone(),
                            at.range,
                        ),
                        None => (
                            self.model.read(cx).repo().path.clone(),
                            String::new(),
                            Default::default(),
                        ),
                    };
                    return self.visit(def, repo, key, range, cx);
                };
                self.folds.insert(jump.path.clone(), false);
                self.relayout(false, cx);
                let panel = self.make_panel(b, cx);
                self.relayout(false, cx);
                if jump.lines.is_empty() {
                    self.scroll_to_block(b);
                } else {
                    panel.update(cx, |p, cx| p.jump_to(jump, cx));
                }
            }
            Go::Visit {
                def,
                repo,
                key,
                range,
            } => self.visit(def, repo, key, range, cx),
        }
        cx.notify();
    }

    /// Opens the file outside the change ⌘+click found `def` in, as a
    /// file of its own under the file at the top.
    fn visit(
        &mut self,
        def: crate::diff::links::Definition,
        repo: String,
        key: String,
        range: crate::graph::DiffRange,
        cx: &mut Context<Self>,
    ) {
        let at = match self
            .blocks
            .iter()
            .position(|b| b.visit && b.path == def.path)
        {
            Some(at) => at,
            None => {
                let at = self.top_block().map_or(0, |b| b + 1).min(self.blocks.len());
                let mut block = Block::new(def.path.clone());
                block.visit = true;
                self.blocks.insert(at, block);
                self.relayout(false, cx);
                at
            }
        };
        let panel = self.make_panel(at, cx);
        panel.update(cx, |p, cx| p.show_visit(def, repo, key, range, cx));
        self.relayout(false, cx);
        cx.notify();
    }

    /// Closes a file ⌘+click opened.
    fn close_visit(&mut self, b: usize, cx: &mut Context<Self>) {
        if self.blocks.get(b).is_some_and(|b| b.visit) {
            self.blocks.remove(b);
            self.relayout(true, cx);
            cx.notify();
        }
    }

    /// The spot at the top of the list. `None` with no files.
    fn place(&self) -> Option<Place> {
        let scrolled = -self.scroll.0.borrow().base_handle.offset().y.as_f32();
        let slot = (scrolled / row_height()).floor().max(0.0) as usize;
        let top = slot.min(self.layout.total.checked_sub(1)?);
        let file = self.layout.file_at(top)?;
        let b = self.blocks.get(file)?;
        Some(Place {
            path: b.path.clone(),
            visit: b.visit,
            below: top - self.layout.starts[file],
            into: if top == slot {
                scrolled - slot as f32 * row_height()
            } else {
                0.0
            },
        })
    }

    /// The offset that brings `place` to the top: its file's header when
    /// the file is folded or got shorter. `None` when the file is gone.
    fn offset_of(&self, place: &Place) -> Option<Pixels> {
        let b = self
            .blocks
            .iter()
            .position(|b| b.path == place.path && b.visit == place.visit)?;
        let start = *self.layout.starts.get(b)?;
        let rows = self.layout.counts[b];
        let (below, into) = match place.below < HEAD + rows {
            true => (place.below, place.into),
            false => (0, 0.0),
        };
        Some(-px((start + below) as f32 * row_height() + into))
    }

    /// Scrolls by `dy` pixels, gliding there.
    fn glide_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        self.glide.add(&self.scroll, dy);
        cx.notify();
    }

    /// **← Back**: where the last jump left, or the one before it when
    /// that file is gone. False when there is none.
    pub fn back(&mut self, cx: &mut Context<Self>) -> bool {
        self.relayout(false, cx);
        let y = loop {
            let Some(place) = self.trail.pop() else {
                return false;
            };
            if let Some(y) = self.offset_of(&place) {
                break y;
            }
        };
        let base = self.scroll.0.borrow().base_handle.clone();
        base.set_offset(point(base.offset().x, y));
        cx.notify();
        true
    }

    fn toggle_fold(&mut self, b: usize, cx: &mut Context<Self>) {
        let Some(block) = self.blocks.get(b) else {
            return;
        };
        let folded = !self.folded(block, cx);
        let path = block.path.clone();
        self.folds.insert(path, folded);
        self.relayout(false, cx);
        // Folded, its header comes to the top when it was above it.
        if folded && self.top_block() == Some(b) {
            self.scroll_to_block(b);
        }
        cx.notify();
    }

    fn toggle_dir(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.folded_dirs.remove(path) {
            self.folded_dirs.insert(path.to_string());
        }
        cx.notify();
    }

    fn set_reviewed(&mut self, path: &str, on: bool, cx: &mut Context<Self>) {
        self.folds.remove(path);
        let path = path.to_string();
        self.model.update(cx, |m, cx| m.set_reviewed(&path, on, cx));
        self.relayout(true, cx);
        cx.notify();
    }

    /// Each file's header, as it shows now.
    fn heads(&self, cx: &App) -> Vec<Head> {
        let m = self.model.read(cx);
        let reviewed = m.reviewed_set();
        self.blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let file = m.file(&b.path);
                let panel = b.panel.as_ref().map(|p| p.read(cx));
                Head {
                    block: i,
                    path: b.path.clone(),
                    status: match file {
                        _ if b.visit => "Outside the change".into(),
                        Some(f) => match (mark(f), f.renamed_from()) {
                            ("Renamed", Some(old)) => {
                                format!("Renamed from {}", old_name(old, &b.path))
                            }
                            (mark, _) => mark.into(),
                        },
                        None => String::new(),
                    },
                    threads: self.threads.get(&b.path).copied().unwrap_or(0),
                    added: file.map_or(0, |f| f.additions),
                    removed: file.map_or(0, |f| f.deletions),
                    reviewed: reviewed.contains(&b.path),
                    can_review: !b.visit && m.can_review(&b.path),
                    folded: self.folded(b, cx),
                    held: self.held(b, cx),
                    visit: b.visit,
                    panel: b.panel.clone(),
                    has_whole: panel.is_some_and(|p| p.has_whole()),
                    whole: panel.is_some_and(|p| p.shows_whole()),
                    blame_on: panel.is_some_and(|p| p.blame_on()),
                    has_notes: panel.is_some_and(|p| p.has_notes()),
                    notes_on: panel.is_some_and(|p| p.notes_on()),
                    editor_line: panel.and_then(|p| p.editor_line()),
                }
            })
            .collect()
    }
}

/// What happened to a file as a whole. Empty for one that only changed.
fn mark(file: &FileNode) -> &'static str {
    match file.status.as_str() {
        "added" => "New",
        "deleted" => "Deleted",
        _ if file.renamed_from().is_some() => "Renamed",
        _ => "",
    }
}

/// How a renamed file's old path shows: its name alone in the same
/// folder.
fn old_name<'a>(old: &'a str, now: &str) -> &'a str {
    // `now` may have its repo's key in front.
    let (from, to) = (logic::folder_of(old), logic::folder_of(now));
    let same = to == from || to.ends_with(&format!("/{from}"));
    match same && logic::name_of(old) != logic::name_of(now) {
        true => logic::name_of(old),
        false => old,
    }
}

/// How many open comment threads a file has. None shows nothing.
fn threads_mark(n: usize, pal: Palette) -> Option<Div> {
    (n > 0).then(|| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.0))
            .text_size(px(11.0))
            .text_color(pal.accent)
            .child(
                svg()
                    .path(crate::icons::COMMENTS)
                    .size(px(11.0))
                    .text_color(pal.accent),
            )
            .child(n.to_string())
    })
}

/// Row `k` of a big folded file's [`logic::HELD`]: its middle one says
/// why it is folded, with **Show diff**.
fn held_row(k: usize, head: &Head, page: &WeakEntity<Page>, pal: Palette) -> Div {
    let row = div().h(px(row_height()));
    if k != logic::HELD / 2 {
        return row;
    }
    let (b, page) = (head.block, page.clone());
    row.flex()
        .items_center()
        .gap_3()
        .px_4()
        .text_size(px(13.0))
        .text_color(pal.muted)
        .child(format!(
            "Folded because it is big: {} changed lines.",
            head.added + head.removed
        ))
        .child(spot(
            chip(("standard-show", b), "Show diff", true, pal).on_click(move |_, _, cx| {
                let _ = page.update(cx, |p, cx| p.toggle_fold(b, cx));
            }),
            format!("standard-show:{b}"),
        ))
}

/// A small button with a border, lit when `on`.
fn chip(id: impl Into<ElementId>, label: &'static str, on: bool, pal: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px_2()
        .rounded(px(6.0))
        .border_1()
        .border_color(if on { pal.accent } else { pal.border })
        .text_size(px(12.0))
        .cursor_pointer()
        .text_color(if on { pal.accent } else { pal.muted })
        .hover(|el| el.text_color(pal.text))
        .child(label)
}

/// A file's header: fold, name, counts, reviewed, and its buttons.
fn header(
    head: &Head,
    page: &WeakEntity<Page>,
    model: &Entity<Model>,
    mono: SharedString,
    pal: Palette,
    cx: &App,
) -> Div {
    let b = head.block;
    let (folder, name) = head.path.rsplit_once('/').unwrap_or(("", &head.path));
    let on_page = |f: fn(&mut Page, usize, &mut Context<Page>)| {
        let page = page.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |p, cx| f(p, b, cx));
        }
    };
    let on_panel = |f: fn(&mut DiffPanel, &mut Context<DiffPanel>)| {
        let panel = head.panel.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            if let Some(p) = &panel {
                p.update(cx, f);
            }
        }
    };
    let reviewed = {
        let page = page.clone();
        let (path, on) = (head.path.clone(), !head.reviewed);
        spot(
            div()
                .id(("standard-reviewed", b))
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .px_2()
                .rounded(px(6.0))
                .border_1()
                .border_color(if head.reviewed { pal.added } else { pal.border })
                .text_size(px(12.0))
                .cursor_pointer()
                .text_color(if head.reviewed { pal.added } else { pal.muted })
                .hover(|el| el.text_color(pal.text))
                .child(crate::widgets::steady(
                    if head.reviewed {
                        "✓ Reviewed"
                    } else {
                        "Reviewed"
                    },
                    &["✓ Reviewed"],
                ))
                .on_click(move |_, _, cx| {
                    let _ = page.update(cx, |p, cx| p.set_reviewed(&path, on, cx));
                }),
            "standard-reviewed",
        )
    };
    div()
        .size_full()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .bg(pal.surface_2)
        .border_1()
        .border_color(pal.border)
        .rounded_t(px(ROUND))
        .when(head.folded && !head.held, |el| el.rounded_b(px(ROUND)))
        .text_size(px(13.0))
        .child(
            div()
                .id(("standard-fold", b))
                .flex_none()
                .w(px(16.0))
                .text_color(pal.muted)
                .cursor_pointer()
                .hover(|el| el.text_color(pal.text))
                .child(if head.folded { "▸" } else { "▾" })
                .when(!head.visit, |el| el.on_click(on_page(Page::toggle_fold))),
        )
        .child(
            div()
                .id(("standard-name", b))
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_1()
                .overflow_hidden()
                .font_family(mono)
                .whitespace_nowrap()
                .cursor_pointer()
                .when(!head.visit, |el| el.on_click(on_page(Page::toggle_fold)))
                .when(!folder.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_shrink(1.0)
                            .min_w_0()
                            .truncate()
                            .text_color(pal.muted)
                            .child(format!("{folder}/")),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.text)
                        .child(name.to_string()),
                ),
        )
        .when(!head.status.is_empty(), |el| {
            el.child(
                div()
                    .flex_shrink(1.0)
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(head.status.clone()),
            )
        })
        .children(threads_mark(head.threads, pal))
        .when(!head.visit, |el| {
            el.child(
                div()
                    .flex()
                    .flex_none()
                    .gap_1()
                    .text_size(px(12.0))
                    .when(head.added > 0, |el| {
                        el.child(
                            div()
                                .text_color(pal.added)
                                .child(format!("+{}", head.added)),
                        )
                    })
                    .when(head.removed > 0, |el| {
                        el.child(
                            div()
                                .text_color(pal.removed)
                                .child(format!("−{}", head.removed)),
                        )
                    }),
            )
        })
        .when(!head.folded && head.has_notes, |el| {
            el.child(
                chip(("standard-notes", b), "Notes", head.notes_on, pal)
                    .on_click(on_panel(DiffPanel::toggle_notes)),
            )
        })
        .when(!head.folded && head.has_whole, |el| {
            el.child(
                chip(("standard-blame", b), "Blame", head.blame_on, pal)
                    .on_click(on_panel(DiffPanel::toggle_blame)),
            )
            .child(
                chip(("standard-whole", b), "Whole file", head.whole, pal)
                    .on_click(on_panel(DiffPanel::toggle_whole)),
            )
        })
        .children(
            head.editor_line
                .filter(|_| !head.folded)
                .map(|line| crate::editor::open_button(model, &head.path, line, pal, cx)),
        )
        .when(head.can_review, |el| el.child(reviewed))
        .when(head.visit, |el| {
            el.child(
                div()
                    .id(("standard-close", b))
                    .flex_none()
                    .px_1()
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .hover(|el| el.text_color(pal.text))
                    .child("✕")
                    .tooltip(crate::widgets::note("Close", ""))
                    .on_click(on_page(Page::close_visit)),
            )
        })
}

impl Page {
    /// Drags the tree's edge: wider to the right.
    fn drag_edge(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((start, width)) = self.resize else {
            return;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        let width = (width + (e.position.x - start).as_f32()).clamp(TREE_MIN, TREE_MAX);
        crate::saved_view::set_width("tree", width, cx);
        cx.notify();
    }

    /// Ends a drag of the tree's edge, and keeps the width it left.
    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.resize.take().is_some() {
            let server = self.model.read(cx).server.clone();
            crate::saved_view::save_width(&server, "tree", cx);
            cx.notify();
        }
    }

    /// The tree, on the left.
    fn tree(&self, pal: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let m = self.model.read(cx);
        let order = self.order;
        let reviewed = m.reviewed_set();
        let entries = logic::tree(&self.files, order, &self.folded_dirs);
        let lit = self.current.clone();
        let rows = entries.into_iter().enumerate().map(|(i, e)| {
            let row = div()
                .id(("standard-tree-row", i))
                .flex()
                .items_center()
                .gap_1()
                .pr_2()
                .py(px(3.0))
                .rounded(px(4.0))
                .text_size(px(13.0))
                .cursor_pointer()
                .hover(|el| el.bg(pal.surface_2));
            match e {
                Entry::Folder {
                    path,
                    name,
                    depth,
                    folded,
                } => {
                    row.pl(px(8.0 + depth as f32 * 14.0))
                        .text_color(pal.muted)
                        .child(div().flex_none().w(px(12.0)).child(if folded {
                            "▸"
                        } else {
                            "▾"
                        }))
                        .child(div().truncate().child(format!("{name}/")))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_dir(&path, cx)))
                }
                Entry::File {
                    path,
                    name,
                    folder,
                    depth,
                } => {
                    let file = m.file(&path);
                    let (added, removed) = file.map_or((0, 0), |f| (f.additions, f.deletions));
                    let mark = file.map_or("", |f| mark(f));
                    let threads = self.threads.get(&path).copied().unwrap_or(0);
                    let done = reviewed.contains(&path);
                    let on = lit.as_deref() == Some(path.as_str());
                    row.pl(px(8.0 + depth as f32 * 14.0 + 12.0))
                        .when(on, |el| el.bg(pal.accent.opacity(0.14)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(if done { pal.muted } else { pal.text })
                                        .child(name),
                                )
                                .children(folder.map(|f| {
                                    div()
                                        .truncate()
                                        .text_size(px(11.0))
                                        .text_color(pal.muted)
                                        .child(f)
                                })),
                        )
                        .when(done, |el| {
                            el.child(div().flex_none().text_color(pal.added).child("✓"))
                        })
                        .children(threads_mark(threads, pal))
                        .when(!mark.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.0))
                                    .text_color(pal.muted)
                                    .child(mark),
                            )
                        })
                        .when(added > 0, |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.0))
                                    .text_color(pal.added)
                                    .child(format!("+{added}")),
                            )
                        })
                        .when(removed > 0, |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.0))
                                    .text_color(pal.removed)
                                    .child(format!("−{removed}")),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| this.go_to_file(&path, cx)))
                }
            }
        });
        let count = self.files.len();
        let (added, removed) = self
            .files
            .iter()
            .filter_map(|p| m.file(p))
            .fold((0, 0), |(a, r), f| (a + f.additions, r + f.deletions));
        let width = tree_width(cx);
        let dragging = self.resize.is_some();
        let all_folded = self.all_folded(cx);
        let edge = div()
            .id("standard-tree-edge")
            .absolute()
            .right(px(-3.0))
            .top_0()
            .bottom_0()
            .w(px(6.0))
            .cursor_col_resize()
            .hover(|el| el.bg(pal.accent.opacity(0.6)))
            .when(dragging, |el| el.bg(pal.accent.opacity(0.6)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    // A double-click puts it back to its first width.
                    if e.click_count == 2 {
                        this.resize = None;
                        let server = this.model.read(cx).server.clone();
                        crate::saved_view::reset_width(&server, "tree", cx);
                    } else {
                        this.resize = Some((e.position.x, width));
                    }
                    cx.notify();
                }),
            )
            .tooltip(crate::widgets::note(
                "Drag to resize. Double-click to reset.",
                "",
            ));
        div()
            .id("standard-tree")
            .relative()
            .flex_none()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .bg(pal.surface)
            .border_r_1()
            .border_color(pal.border)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.muted)
                    .child("Files")
                    .child(
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .child(count.to_string()),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(pal.added)
                            .child(format!("+{added}")),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(pal.removed)
                            .child(format!("−{removed}")),
                    )
                    .when(count > 0, |el| {
                        el.child(spot(
                            div()
                                .id("standard-fold-all")
                                .flex_none()
                                .font_weight(FontWeight::NORMAL)
                                .cursor_pointer()
                                .hover(|el| el.text_color(pal.text))
                                .child(crate::widgets::steady(
                                    if all_folded { "Open all" } else { "Fold all" },
                                    &["Open all", "Fold all"],
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fold_all(!all_folded, cx)
                                })),
                            "standard-fold-all",
                        ))
                    }),
            )
            .child(
                div()
                    .id("standard-tree-rows")
                    .flex_1()
                    .min_h_0()
                    .px_1()
                    .pb_2()
                    .overflow_y_scroll()
                    .track_scroll(&self.tree_scroll)
                    .children(rows),
            )
            .child(edge)
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        keep_row(&self.scroll, &mut self.row_h);
        self.sync_split(cx);
        self.relayout(true, cx);
        if self.make_panels(cx) {
            self.relayout(true, cx);
        }
        self.find_again(cx);
        self.threads = self.model.read(cx).open_threads();
        self.tell_current(cx);
        self.glide.frame(&self.scroll, window);
        let heads = Rc::new(self.heads(cx));
        let panels: Rc<Vec<Option<Entity<DiffPanel>>>> =
            Rc::new(self.blocks.iter().map(|b| b.panel.clone()).collect());
        let layout = self.layout.clone();
        let handle = self.scroll.clone();
        let (page, model) = (cx.entity().downgrade(), self.model.clone());
        let widest = self
            .blocks
            .iter()
            .filter_map(|b| b.panel.as_ref()?.read(cx).widest())
            .max_by(|(_, a), (_, b)| a.as_f32().total_cmp(&b.as_f32()))
            .map(|(ix, _)| ix);
        let list_heads = heads.clone();
        let list_mono = mono.clone();
        // Room under the last file, so it can come to the top too.
        let height = self
            .scroll
            .0
            .borrow()
            .base_handle
            .bounds()
            .size
            .height
            .as_f32();
        // Folded, it is only a header and the room after it.
        let tail = ((height / row_height()).ceil() as usize).saturating_sub(HEAD + logic::GAP);
        let count = layout.total + tail;
        let (picked, split) = (self.model.read(cx).standard.side_by_side, self.split.get());
        let list = uniform_list("standard-rows", count, move |range, window, cx| {
            let first = range.start;
            let base = handle.0.borrow().base_handle.clone();
            let (left, width) = (-base.offset().x, base.bounds().size.width);
            // The width changed what there is room for, like when the
            // window did: once more, after this frame.
            if split != (picked && has_room(width)) {
                let page = page.clone();
                cx.defer(move |cx| {
                    let _ = page.update(cx, |_, cx| cx.notify());
                });
            }
            let mut frames: HashMap<usize, Option<Frame>> = HashMap::new();
            range
                .map(|i| match layout.slot(i) {
                    Some(Slot::Head { file, k: 0 }) => div()
                        .h(px(row_height()))
                        .ml(left)
                        .w(width)
                        .relative()
                        .child(
                            div()
                                .absolute()
                                .top(px(row_height() * 0.5))
                                .left_0()
                                .right_0()
                                .h(px(row_height() * 1.5))
                                .child(spot(
                                    header(
                                        &list_heads[file],
                                        &page,
                                        &model,
                                        list_mono.clone(),
                                        pal,
                                        cx,
                                    ),
                                    format!("standard-head:{file}"),
                                )),
                        )
                        .into_any_element(),
                    Some(Slot::Body { file, row }) => {
                        let held = list_heads[file].held;
                        let frame = frames.entry(file).or_insert_with(|| {
                            panels[file]
                                .as_ref()
                                .filter(|_| !held)
                                .and_then(|p| p.update(cx, |p, cx| p.prepare(window, cx)))
                        });
                        let row = match frame {
                            _ if held => held_row(row, &list_heads[file], &page, pal)
                                .ml(left)
                                .w(width)
                                .into_any_element(),
                            Some(frame) => frame.item(i, left, width, first),
                            None => div()
                                .h(px(row_height()))
                                .ml(left)
                                .w(width)
                                .px_4()
                                .text_size(px(13.0))
                                .text_color(pal.muted)
                                .child("Loading…")
                                .into_any_element(),
                        };
                        // The file's edges, under its header's. They stay
                        // put when the code scrolls sideways.
                        div()
                            .relative()
                            .child(row)
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left(left)
                                    .w(width)
                                    .h_full()
                                    .border_l_1()
                                    .border_r_1()
                                    .border_color(pal.border),
                            )
                            .into_any_element()
                    }
                    // The file's bottom edge, when it isn't folded.
                    Some(Slot::Gap { file }) if layout.counts[file] > 0 => div()
                        .h(px(row_height()))
                        .child(
                            div()
                                .ml(left)
                                .w(width)
                                .h(px(ROUND))
                                .border_l_1()
                                .border_r_1()
                                .border_b_1()
                                .border_color(pal.border)
                                .rounded_b(px(ROUND)),
                        )
                        .into_any_element(),
                    _ => div().h(px(row_height())).into_any_element(),
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .with_width_from_item(widest)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .size_full();

        // The header of the file at the top stays while you read it.
        let top = self.top_slot();
        let sticky = self.layout.sticky(top).map(|f| {
            div()
                .absolute()
                .top_0()
                .left(px(INSET))
                .right(px(INSET))
                .h(px(row_height() * 1.5))
                .bg(pal.bg)
                .child(header(
                    &heads[f],
                    &page_of(cx),
                    &self.model,
                    mono.clone(),
                    pal,
                    cx,
                ))
        });
        let back = (!self.trail.is_empty()).then(|| {
            spot(
                div()
                    .id("standard-back")
                    .absolute()
                    .bottom(px(16.0))
                    .right(px(24.0))
                    .px_3()
                    .py_1()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(pal.border)
                    .bg(pal.surface)
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .hover(|el| el.bg(pal.surface_2))
                    .child("← Back")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.back(cx);
                    })),
                "back",
            )
        });
        let panels: Vec<Entity<DiffPanel>> = self.panels().cloned().collect();
        let pickers: Vec<AnyElement> = panels
            .iter()
            .map(|p| p.update(cx, |p, cx| p.picker(cx).into_any_element()))
            .collect();
        let open: Vec<&Entity<DiffPanel>> =
            panels.iter().filter(|p| p.read(cx).uses_open()).collect();
        let menus: Vec<AnyElement> = open
            .into_iter()
            .filter_map(|p| {
                let mono = mono.clone();
                p.update(cx, |p, cx| {
                    p.uses_menu(pal, mono, cx).map(|m| m.into_any_element())
                })
            })
            .collect();
        let find = self.find_bar(pal, cx);
        let body = div()
            .id("standard-body")
            .flex_1()
            .min_h_0()
            .relative()
            .on_scroll(cx.listener(|this, _, _, cx| {
                for p in this.panels().cloned().collect::<Vec<_>>() {
                    p.update(cx, |p, cx| p.close_uses(cx));
                }
            }))
            .children(pickers)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(INSET))
                    .right(px(INSET))
                    .child(list),
            )
            .child(Scrollbar::vertical(&self.scroll))
            .children(sticky)
            .children(back);
        let empty = self.files.is_empty().then(|| {
            div()
                .p_4()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child("No changed files")
        });
        div()
            .size_full()
            .flex()
            .bg(pal.bg)
            .text_color(pal.text)
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                this.drag_edge(e, cx);
                let on = e.modifiers.secondary(cx);
                for p in this.panels().cloned().collect::<Vec<_>>() {
                    p.update(cx, |p, cx| p.set_following(on, cx));
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .child(self.tree(pal, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .children(find)
                    .children(empty)
                    .child(body),
            )
            .children(menus)
    }
}

fn page_of(cx: &Context<Page>) -> WeakEntity<Page> {
    cx.entity().downgrade()
}

/// The page's keys, on the tab's root, while it shows: scrolling, and
/// the keys that act on the file at the top.
pub fn keys<E: InteractiveElement>(el: E, page: &Entity<Page>, cx: &App) -> E {
    let pilot = |p: &Page| p.pilot();
    let open_uses = page
        .read(cx)
        .panels()
        .find(|p| p.read(cx).uses_open())
        .cloned();
    let el = match &open_uses {
        Some(p) => DiffPanel::uses_keys(el, p),
        None => el,
    };
    let held = page.clone();
    let finder = page.clone();
    el.on_action(keys::on(page, |p, _: &ScrollDown, _, cx| {
        p.glide_by(STEP, cx)
    }))
    .on_action(keys::on(page, |p, _: &ScrollUp, _, cx| {
        p.glide_by(-STEP, cx)
    }))
    .on_action(keys::on(page, |p, _: &PageDown, _, cx| {
        p.glide_by(page_height(&p.scroll), cx)
    }))
    .on_action(keys::on(page, |p, _: &PageUp, _, cx| {
        p.glide_by(-page_height(&p.scroll), cx)
    }))
    .on_action(keys::on(page, |p, _: &Top, _, cx| {
        let base = p.scroll.0.borrow().base_handle.clone();
        base.set_offset(point(base.offset().x, px(0.0)));
        cx.notify();
    }))
    .on_action(keys::on(page, |p, _: &Bottom, _, cx| {
        let base = p.scroll.0.borrow().base_handle.clone();
        base.set_offset(point(base.offset().x, -base.max_offset().y));
        cx.notify();
    }))
    .on_action(keys::on(page, move |p, _: &WholeFile, _, cx| {
        if let Some(pl) = pilot(p) {
            pl.update(cx, |pl, cx| pl.toggle_whole(cx));
        }
    }))
    .on_action(keys::on(page, move |p, _: &OpenInEditor, _, cx| {
        if let Some(pl) = pilot(p) {
            pl.update(cx, |pl, cx| pl.open_in_editor(None, cx));
        }
    }))
    .on_action(move |_: &FindInFile, window, cx| {
        if finder.read(cx).model.read(cx).dialog.is_some() {
            return;
        }
        finder.update(cx, |p, cx| p.open_find(window, cx));
    })
    .on_action(|_: &ArrowNextFile, window, cx| window.dispatch_action(Box::new(NextFile), cx))
    .on_action(|_: &ArrowPreviousFile, window, cx| {
        window.dispatch_action(Box::new(PreviousFile), cx)
    })
    // Holding Ctrl (⌘ on a Mac) underlines the names it can follow.
    .on_modifiers_changed(move |e, _, cx| {
        let on = e.modifiers.secondary(cx);
        let panels: Vec<_> = held.read(cx).panels().cloned().collect();
        for p in panels {
            p.update(cx, |p, cx| p.set_following(on, cx));
        }
    })
}

#[cfg(all(test, feature = "shot"))]
mod tests;
