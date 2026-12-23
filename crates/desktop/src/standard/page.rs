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

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::logic::{self, Entry, HEAD, Layout, Slot};
use super::{Go, Router};
use crate::diff::{DiffPanel, Embed, Frame, ROW};
use crate::keys::{
    self, ArrowNextFile, ArrowPreviousFile, Bottom, FindInFile, NextFile, OpenInEditor, PageDown,
    PageUp, PreviousFile, ScrollDown, ScrollUp, Top, WholeFile,
};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;

/// How far J, K and the arrows scroll, in pixels.
const STEP: f32 = 60.0;
/// The tree's width before it was dragged, and how narrow and wide it
/// can be. Kept in the saved view as `tree`.
const TREE_W: f32 = 260.0;
const TREE_MIN: f32 = 160.0;
const TREE_MAX: f32 = 640.0;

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
            _observe: None,
        }
    }
}

/// What a file's header shows, worked out once a frame.
#[derive(Clone)]
struct Head {
    block: usize,
    path: String,
    status: &'static str,
    added: u32,
    removed: u32,
    reviewed: bool,
    can_review: bool,
    folded: bool,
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
    /// Where **← Back** goes: the list's offset before each jump.
    trail: Vec<Pixels>,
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
            trail: Vec::new(),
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
        let walk = m.walk();
        self.order = crate::saved_view::file_order(cx);
        let files = logic::page_order(&walk, self.order, &walk);
        if files != self.files {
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
    /// stay.
    fn rebuild(&mut self, files: Vec<String>, cx: &mut Context<Self>) {
        let mut old: HashMap<String, Block> = self
            .blocks
            .drain(..)
            .filter(|b| !b.visit)
            .map(|b| (b.path.clone(), b))
            .collect();
        self.blocks = files
            .iter()
            .map(|p| old.remove(p).unwrap_or_else(|| Block::new(p.clone())))
            .collect();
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
        logic::starts_folded(changed, m.reviewed_set().contains(&b.path))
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
                    None => crate::diff::data::rows(&file).len().max(1),
                };
            }
        }
        let counts: Vec<usize> = self
            .blocks
            .iter()
            .map(|b| {
                if self.folded(b, cx) {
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
        let top = (scrolled / ROW).floor().max(0.0) as usize;
        let into = scrolled - top as f32 * ROW;
        let kept = layout.kept_slot(&self.layout, top);
        self.layout = layout;
        for (i, b) in self.blocks.iter().enumerate() {
            b.start.set(self.layout.body_start(i));
        }
        if keep && let Some(slot) = kept.filter(|&s| s != top) {
            let y = -(px(slot as f32 * ROW) + px(into));
            base.set_offset(point(base.offset().x, y));
        }
        true
    }

    /// Makes the panels of the files near the view.
    fn make_panels(&mut self, cx: &mut Context<Self>) -> bool {
        let base = self.scroll.0.borrow().base_handle.clone();
        let height = base.bounds().size.height.as_f32();
        let height = if height > 0.0 { height } else { 1200.0 };
        let scrolled = -base.offset().y.as_f32();
        let from = ((scrolled - height) / ROW).max(0.0) as usize;
        let to = ((scrolled + height * 2.0) / ROW) as usize;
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

    /// The slot at the top of the list.
    fn top_slot(&self) -> usize {
        let base = self.scroll.0.borrow().base_handle.clone();
        let scrolled = -base.offset().y.as_f32();
        ((scrolled + ROW / 2.0) / ROW).floor().max(0.0) as usize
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
        self.current = Some(path.to_string());
        let path = path.to_string();
        self.model.update(cx, |m, cx| m.select(Some(path), cx));
        self.relayout(false, cx);
        self.scroll_to_block(b);
        cx.notify();
    }

    /// Goes where a file asked, with a way back.
    fn go(&mut self, go: Go, cx: &mut Context<Self>) {
        let offset = self.scroll.0.borrow().base_handle.offset().y;
        self.trail.push(offset);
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

    /// **← Back**: where the last jump left. False when there is none.
    pub fn back(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(y) = self.trail.pop() else {
            return false;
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
                        _ if b.visit => "Outside the change",
                        Some(f) if f.status == "added" => "New",
                        Some(f) if f.status == "deleted" => "Deleted",
                        Some(f) if f.renamed_from().is_some() => "Renamed",
                        _ => "",
                    },
                    added: file.map_or(0, |f| f.additions),
                    removed: file.map_or(0, |f| f.deletions),
                    reviewed: reviewed.contains(&b.path),
                    can_review: !b.visit && m.can_review(&b.path),
                    folded: self.folded(b, cx),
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
                .child(if head.reviewed {
                    "✓ Reviewed"
                } else {
                    "Reviewed"
                })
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
        .rounded_t(px(6.0))
        .when(head.folded, |el| el.rounded_b(px(6.0)))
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
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(head.status),
            )
        })
        .when(!head.visit, |el| {
            el.child(
                div()
                    .flex()
                    .flex_none()
                    .gap_1()
                    .text_size(px(12.0))
                    .child(
                        div()
                            .text_color(pal.added)
                            .child(format!("+{}", head.added)),
                    )
                    .child(
                        div()
                            .text_color(pal.removed)
                            .child(format!("−{}", head.removed)),
                    ),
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
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .text_color(pal.added)
                                .child(format!("+{added}")),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.0))
                                .text_color(pal.removed)
                                .child(format!("−{removed}")),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.go_to_file(&path, cx)))
                }
            }
        });
        let count = self.files.len();
        let width = tree_width(cx);
        let dragging = self.resize.is_some();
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
                    ),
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
        self.relayout(true, cx);
        if self.make_panels(cx) {
            self.relayout(true, cx);
        }
        self.tell_current(cx);
        let pilot = self.pilot();
        if let Some(p) = &pilot {
            p.update(cx, |p, _| p.glide_frame(window));
        }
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
            .max_by_key(|(_, columns)| *columns)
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
        let tail = ((height / ROW) as usize).saturating_sub(HEAD + 2);
        let count = layout.total + tail;
        let list = uniform_list("standard-rows", count, move |range, window, cx| {
            let first = range.start;
            let base = handle.0.borrow().base_handle.clone();
            let (left, width) = (-base.offset().x, base.bounds().size.width);
            let mut frames: HashMap<usize, Option<Frame>> = HashMap::new();
            range
                .map(|i| match layout.slot(i) {
                    Some(Slot::Head { file, k: 0 }) => div()
                        .h(px(ROW))
                        .ml(left)
                        .w(width)
                        .relative()
                        .child(
                            div()
                                .absolute()
                                .top(px(ROW * 0.5))
                                .left(px(12.0))
                                .right(px(12.0))
                                .h(px(ROW * 1.5))
                                .child(header(
                                    &list_heads[file],
                                    &page,
                                    &model,
                                    list_mono.clone(),
                                    pal,
                                    cx,
                                )),
                        )
                        .into_any_element(),
                    Some(Slot::Body { file, .. }) => {
                        let frame = frames.entry(file).or_insert_with(|| {
                            panels[file]
                                .as_ref()
                                .and_then(|p| p.update(cx, |p, cx| p.prepare(window, cx)))
                        });
                        match frame {
                            Some(frame) => frame.item(i, left, width, first),
                            None => div()
                                .h(px(ROW))
                                .ml(left)
                                .w(width)
                                .px_4()
                                .text_size(px(13.0))
                                .text_color(pal.muted)
                                .child("Loading…")
                                .into_any_element(),
                        }
                    }
                    _ => div().h(px(ROW)).into_any_element(),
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
                .left(px(12.0))
                .right(px(12.0))
                .h(px(ROW * 1.5))
                .bg(pal.surface)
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
        let find = pilot.and_then(|p| p.update(cx, |p, cx| p.find_bar(pal, cx)));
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
            .child(list)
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
    el.on_action(keys::on(page, move |p, _: &ScrollDown, _, cx| {
        if let Some(pl) = pilot(p) {
            pl.update(cx, |pl, cx| pl.glide_by(STEP, cx));
        }
    }))
    .on_action(keys::on(page, move |p, _: &ScrollUp, _, cx| {
        if let Some(pl) = pilot(p) {
            pl.update(cx, |pl, cx| pl.glide_by(-STEP, cx));
        }
    }))
    .on_action(keys::on(page, move |p, _: &PageDown, _, cx| {
        if let Some(pl) = pilot(p) {
            pl.update(cx, |pl, cx| pl.glide_by(pl.page(), cx));
        }
    }))
    .on_action(keys::on(page, move |p, _: &PageUp, _, cx| {
        if let Some(pl) = pilot(p) {
            pl.update(cx, |pl, cx| pl.glide_by(-pl.page(), cx));
        }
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
        let Some(pl) = finder.read(cx).pilot() else {
            return;
        };
        if finder.read(cx).model.read(cx).dialog.is_some() {
            return;
        }
        pl.update(cx, |pl, cx| pl.open_find(window, cx));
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
