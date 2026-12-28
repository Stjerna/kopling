//! The diff panel: the selected file's diff, in the tab's side slot. A
//! view of the tab's [`Model`]: it shows the file the model has selected,
//! and closes when none is.
//!
//! Above the diff, in the same list, are its sections: changed symbols,
//! and the files it links to (`sections.rs`). Every row is as tall as
//! the next, so a big file draws only the rows on screen.

mod comments;
pub mod data;
mod draw;
mod expand;
pub(crate) mod find;
mod header;
mod line_menu;
pub mod links;
mod loading;
pub mod notes;
pub mod outside;
pub(crate) mod scrolling;
pub mod sections;
mod select;
mod selecting;
mod split;
#[cfg(all(test, feature = "shot"))]
mod tests;
pub mod uses;
mod uses_menu;
mod visit;
mod words;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
pub(crate) use crate::code::{row_height, size as code_size};
use crate::comments::rows as comments_rows;
use crate::graph::{DiffRange, Edge, Graph};
use crate::keys::{
    self, ArrowNextFile, ArrowPreviousFile, Bottom, FindFile, FindInFile, NextFile, OpenInEditor,
    PageDown, PageUp, PreviousFile, ScrollDown, ScrollUp, Top, WholeFile,
};
use crate::repo::model::Model;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::spot;
use data::{FileNode, Row, Side};
use links::{Broken, Definition, Definitions, Jump, file_name};
use outside::{Excerpts, Outside};
use sections::Sections;

/// How far J, K and the arrows scroll, in pixels.
const STEP: f32 = 60.0;
/// Room for the `+` or `−` between the line numbers and the code.
const SIGN_WIDTH: f32 = 22.0;
/// The sections' room on each side.
const SIDE_ROOM: f32 = 32.0;

/// The rows under the sections, and what the panel needs to know of all
/// of them, worked out once: a big file has thousands, and it draws 60
/// times a second.
struct Body {
    /// The rows with the line comments in.
    rows: Rc<Vec<Row>>,
    /// The rows of the diff or the file alone.
    base: Rc<Vec<Row>>,
    /// What the comment rows draw.
    shown: Option<Rc<comments::Shown>>,
    /// The row with the widest text, to know how far it scrolls sideways.
    widest: Option<usize>,
    /// How many digits the biggest line number has.
    digits: usize,
    /// Said in place of the rows, like "Loading…".
    note: Option<SharedString>,
}

impl Body {
    fn of(rows: Vec<Row>) -> Body {
        let rows = Rc::new(rows);
        Body {
            widest: data::widest(&rows),
            digits: digits(&rows),
            base: rows.clone(),
            rows,
            shown: None,
            note: None,
        }
    }

    /// Shows `rows`, the base rows with comments in.
    fn set_rows(&mut self, rows: Rc<Vec<Row>>, shown: Option<comments::Shown>) {
        if !Rc::ptr_eq(&rows, &self.rows) {
            self.widest = if Rc::ptr_eq(&rows, &self.base) {
                data::widest(&rows)
            } else {
                // The widest is a code row: where it is now.
                self.widest.and_then(|w| {
                    let wide = &self.rows.get(w)?;
                    rows.iter()
                        .position(|r| std::ptr::eq(r, *wide) || r == *wide)
                })
            };
            self.rows = rows;
        }
        self.shown = shown.map(Rc::new);
    }

    /// The part a comment row shows.
    fn shown_part(&self, i: usize) -> Option<comments_rows::Part> {
        Some(self.shown.as_ref()?.part(i))
    }

    fn note(note: impl Into<SharedString>) -> Body {
        Body {
            rows: Rc::default(),
            base: Rc::default(),
            shown: None,
            widest: None,
            digits: 1,
            note: Some(note.into()),
        }
    }
}

/// A line to keep in view when the rows change: its number in the new
/// file, or in the old one for a removed line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Anchor {
    new_no: Option<u32>,
    old_no: Option<u32>,
}

/// What links the open file to others, from the graph.
#[derive(Default)]
struct Links {
    /// The graph they came from, to know when to work them out again.
    graph: Option<Arc<Graph>>,
    outgoing: Vec<Edge>,
    incoming: Vec<Edge>,
    heads: HashMap<String, Broken>,
    defs: Rc<Definitions>,
    /// The names the file defines, by line: ⌘+click lists their uses.
    defined: Rc<HashMap<u32, Vec<String>>>,
}

/// Set when the panel is one file of the Standard view's page: it shows
/// that file, not the selected one, and draws its rows in the page's
/// list, from slot `start` on. It scrolls the page's list.
pub struct Embed {
    pub path: String,
    /// The slot of its first row in the page's list. The page moves it
    /// as the files above change.
    pub start: Rc<Cell<usize>>,
    /// The page shows files side by side, and has the room for it.
    pub split: Rc<Cell<bool>>,
}

/// How many lines `file`'s diff takes on the page, before its panel is
/// made.
pub fn estimate(file: &FileNode, split: bool) -> usize {
    let rows = data::rows(file);
    match split && two_sided(file) {
        true => split::Lines::split(&rows).len(),
        false => rows.len(),
    }
}

/// Whether `file` has an old and a new side: not when it is new or
/// deleted, where one half would be empty.
fn two_sided(file: &FileNode) -> bool {
    file.old_path.is_some()
        && file.new_path.is_some()
        && !matches!(file.status.as_str(), "added" | "deleted")
}

/// Rows, and the lines they show on.
type LinesOf = (Rc<Vec<Row>>, Rc<split::Lines>);

/// Where the halves are, side by side, from the list's left.
#[derive(Clone, Copy)]
struct Halves {
    /// The blame column, left of both.
    blame: Pixels,
    /// How wide each half is.
    width: Pixels,
    /// How far its code is from a half's left: the number and the sign.
    code: Pixels,
    /// How much wider than its room the widest code is: how far both
    /// halves scroll sideways.
    over: Pixels,
}

/// One frame of the panel's rows, worked out once a frame: the page
/// draws them in its own list.
pub struct Frame {
    look: draw::Look,
    rows: Rc<Vec<Row>>,
    lines: Rc<split::Lines>,
    halves: Option<Halves>,
    note: Option<SharedString>,
    above: usize,
}

impl Frame {
    /// How many items it draws: its lines, or its note.
    pub fn count(&self) -> usize {
        self.lines.len() + usize::from(self.note.is_some())
    }

    /// The row at `ix` in the list. `left` is how far the list scrolled
    /// sideways, `width` its width, and `first` the first item it draws.
    pub fn item(&self, ix: usize, left: Pixels, width: Pixels, first: usize) -> AnyElement {
        match &self.note {
            Some(note) if ix == self.above => div()
                .h(px(row_height()))
                .ml(left)
                .w(width)
                .px_4()
                .text_size(px(13.0))
                .text_color(self.look.pal.muted)
                .child(note.clone())
                .into_any_element(),
            _ => {
                let at = draw::At {
                    ix,
                    left,
                    width,
                    first,
                };
                draw::item(at, &self.rows, &self.lines, self.halves, &self.look)
            }
        }
    }
}

pub struct DiffPanel {
    model: Entity<Model>,
    /// Set on the Standard view's page.
    embed: Option<Embed>,
    server: Server,
    /// The open file's repo, as the tab opened it.
    repo: String,
    /// That repo's key in front of canvas paths: empty with one repo.
    key: String,
    /// Which changes the file is part of. The whole file is read as it is
    /// at their end.
    range: DiffRange,
    /// The file it shows. `None` when it's closed.
    file: Option<Arc<FileNode>>,
    /// Findings show under their lines, as the model says.
    findings: bool,
    /// Imports and Exports list links where no name used changed, as
    /// the model says.
    unchanged_links: bool,
    /// Show every line of the file, not only its diff. Stays on from
    /// file to file.
    whole: bool,
    /// The whole file shows for a jump to lines outside the diff, until
    /// another file shows.
    peek: bool,
    blame: loading::BlameColumn,
    body: Body,
    /// The lines the rows show on, and the rows they came from.
    lines: std::cell::RefCell<Option<LinesOf>>,
    /// A digit's width in the code font, as last drawn.
    digit_w: Pixels,
    /// How tall the rows were when it last drew: the code size in
    /// Settings changes it.
    row_h: f32,
    links: Links,
    sections: Rc<Sections>,
    /// How many characters fit on a section's row, the last it drew.
    columns: usize,
    /// Symbols whose outside uses are open.
    open: Rc<HashSet<usize>>,
    /// What the summary flags in the open file.
    flags: Vec<crate::summary::data::Flag>,
    notes: loading::Notes,
    scroll: UniformListScrollHandle,
    /// A key's scroll on its way. The Standard view's page has its own.
    glide: scrolling::ListGlide,
    /// Loads the whole file. A newer one takes its place.
    loading: Option<Task<()>>,
    around: loading::Around,
    /// The quiet hunk under the mouse.
    lit_hunk: Option<usize>,
    jumps: visit::Jumps,
    flash: scrolling::Flash,
    /// Ctrl is held: names that can be followed are underlined.
    following: bool,
    /// The open file's line comments, and what is being written.
    comments: comments::LineComments,
    /// Reviewed, Prev and Next, over the code.
    reading: Entity<crate::reading::bar::ReadingBar>,
    outside: visit::OutsideFile,
    /// Asks the language server where the types the file mentions are
    /// defined, for ⌘+click. A newer one takes its place.
    asking: Option<Task<()>>,
    /// The code you selected, and the rows it is in.
    picked: Picked,
    /// The list of a name's uses, open after ⌘+click on its definition.
    uses: Option<uses_menu::UsesMenu>,
    /// The name a right press was on, for the line's menu.
    pressed_name: Option<line_menu::PressedName>,
    /// Find in the file, on ⌘F, while it shows.
    find: Option<find::FindBar>,
    /// The marks of the page's own find bar, in the Standard view.
    lit: Option<Rc<find::Lit>>,
    _model: Subscription,
}

/// The code selection: see `select`. It goes when the rows change.
struct Picked {
    selection: Option<select::Selection>,
    /// The rows it was made on.
    rows: Rc<Vec<Row>>,
    /// What a click elsewhere cleared, for a Shift+click to grow.
    cleared: Option<select::Selection>,
    /// The mouse is down, and moves its end.
    dragging: bool,
    /// Where the mouse is, while it drags.
    mouse: Point<Pixels>,
    /// How far the code is from the row's left: the line numbers and
    /// the sign. And its font.
    code_left: Pixels,
    /// The two halves, as last drawn side by side.
    halves: Option<Halves>,
    mono: SharedString,
    /// Takes part in the window's selection: Ctrl+C copies the code,
    /// and a click elsewhere or Esc clears it.
    handle: TextSelectionHandle,
    _scrolling: Option<Task<()>>,
}

impl DiffPanel {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&model, |this, _, cx| this.sync(cx));
        let m = model.read(cx);
        let (server, repo) = (m.server.clone(), m.repo().path.clone());
        let reading = cx.new(|cx| crate::reading::bar::ReadingBar::new(model.clone(), cx));
        let handle = TextSelectionHandle::new("", cx);
        let me = cx.entity().downgrade();
        handle.copy_with(
            move |cx| {
                me.upgrade()
                    .map(|p| p.read(cx).selected_code())
                    .unwrap_or_default()
            },
            cx,
        );
        let me = cx.entity().downgrade();
        handle.clear_with(
            move |cx| {
                let _ = me.update(cx, |p, cx| p.unpick(cx));
            },
            cx,
        );
        DiffPanel {
            model,
            embed: None,
            server,
            repo,
            key: String::new(),
            range: DiffRange::default(),
            file: None,
            whole: false,
            peek: false,
            blame: Default::default(),
            body: Body::note(""),
            lines: Default::default(),
            digit_w: px(code_size() * 0.6),
            row_h: row_height(),
            links: Links::default(),
            sections: Rc::default(),
            columns: 60,
            open: Rc::default(),
            flags: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            glide: Default::default(),
            loading: None,
            around: Default::default(),
            lit_hunk: None,
            jumps: Default::default(),
            flash: Default::default(),
            following: false,
            comments: Default::default(),
            reading,
            outside: Default::default(),
            asking: None,
            findings: false,
            notes: Default::default(),
            unchanged_links: false,
            picked: Picked {
                selection: None,
                rows: Rc::default(),
                cleared: None,
                dragging: false,
                mouse: Point::default(),
                halves: None,
                code_left: px(0.0),
                mono: SharedString::default(),
                handle,
                _scrolling: None,
            },
            uses: None,
            pressed_name: None,
            find: None,
            lit: None,
            _model: observe,
        }
    }

    /// A panel for one file of the Standard view's page, which scrolls
    /// the page's list, `scroll`.
    pub fn embedded(
        model: Entity<Model>,
        embed: Embed,
        scroll: UniformListScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::new(model, cx);
        panel.embed = Some(embed);
        panel.scroll = scroll;
        panel.sync(cx);
        panel
    }

    /// Whether it is a file of the Standard view's page.
    pub fn is_embedded(&self) -> bool {
        self.embed.is_some()
    }

    /// Whether the list of a name's uses is open.
    pub fn uses_open(&self) -> bool {
        self.uses.is_some()
    }

    /// Whether the Blame button is on.
    pub fn blame_on(&self) -> bool {
        self.blame.on
    }

    /// Whether the steps' notes show, for the Notes button.
    pub fn notes_on(&self) -> bool {
        self.notes.on
    }

    /// The code is selected: it goes when you click elsewhere.
    pub fn has_selection(&self) -> bool {
        self.picked.selection.is_some() || self.picked.dragging
    }

    /// Its rows, as lines of the list: side by side when the page says
    /// so and the file has two sides.
    pub(crate) fn lines(&self) -> Rc<split::Lines> {
        let split = self.embed.as_ref().is_some_and(|e| e.split.get())
            && self.outside.file.is_none()
            && self.file.as_deref().is_some_and(two_sided);
        let rows = &self.body.rows;
        if let Some((of, lines)) = &*self.lines.borrow()
            && Rc::ptr_eq(of, rows)
            && lines.is_split() == split
        {
            return lines.clone();
        }
        let lines = Rc::new(match split {
            true => split::Lines::split(rows),
            false => split::Lines::unified(rows),
        });
        *self.lines.borrow_mut() = Some((rows.clone(), lines.clone()));
        lines
    }

    /// How many lines it shows in the page's list.
    pub fn count(&self) -> usize {
        self.lines().len() + usize::from(self.body.note.is_some())
    }

    /// Its widest line, by its index in the page's list, and how wide it
    /// is, about.
    pub fn widest(&self) -> Option<(usize, Pixels)> {
        let w = self.body.widest?;
        let wide = match self.picked.halves {
            Some(h) => h.blame + h.width * 2.0 + h.over,
            None => self.picked.code_left + self.code_width(w),
        };
        Some((self.above() + self.lines().of(w), wide))
    }

    /// How wide the code of row `row` is, about, with the room after it.
    fn code_width(&self, row: usize) -> Pixels {
        let columns = self.body.rows.get(row).map_or(0, Row::columns);
        self.digit_w * columns as f32 + px(SIDE_ROOM)
    }

    /// A new list for a new file. On the page the list is the page's.
    fn fresh_scroll(&mut self) {
        if self.embed.is_none() {
            self.scroll = UniformListScrollHandle::new();
        }
    }

    /// Shows the model's selected file as it is now. It closes when no
    /// changed file is selected, or when the file has left the diff.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        // A file ⌘+click opened stays until Back, or another file is
        // picked: the card it came from stays picked. On the page, until
        // its ✕.
        if self.visiting()
            && (self.embed.is_some()
                || self.jumps.back.as_ref().map(|b| b.path.as_str()) == model.selected.as_deref())
        {
            return;
        }
        // The Standard view shows the files on its page: this panel,
        // the canvas's, stays closed.
        if self.embed.is_none() && model.standard.on {
            if self.is_open() {
                self.close(cx);
            }
            return;
        }
        let selected = match &self.embed {
            Some(e) => Some(e.path.clone()),
            None => model.selected.clone(),
        };
        let file = selected.as_deref().and_then(|p| model.file(p)).cloned();
        // The selected file's repo, its key and its range.
        let at = selected.as_deref().and_then(|p| model.at(p));
        let range = at.as_ref().map(|a| a.range.clone()).unwrap_or_default();
        if let Some(at) = &at {
            self.repo = at.repo.clone();
            self.key = model.repo_at(at.index).key.clone();
        }
        let graph = model.graph.clone();
        let flags = file
            .as_ref()
            .map(|f| model.summary_flags(f.path()).to_vec())
            .unwrap_or_default();
        // A file outside the diff, from the canvas's view.
        let outside = match (&file, &selected, &model.view, &graph) {
            (None, Some(path), Some(view), Some(g)) => Outside::find(view, g, path),
            _ => None,
        };
        let notes = file.as_ref().map_or_else(Vec::new, |f| {
            let picked = model.picked_step().map(|s| s.id.as_str());
            crate::summary::steps::notes_on(model.steps(), picked, f.path(), Some(f.as_ref()))
        });
        let step = model.step_id();
        if let Some(o) = outside {
            self.show_outside(o, range, step, cx);
            return;
        }
        match file {
            Some(file) => {
                // What the summary says of it, when that changed.
                let unchanged = self.model.read(cx).unchanged_links;
                if flags != self.flags || unchanged != self.unchanged_links {
                    self.flags = flags;
                    self.unchanged_links = unchanged;
                    self.lay_out_sections();
                }
                let findings = self.model.read(cx).findings.on;
                if findings != self.findings || notes != self.notes.all {
                    self.findings = findings;
                    self.notes.all = notes;
                    // The same file, with its findings and notes as they are now.
                    self.file = None;
                }
                self.show(file, range, graph, cx);
                // Threads that came or changed, on the same rows.
                if self.read_comments(cx) && self.body.note.is_none() {
                    self.relay_comments(cx);
                }
            }
            None if self.is_open() => self.close(cx),
            None => {}
        }
    }

    /// Its keys, on the tab's root, while it is open. Closed, it leaves
    /// them to others: the arrows pan the canvas.
    pub fn keys<E: InteractiveElement>(el: E, this: &Entity<Self>, cx: &App) -> E {
        // ⌘F finds in the open file. With none open, like in the Diff
        // view, it finds a file.
        let finder = this.clone();
        let el = el.on_action(move |_: &FindInFile, window, cx| {
            let p = finder.read(cx);
            if p.model.read(cx).dialog.is_some() {
                return;
            }
            if p.is_open() {
                finder.update(cx, |p, cx| p.open_find(window, cx));
            } else {
                window.dispatch_action(Box::new(FindFile), cx);
            }
        });
        if !this.read(cx).is_open() {
            return el;
        }
        let held = this.clone();
        let el = Self::uses_keys(el, this);
        el.on_action(keys::on(this, |p, _: &ScrollDown, _, cx| {
            p.glide_by(STEP, cx)
        }))
        .on_action(keys::on(this, |p, _: &ScrollUp, _, cx| {
            p.glide_by(-STEP, cx)
        }))
        // ← and → step through the files while one is open.
        .on_action(|_: &ArrowNextFile, window, cx| window.dispatch_action(Box::new(NextFile), cx))
        .on_action(|_: &ArrowPreviousFile, window, cx| {
            window.dispatch_action(Box::new(PreviousFile), cx)
        })
        .on_action(keys::on(this, |p, _: &PageDown, _, cx| {
            p.glide_by(p.page(), cx)
        }))
        .on_action(keys::on(this, |p, _: &PageUp, _, cx| {
            p.glide_by(-p.page(), cx)
        }))
        .on_action(keys::on(this, |p, _: &Top, _, cx| p.glide_by(f32::MIN, cx)))
        .on_action(keys::on(this, |p, _: &Bottom, _, cx| {
            p.glide_by(f32::MAX, cx)
        }))
        .on_action(keys::on(this, |p, _: &WholeFile, _, cx| p.toggle_whole(cx)))
        .on_action(keys::on(this, |p, _: &OpenInEditor, _, cx| {
            p.open_in_editor(None, cx)
        }))
        // Holding Ctrl (⌘ on a Mac) underlines the names it can follow.
        .on_modifiers_changed(move |e, _, cx| {
            let on = e.modifiers.secondary(cx);
            held.update(cx, |p, cx| p.set_following(on, cx));
        })
    }

    pub fn is_open(&self) -> bool {
        self.file.is_some()
    }

    /// The path of the file it shows.
    pub fn path(&self) -> Option<&str> {
        self.file.as_deref().map(FileNode::path)
    }

    /// `path`, a canvas path, in its repo: what the server reads.
    pub(crate) fn own<'a>(&self, path: &'a str) -> &'a str {
        crate::repos::workspace::own(&self.key, path)
    }

    /// Shows `file`'s diff. The same file again, after an edit, keeps the
    /// line at the top where it is; another file starts at the top, or
    /// where a jump or Back takes it.
    fn show(
        &mut self,
        file: Arc<FileNode>,
        range: DiffRange,
        graph: Option<Arc<Graph>>,
        cx: &mut Context<Self>,
    ) {
        if self.outside.file.take().is_some() {
            // A stand-in was there: nothing of it stays.
            self.file = None;
            self.outside.excerpts = None;
        }
        let same = self.path() == Some(file.path());
        let same_graph = match (&self.links.graph, &graph) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if same && self.file.as_ref() == Some(&file) && self.range == range && same_graph {
            return;
        }
        self.uses = None;
        let anchor = if same {
            self.anchor()
        } else {
            self.peek = false;
            self.around.expand = expand::Expand::default();
            self.open = Rc::default();
            self.flash.rows = None;
            self.fresh_scroll();
            self.reset_comments();
            self.jumps.arrive(file.path())
        };
        self.file = Some(file);
        self.range = range;
        self.links = self.links_of(graph);
        self.ask_types(cx);
        self.lay_out_sections();
        self.read_comments(cx);
        self.refresh(same, anchor, cx);
    }

    /// The line the editor opens the file at: the first changed line,
    /// or an outside file's first use. `None` for a file that isn't on
    /// disk, like a deleted one.
    pub(crate) fn editor_line(&self) -> Option<u32> {
        if let Some(o) = &self.outside.file {
            return Some(o.first_line());
        }
        let file = self.file.as_ref().filter(|f| f.new_path.is_some())?;
        Some(
            file.hunks
                .first()
                .map_or(1, crate::editor::logic::first_changed_line),
        )
    }

    /// Opens the file in the user's editor at `line`, as on **E**.
    pub(crate) fn open_in_editor(&mut self, line: Option<u32>, cx: &mut Context<Self>) {
        let (Some(path), Some(line)) = (self.path(), line.or(self.editor_line())) else {
            return;
        };
        if self.editor_line().is_none() {
            return;
        }
        let path = path.to_string();
        self.model
            .update(cx, |m, cx| m.open_in_editor(path, line, cx));
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.file = None;
        self.find = None;
        self.loading = None;
        self.around = Default::default();
        self.body = Body::note("");
        self.links = Links::default();
        self.sections = Rc::default();
        self.jumps.forget();
        self.flash.rows = None;
        self.outside.file = None;
        self.outside.excerpts = None;
        self.uses = None;
        self.reset_comments();
        cx.notify();
    }
}

/// How many digits the biggest line number has.
fn digits(rows: &[Row]) -> usize {
    let biggest = rows
        .iter()
        .filter_map(|row| match row {
            Row::Code(code) => code.old_no.max(code.new_no),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    biggest.to_string().len()
}

impl DiffPanel {
    /// Works out this frame's rows and how they look. `None` while it
    /// shows no file.
    pub fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Frame> {
        let file = self.file.clone()?;
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let digit = self.digit(window, cx);
        let width = self.scroll.0.borrow().base_handle.bounds().size.width;
        if width > px(0.0) {
            let columns = ((width.as_f32() - SIDE_ROOM) / digit.as_f32()).max(10.0) as usize;
            if columns != self.columns {
                self.columns = columns;
                self.lay_out_sections();
            }
            self.comments_width(width.as_f32(), cx);
        }

        // The rows changed under the selection: it goes.
        if self.picked.selection.is_some() && !Rc::ptr_eq(&self.picked.rows, &self.body.rows) {
            self.picked.selection = None;
            self.picked.cleared = None;
            self.picked.dragging = false;
            self.sync_picked(cx);
        }
        // New rows, like a whole file that loaded: find in them again.
        self.find_again();
        let numbers = if self.outside.file.is_some() {
            1.0
        } else {
            2.0
        };
        let number = digit * self.body.digits.max(2) as f32 + px(16.0);
        let blame = self.blame_shown();
        let blame_w = if blame.is_some() {
            px(draw::BLAME_WIDTH)
        } else {
            px(0.0)
        };
        self.digit_w = digit;
        let lines = self.lines();
        let halves = lines.is_split().then(|| {
            let half = ((width - blame_w) / 2.0).max(px(0.0));
            let code = number + px(SIGN_WIDTH);
            let widest = self.body.widest.map_or(px(0.0), |w| self.code_width(w));
            Halves {
                blame: blame_w,
                width: half,
                code,
                over: (widest - (half - code)).max(px(0.0)),
            }
        });
        self.picked.halves = halves;
        self.picked.code_left = blame_w + number * numbers + px(SIGN_WIDTH);
        self.picked.mono = mono.clone();
        let above = self.above();
        let look = draw::Look {
            pal,
            mono,
            font: cx.theme().font_family.clone(),
            number,
            file: file.clone(),
            sections: self.sections.clone(),
            above,
            defs: self.links.defs.clone(),
            defined: self.links.defined.clone(),
            side: Side::of(&file),
            following: self.following,
            whole: self.shows_whole(),
            has_whole: self.has_whole(),
            blame_on: self.blame.on,
            blame,
            flash: self.flash.rows.clone(),
            open: self.open.clone(),
            panel: cx.entity().downgrade(),
            model: self.model.clone(),
            comments: self.body.shown.clone(),
            excerpts: self
                .outside
                .file
                .as_ref()
                .map(|_| self.outside.excerpts.clone().unwrap_or_default()),
            lit_hunk: self.lit_hunk,
            notes: self.notes.shown.clone(),
            has_notes: self.has_notes(),
            notes_on: self.notes.on,
            selection: self.picked.selection,
            selection_bg: cx.theme().selection,
            found: self
                .find
                .as_ref()
                .map(|f| f.lit.clone())
                .or_else(|| self.lit.clone()),
        };
        Some(Frame {
            look,
            rows: self.body.rows.clone(),
            lines,
            halves,
            note: self.body.note.clone(),
            above,
        })
    }

    /// A digit's width in the code font: for the number columns, and to
    /// know how many names fit on a section's row.
    fn digit(&self, window: &mut Window, cx: &App) -> Pixels {
        let font = Font {
            family: cx.theme().mono_font_family.clone(),
            ..window.text_style().font()
        };
        let text = window.text_system();
        text.ch_advance(text.resolve_font(&font), px(code_size()))
            .unwrap_or(px(code_size() * 0.6))
    }
}

impl Render for DiffPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.surface)
            .text_color(pal.text);
        let Some(file) = self.file.clone() else {
            self.glide.stop();
            return root;
        };
        scrolling::keep_row(&self.scroll, &mut self.row_h);
        self.glide.frame(&self.scroll, window);
        let mono = cx.theme().mono_font_family.clone();
        let digit = self.digit(window, cx);
        let Some(frame) = self.prepare(window, cx) else {
            return root;
        };
        let above = frame.above;
        let count = above + frame.count();
        let handle = self.scroll.clone();
        // The panel's width changed since the sections were laid out:
        // once more, after this frame, with the new one.
        let me = cx.entity().downgrade();
        let laid_for = self.columns;
        let list = uniform_list("diff-rows", count, move |range, _, cx| {
            let first = range.start;
            let base = handle.0.borrow().base_handle.clone();
            let (left, width) = (-base.offset().x, base.bounds().size.width);
            let columns = ((width.as_f32() - SIDE_ROOM) / digit.as_f32()).max(10.0) as usize;
            if width > px(0.0) && columns != laid_for {
                let me = me.clone();
                cx.defer(move |cx| {
                    let _ = me.update(cx, |_, cx| cx.notify());
                });
            }
            range
                .map(|i| frame.item(i, left, width, first))
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .with_width_from_item(self.body.widest.map(|w| above + w))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .size_full();
        let body = div()
            .id("diff-body")
            .flex_1()
            .min_h_0()
            .relative()
            // The mouse left the code: no quiet hunk stays bright.
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !on {
                    this.light_hunk(None, cx)
                }
            }))
            // The list of uses stays by its name: the code can't move.
            .on_scroll(cx.listener(|this, _, _, cx| this.close_uses(cx)))
            .child(self.picker(cx))
            .child(list)
            .child(Scrollbar::vertical(&self.scroll));
        root.on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
            this.set_following(e.modifiers.secondary(cx), cx)
        }))
        .children(self.uses_menu(pal, mono.clone(), cx))
        .child(self.header(&file, pal, mono, cx))
        .children(crate::reading::bar::slot(&self.reading, cx))
        .children(self.find_bar(pal, cx))
        .child(body)
    }
}
