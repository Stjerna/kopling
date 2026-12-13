//! The Diff view: Flow, with each file's card showing its changed lines,
//! or its whole file, and lines that run from the row that uses a name to
//! the row that defines it.
//!
//! [`rows`] works out what each card shows and where its lines meet it.
//! The layout sizes the cards by their rows (`kopling_canvas::Input::rows`),
//! and `world` keeps the rows and the lines. Here they are drawn, and a
//! card's **Whole file** button loads its file. Its **Blame** button
//! shows who last changed each line, in a column left of the code.

pub mod rows;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kopling_canvas::{DIFF_BLAME_WIDTH, DIFF_HEAD, Grouping, NodeKind, ROW_HEIGHT};

use crate::api::blame::{Blame, Commit};
use crate::cards::face::{FileFace, Stats};
use crate::cards::{self, Fonts, Look, Marks, Place, Sink};
use crate::diff::data::LineKind;
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::world::{Rect, World};
use rows::{CardRow, End, RowLine, Rows};

const HEAD: f32 = DIFF_HEAD as f32;
const ROW: f32 = ROW_HEIGHT as f32;
/// The line numbers' column and the sign's, before the code.
const NUMBER_W: f32 = 36.0;
const SIGN_W: f32 = 14.0;
const PAD: f32 = 6.0;
const BUTTON_TEXT: f32 = 12.0;
const BUTTON_H: f32 = 20.0;
/// The blame column's width, left of the line numbers.
const BLAME_W: f32 = DIFF_BLAME_WIDTH as f32;

/// The Diff view's part of the model.
#[derive(Default)]
pub struct State {
    /// Files showing their whole file, by canvas path.
    whole: BTreeSet<String>,
    /// The whole files loaded, by canvas path. The layout reads it.
    pub loaded: Rows,
    loading: HashMap<String, Task<()>>,
    /// Files showing their blame column, by canvas path.
    blamed: BTreeSet<String>,
    /// The blames loaded, by canvas path.
    blames: HashMap<String, Arc<Blame>>,
    blame_loading: HashMap<String, Task<()>>,
    /// Where the view was before each Ctrl+click on a name, oldest
    /// first: Back glides there again.
    pub trail: Vec<crate::reveal::View>,
    /// A view Back asked the canvas to glide to.
    pub back_to: Option<crate::reveal::View>,
}

impl State {
    /// Shows the whole file, or will once it loads.
    fn shows_whole(&self, path: &str) -> bool {
        self.whole.contains(path)
    }

    fn is_loading(&self, path: &str) -> bool {
        self.whole.contains(path) && !self.loaded.contains_key(path)
    }

    /// Shows its blame column, or will once it loads.
    fn shows_blame(&self, path: &str) -> bool {
        self.blamed.contains(path)
    }

    /// The files showing their blame column: their cards are wider.
    pub fn wide(&self) -> Vec<String> {
        self.blamed.iter().cloned().collect()
    }

    /// The blame shown on a card, once loaded.
    fn blame(&self, path: &str) -> Option<&Blame> {
        self.blamed
            .contains(path)
            .then(|| self.blames.get(path))
            .flatten()
            .map(|b| &**b)
    }
}

impl Model {
    /// Shows a card's whole file, or its changes again.
    pub fn toggle_whole(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.diff_view.whole.remove(path) {
            self.diff_view.loaded.remove(path);
            self.diff_view.loading.remove(path);
            self.lay_out(cx);
            return;
        }
        self.diff_view.whole.insert(path.to_string());
        cx.notify();
        self.load_whole(path.to_string(), cx);
    }

    /// Shows a card's whole file, if it doesn't already.
    pub fn show_whole(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.diff_view.shows_whole(path) {
            self.toggle_whole(path, cx);
        }
    }

    /// Shows a card's blame column, or hides it again. The card grows
    /// wider for it.
    pub fn toggle_blame(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.diff_view.blamed.remove(path) {
            self.diff_view.blames.remove(path);
            self.diff_view.blame_loading.remove(path);
        } else {
            self.diff_view.blamed.insert(path.to_string());
            self.load_blame(path.to_string(), cx);
        }
        self.lay_out(cx);
    }

    /// Loads who last changed each line of the file at `path`.
    fn load_blame(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(at) = self.at(&path) else {
            self.diff_view.blamed.remove(&path);
            return;
        };
        let server = self.server.clone();
        let step = self.step_id();
        let work = cx.background_spawn(async move {
            crate::api::blame::blame(&server, &at.repo, &at.range, step.as_deref(), &at.path)
        });
        let key = path.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.diff_view.blame_loading.remove(&path);
                if !this.diff_view.blamed.contains(&path) {
                    return;
                }
                match result {
                    Ok(blame) => {
                        this.diff_view.blames.insert(path, Arc::new(blame));
                    }
                    Err(e) => {
                        kopling_log::warn!("couldn't load the blame of {path}: {e:#}");
                        this.diff_view.blamed.remove(&path);
                        this.lay_out(cx);
                    }
                }
                cx.notify();
            });
        });
        self.diff_view.blame_loading.insert(key, task);
    }

    /// Loads the whole file at `path`, then lays the canvas out again,
    /// with its card grown to fit.
    fn load_whole(&mut self, path: String, cx: &mut Context<Self>) {
        let (Some(at), Some(file)) = (self.at(&path), self.file(&path).cloned()) else {
            self.diff_view.whole.remove(&path);
            return;
        };
        let server = self.server.clone();
        let step = self.step_id();
        let work = cx.background_spawn(async move {
            let lines = crate::api::graph::whole_file(
                &server,
                &at.repo,
                &at.range,
                step.as_deref(),
                &at.path,
            )?;
            anyhow::Ok(rows::whole(&lines, &file))
        });
        let key = path.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.diff_view.loading.remove(&path);
                if !this.diff_view.whole.contains(&path) {
                    return;
                }
                match result {
                    Ok(rows) => {
                        this.diff_view.loaded.insert(path, Arc::new(rows));
                        this.lay_out(cx);
                    }
                    Err(e) => {
                        kopling_log::warn!("couldn't load {path}: {e:#}");
                        this.diff_view.whole.remove(&path);
                        cx.notify();
                    }
                }
            });
        });
        self.diff_view.loading.insert(key, task);
    }
}

/// A new graph came: the whole files may have changed, so load them
/// again.
pub fn loaded(model: &mut Model, cx: &mut Context<Model>) {
    model.diff_view.loaded.clear();
    model.diff_view.loading.clear();
    let paths: Vec<String> = model.diff_view.whole.iter().cloned().collect();
    for path in paths {
        model.load_whole(path, cx);
    }
    // Commits may have come: the blames too. The old ones show till then.
    model.diff_view.blame_loading.clear();
    let paths: Vec<String> = model.diff_view.blamed.iter().cloned().collect();
    for path in paths {
        model.load_blame(path, cx);
    }
}

/// A button on a Diff card's top row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardButton {
    /// **Whole file**, or **Changes**.
    Whole,
    /// **Blame**: shows or hides the blame column.
    Blame,
}

/// What the card's Whole file button says.
fn button_text(model: &Model, path: &str) -> &'static str {
    let state = &model.diff_view;
    if state.is_loading(path) {
        "Loading…"
    } else if state.shows_whole(path) {
        "Changes"
    } else {
        "Whole file"
    }
}

/// Whether the file can show whole: a text file that is still there.
fn can_whole(f: &FileFace) -> bool {
    !f.deleted && !matches!(f.stats, Stats::Binary)
}

/// What the card's Blame button says.
fn blame_text(model: &Model, path: &str) -> &'static str {
    let state = &model.diff_view;
    if state.shows_blame(path) && !state.blames.contains_key(path) {
        "Loading…"
    } else {
        "Blame"
    }
}

/// A button `text` wide, ending `right` canvas pixels from a card's
/// left: `(x, y, w, h)` from its top left.
fn button_ending(right: f32, text: &str) -> (f32, f32, f32, f32) {
    let w = text.chars().count() as f32 * BUTTON_TEXT * 0.62 + 16.0;
    (right - w, (HEAD - BUTTON_H) / 2.0, w, BUTTON_H)
}

/// A button on a card's top row: which, its label, and `(x, y, w, h)`.
type ButtonAt = (CardButton, &'static str, (f32, f32, f32, f32));

/// The buttons on the top row of a card `card_w` wide, right to left:
/// each one's label, and where it sits, `(x, y, w, h)` from the card's
/// top left, in canvas pixels. The drawing and the click both use it.
fn buttons(model: &Model, path: &str, card_w: f32) -> [ButtonAt; 2] {
    let whole_text = button_text(model, path);
    let whole = button_ending(card_w - 10.0, whole_text);
    let blame_text = blame_text(model, path);
    let blame = button_ending(whole.0 - 6.0, blame_text);
    [
        (CardButton::Whole, whole_text, whole),
        (CardButton::Blame, blame_text, blame),
    ]
}

/// The file whose button is at `x`, `y` on the canvas, in the Diff view,
/// and which button.
pub fn button_under(model: &Model, world: &World, x: f32, y: f32) -> Option<(String, CardButton)> {
    if world.grouping != Grouping::Diff {
        return None;
    }
    let card = world
        .nodes
        .iter()
        .rev()
        .find(|n| matches!(n.kind, NodeKind::File { .. }) && n.at.contains(x, y))?;
    let (NodeKind::File { path, .. }, crate::cards::face::Face::File(f)) = (&card.kind, &card.face)
    else {
        return None;
    };
    if !can_whole(f) {
        return None;
    }
    let (lx, ly) = (x - card.at.x, y - card.at.y);
    buttons(model, path, card.at.w)
        .into_iter()
        .find(|(_, _, (bx, by, bw, bh))| lx >= *bx && lx <= bx + bw && ly >= *by && ly <= by + bh)
        .map(|(b, _, _)| (path.clone(), b))
}

/// The sides a line leaves a card at `from` by and enters one at `to`
/// by, so they face each other: 1.0 for the right side, -1.0 for the
/// left. A card on the left is entered by its right side; a card in the
/// same column by the side the line left by, in a short loop.
pub fn facing(from: Rect, to: Rect) -> (f32, f32) {
    if to.x >= from.x + from.w {
        (1.0, -1.0)
    } else if to.x + to.w <= from.x {
        (-1.0, 1.0)
    } else {
        (1.0, 1.0)
    }
}

/// A Diff line's curve, between the cards at `from` and `to`.
pub fn row_curve(from: Rect, to: Rect, line: &RowLine) -> [(f32, f32); 4] {
    let (out, inn) = facing(from, to);
    crate::lines::curve_sides(
        end_at(from, line.from, out),
        out,
        end_at(to, line.to, inn),
        inn,
    )
}

/// Where a line meets a card at `r`, on the canvas: on its right side
/// for `side` 1.0, its left for -1.0.
pub fn end_at(r: Rect, end: End, side: f32) -> (f32, f32) {
    let x = if side > 0.0 { r.x + r.w } else { r.x };
    let y = match end {
        End::Row(i) => r.y + HEAD + i as f32 * ROW + ROW / 2.0,
        End::Head => r.y + HEAD / 2.0,
        End::Middle => r.y + r.h / 2.0,
    };
    (x, y)
}

/// The code's text size on a card, at zoom 1.
pub const CODE_SIZE: f32 = 12.0;

/// What a card draws for following names: the names a Ctrl+click follows
/// while Ctrl is held, by line (with true when lines count in the old
/// file), and the row a follow landed on, with how much of its flash is
/// left, from 1 down to 0.
pub struct CardFollow<'a> {
    pub names: Option<(&'a crate::diff::links::Definitions, bool)>,
    pub char_w: f32,
    pub flash: Option<(usize, f32)>,
}

/// Where `name` stands as a whole word in `text`, in characters.
fn word_starts(text: &str, name: &str) -> Vec<usize> {
    let chars: Vec<char> = text.chars().collect();
    let want: Vec<char> = name.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    (0..chars.len().saturating_sub(want.len().saturating_sub(1)))
        .filter(|&i| {
            chars[i..].starts_with(&want)
                && (i == 0 || !word(chars[i - 1]))
                && chars.get(i + want.len()).is_none_or(|&c| !word(c))
        })
        .collect()
}

/// Where a row's code starts, from a card's left edge: after the line
/// number and the sign.
pub const CODE_X: f32 = PAD + NUMBER_W + SIGN_W;

/// How far right a card's rows sit: past its blame column, when it shows.
fn shift(model: &Model, path: &str) -> f32 {
    if model.diff_view.shows_blame(path) {
        BLAME_W
    } else {
        0.0
    }
}

/// Where the code starts on the card of `path`, from its left edge.
pub fn code_x(model: &Model, path: &str) -> f32 {
    CODE_X + shift(model, path)
}

/// The name in `text` at character `col`, and its characters: what a
/// Ctrl+click there follows.
pub fn name_at(text: &str, col: usize) -> Option<(std::ops::Range<usize>, String)> {
    let chars: Vec<char> = text.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    if !chars.get(col).is_some_and(|&c| word(c)) {
        return None;
    }
    let start = (0..col)
        .rev()
        .take_while(|&i| word(chars[i]))
        .last()
        .unwrap_or(col);
    let end = (col..chars.len())
        .find(|&i| !word(chars[i]))
        .unwrap_or(chars.len());
    Some((start..end, chars[start..end].iter().collect()))
}

/// The middle of row `row` of a card at `r`, or of its top for `None`.
pub fn row_middle(r: Rect, row: Option<usize>) -> (f32, f32) {
    let y = match row {
        Some(i) => r.y + HEAD + i as f32 * ROW + ROW / 2.0,
        None => r.y + HEAD / 2.0,
    };
    (r.x + r.w / 2.0, y)
}

/// The row of a card at `r` that canvas height `y` falls in, if any.
pub fn row_under(r: Rect, rows: usize, y: f32) -> Option<usize> {
    let dy = y - r.y - HEAD;
    if dy < 0.0 {
        return None;
    }
    let row = (dy / ROW) as usize;
    (row < rows).then_some(row)
}

/// The cards to show whole when a click at (`x`, `y`) on the canvas
/// lands on a line with an end its card doesn't show: that line finds
/// its row once they do. `slack` is how near counts, in canvas pixels.
pub fn hidden_line_at(world: &World, x: f32, y: f32, slack: f32) -> Option<Vec<String>> {
    let rect = |id: &str| world.nodes.iter().find(|n| n.id == id).map(|n| n.at);
    hidden_line_near(&world.row_lines, &world.links, rect, x, y, slack)
}

/// [`hidden_line_at`], with the cards' places from `rect`, by id.
fn hidden_line_near(
    lines: &[rows::RowLine],
    links: &[kopling_canvas::Link],
    rect: impl Fn(&str) -> Option<Rect>,
    x: f32,
    y: f32,
    slack: f32,
) -> Option<Vec<String>> {
    lines.iter().filter(|l| l.hidden.any()).find_map(|l| {
        let link = &links[l.link];
        let (s, t) = (rect(&link.source)?, rect(&link.target)?);
        let [a, c1, c2, b] = row_curve(s, t, l);
        let near = (0..=48).any(|i| {
            let t = i as f32 / 48.0;
            let u = 1.0 - t;
            let mix = |p: [f32; 4]| {
                u * u * u * p[0]
                    + 3.0 * u * u * t * p[1]
                    + 3.0 * u * t * t * p[2]
                    + t * t * t * p[3]
            };
            let (px_, py_) = (mix([a.0, c1.0, c2.0, b.0]), mix([a.1, c1.1, c2.1, b.1]));
            (px_ - x).abs() <= slack && (py_ - y).abs() <= slack
        });
        near.then(|| {
            let mut show = Vec::new();
            if l.hidden.from {
                show.push(link.from.clone());
            }
            if l.hidden.to {
                show.push(link.to.clone());
            }
            show
        })
    })
}

/// A file's card in the Diff view: its name on top, then its rows. Only
/// the rows inside `view_h` (the canvas's height on screen) are drawn.
#[allow(clippy::too_many_arguments)]
pub fn card(
    out: &mut Sink,
    f: &FileFace,
    rows: &[CardRow],
    p: Place,
    view_h: f32,
    look: Look,
    marks: &Marks,
    model: &Model,
    lit: &[usize],
    follow: &CardFollow,
    fonts: &Fonts,
    pal: &Palette,
) {
    let dim = look.dim;
    let fade = |c: Hsla| cards::fade(c, dim);
    if look.selected {
        cards::selection(&mut out.cards, p, 8.0, pal);
    }
    let border = if look.hover { pal.accent } else { pal.border };
    cards::body(
        &mut out.cards,
        p,
        fade(pal.surface),
        fade(border),
        BorderStyle::Solid,
        Some(fade(pal.status(&f.status))),
    );
    // The line under the top row.
    let rule = Bounds::new(
        point(px(p.x + 4.0 * p.z), px(p.y + HEAD * p.z - 1.0)),
        size(px(p.w - 5.0 * p.z), px(1.0)),
    );
    out.cards.push(fill(rule, fade(pal.border)));

    let faded = |el: Div| el.when(dim, |el| el.opacity(0.3));
    let text = !f.deleted && can_whole(f);
    let card_w = p.w / p.z;
    let shown = buttons(model, &f.path, card_w);
    let room = if text {
        card_w - shown[1].2.0 + 4.0
    } else {
        10.0
    };
    out.texts.push(faded(top(f, &p, room, marks, fonts, pal)));
    if text {
        for (b, label, at) in shown {
            let on = match b {
                CardButton::Whole => model.diff_view.shows_whole(&f.path),
                CardButton::Blame => model.diff_view.shows_blame(&f.path),
            };
            button(out, &p, label, at, on, dim, pal);
        }
    }
    let shift = shift(model, &f.path);
    let blame = model.diff_view.blame(&f.path);
    let now = crate::comments::time::now();
    // The blame run the row before was in: a run's label shows on its
    // first row on the card.
    let mut last_run = None;

    for (i, row) in rows.iter().enumerate() {
        let y = p.y + (HEAD + i as f32 * ROW) * p.z;
        let h = ROW * p.z;
        let blamed = blame.zip(blame_line(row)).and_then(|(b, l)| b.at(l));
        let run = blamed.map(|(run, _)| run);
        let first = run.is_some() && run != last_run;
        last_run = run;
        if y + h < 0.0 || y > view_h {
            continue;
        }
        let at =
            |x: f32, w: f32| Bounds::new(point(px(p.x + x * p.z), px(y)), size(px(w * p.z), px(h)));
        // The row's color, inside the card's left stripe and border.
        let inner = (p.w / p.z) - 5.0;
        let bg = match row {
            CardRow::Code(c) if c.kind == LineKind::Added => Some(pal.added_bg),
            CardRow::Code(c) if c.kind == LineKind::Removed => Some(pal.removed_bg),
            CardRow::Gap(_) | CardRow::Finding(_) | CardRow::StepNote { .. } => Some(pal.surface_2),
            _ => None,
        };
        if let Some(bg) = bg {
            out.cards.push(fill(at(4.0, inner), fade(bg)));
        }
        // A row at the end of a lit line: tinted, with a bar on its left.
        if lit.contains(&i) {
            out.cards
                .push(fill(at(4.0, inner), pal.accent.opacity(0.16)));
            out.cards.push(fill(at(4.0, 3.0), pal.accent));
        }
        // The row a follow landed on, fading.
        if let Some((row, left)) = follow.flash
            && row == i
        {
            out.cards
                .push(fill(at(4.0, inner), pal.accent.opacity(0.4 * left)));
        }
        // While Ctrl is held: a line under each name a click follows.
        if let (Some((defs, old)), CardRow::Code(c)) = (follow.names, row) {
            let line = if old {
                c.old_no
            } else if c.kind == LineKind::Removed {
                None
            } else {
                c.new_no
            };
            for name in line
                .and_then(|l| defs.get(&l))
                .into_iter()
                .flat_map(|n| n.keys())
            {
                for start in word_starts(&c.text, name) {
                    let x = shift + CODE_X + start as f32 * follow.char_w;
                    let w = name.chars().count() as f32 * follow.char_w;
                    let under = Bounds::new(
                        point(px(p.x + x * p.z), px(y + h - 2.5 * p.z)),
                        size(px(w * p.z), px((1.0 * p.z).max(1.0))),
                    );
                    out.cards.push(fill(under, pal.accent));
                }
            }
        }
        if shift > 0.0 {
            blame_cell(out, blamed.map(|(_, c)| c), first, &p, y, now, dim, pal);
        }
        out.texts
            .push(faded(row_text(row, &p, shift, y, fonts, pal)));
    }
}

/// The line a row's blame is for: its line in the file as it is now.
/// None for a removed line, or a row that isn't code.
pub(crate) fn blame_line(row: &CardRow) -> Option<u32> {
    match row {
        CardRow::Code(c) if c.kind != LineKind::Removed => c.new_no,
        _ => None,
    }
}

/// How strong the age bar is for a commit made at `time`: newer is
/// stronger.
pub(crate) fn heat(time: i64, now: i64) -> f32 {
    const DAY: i64 = 86400;
    match now - time {
        age if age < DAY => 0.9,
        age if age < 7 * DAY => 0.6,
        age if age < 30 * DAY => 0.4,
        age if age < 365 * DAY => 0.25,
        _ => 0.12,
    }
}

/// What the blame column says on a run's first row.
pub(crate) fn blame_label(commit: Option<&Commit>, now: i64) -> String {
    match commit {
        Some(c) => format!(
            "{} · {} · {}",
            crate::comments::time::ago(c.time, now),
            c.author,
            c.summary
        ),
        None => "Not committed yet".to_string(),
    }
}

/// A row's cell in the blame column: a bar for how new its commit is,
/// and on the first row of a run, when, who and why. `blamed` is None for
/// a row with no blame, like a removed line.
#[allow(clippy::too_many_arguments)]
fn blame_cell(
    out: &mut Sink,
    blamed: Option<Option<&Commit>>,
    first: bool,
    p: &Place,
    y: f32,
    now: i64,
    dim: bool,
    pal: &Palette,
) {
    let h = ROW * p.z;
    // The line between the column and the code.
    let rule = Bounds::new(
        point(px(p.x + (BLAME_W - 1.0) * p.z), px(y)),
        size(px(1.0), px(h)),
    );
    out.cards.push(fill(rule, cards::fade(pal.border, dim)));
    let Some(commit) = blamed else { return };
    let bar = match commit {
        Some(c) => pal.accent.opacity(heat(c.time, now)),
        None => pal.added,
    };
    let at = Bounds::new(
        point(px(p.x + (BLAME_W - 5.0) * p.z), px(y)),
        size(px(3.0 * p.z), px(h)),
    );
    out.cards.push(fill(at, cards::fade(bar, dim)));
    if !first {
        return;
    }
    out.texts.push(
        div()
            .absolute()
            .left(px(p.x + (PAD + 4.0) * p.z))
            .top(px(y))
            .w(px((BLAME_W - PAD - 14.0) * p.z))
            .h(p.s(ROW))
            .line_height(p.s(ROW))
            .text_size(p.s(11.0))
            .text_color(if commit.is_some() {
                pal.muted
            } else {
                pal.added
            })
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .when(dim, |el| el.opacity(0.3))
            .child(blame_label(commit, now)),
    );
}

/// The top row: marks, status, folder and name, marks and stats, leaving
/// `room` canvas pixels on the right for the button.
fn top(f: &FileFace, p: &Place, room: f32, marks: &Marks, fonts: &Fonts, pal: &Palette) -> Div {
    let stats = match &f.stats {
        Stats::Binary => div().child("binary"),
        Stats::Lines { plus, minus } => {
            let text: SharedString = format!("{plus} {minus}").into();
            let mut lit = Vec::new();
            if f.additions > 0 {
                lit.push((0..plus.len(), pal.added.into()));
            }
            if f.deletions > 0 {
                lit.push((plus.len() + 1..text.len(), pal.removed.into()));
            }
            div().child(StyledText::new(text).with_highlights(lit))
        }
    };
    let dir = f
        .path
        .rfind('/')
        .map(|i| SharedString::from(f.path[..=i].to_string()));
    let name_color = if f.deleted || marks.muted {
        pal.muted
    } else {
        pal.text
    };
    let name = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(p.s(13.0))
        .when(f.deleted, |el| el.line_through())
        .child(match dir {
            Some(dir) => {
                let text: SharedString = format!("{dir}{}", f.name).into();
                let quiet = HighlightStyle {
                    color: Some(pal.muted),
                    font_weight: Some(FontWeight::NORMAL),
                    ..Default::default()
                };
                StyledText::new(text).with_highlights([(0..dir.len(), quiet)])
            }
            None => StyledText::new(f.name.clone()),
        });
    div()
        .absolute()
        .left(px(p.x + 12.0 * p.z))
        .top(px(p.y + (HEAD - 18.0) / 2.0 * p.z))
        .w(px(p.w - (12.0 + room) * p.z))
        .h(p.s(18.0))
        .line_height(p.s(18.0))
        .text_size(p.s(12.0))
        .flex()
        .items_center()
        .gap(p.s(8.0))
        .children(marks.lead.iter().map(|m| cards::pill(m, p)))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.status(&f.status))
                .child(f.status_label.clone()),
        )
        .child(
            name.font_weight(FontWeight::SEMIBOLD)
                .text_color(name_color),
        )
        .children(marks.end.iter().map(|m| cards::pill(m, p)))
        .child(
            stats
                .flex_none()
                .font_family(fonts.mono.clone())
                .text_color(pal.muted),
        )
}

/// A button on the card's top row, at `(x, y, w, h)` from its top left.
fn button(
    out: &mut Sink,
    p: &Place,
    label: &'static str,
    (x, y, w, h): (f32, f32, f32, f32),
    on: bool,
    dim: bool,
    pal: &Palette,
) {
    let r = Place {
        x: p.x + x * p.z,
        y: p.y + y * p.z,
        w: w * p.z,
        h: h * p.z,
        z: p.z,
    };
    let edge = if on { pal.accent } else { pal.border };
    out.cards.push(cards::shape(
        r,
        6.0 * p.z,
        cards::fade(pal.surface_2, dim),
        1.0,
        cards::fade(edge, dim),
        BorderStyle::Solid,
    ));
    out.texts.push(
        div()
            .absolute()
            .left(px(r.x))
            .top(px(r.y))
            .w(px(r.w))
            .h(px(r.h))
            .text_size(p.s(BUTTON_TEXT))
            .line_height(px(r.h))
            .text_center()
            .text_color(if on { pal.accent } else { pal.text })
            .when(dim, |el| el.opacity(0.3))
            .child(label),
    );
}

/// A row's number, sign and code, in syntax colors, `shift` canvas
/// pixels to the right, past the blame column.
fn row_text(row: &CardRow, p: &Place, shift: f32, y: f32, fonts: &Fonts, pal: &Palette) -> Div {
    let el = div()
        .absolute()
        .left(px(p.x + (PAD + shift) * p.z))
        .top(px(y))
        .w(px(p.w - (2.0 * PAD + shift) * p.z))
        .h(p.s(ROW))
        .line_height(p.s(ROW))
        .text_size(p.s(CODE_SIZE))
        .flex()
        .overflow_hidden();
    let quiet = |el: Div, text: SharedString| {
        el.pl(p.s(NUMBER_W + SIGN_W))
            .text_color(pal.muted)
            .child(text)
    };
    match row {
        CardRow::Gap(text) => quiet(el, text.clone().into()),
        CardRow::Note(text) => quiet(el, (*text).into()),
        // As in the diff panel: the number, then the text, muted.
        CardRow::StepNote { label, text } => el
            .gap(p.s(6.0))
            .text_color(pal.muted)
            .whitespace_nowrap()
            .child(
                div()
                    .flex_none()
                    .w(p.s(NUMBER_W - 6.0))
                    .text_right()
                    .child(label.clone()),
            )
            .child(
                div()
                    .pl(p.s(SIGN_W))
                    .min_w_0()
                    .overflow_hidden()
                    .child(text.clone()),
            ),
        // As in the diff panel: the mark, filled for an error, what it
        // says, and what found it. In the text color.
        CardRow::Finding(f) => {
            let mark = div().flex_none().px(p.s(3.0)).mr(p.s(4.0)).child("⚠");
            let mark = if f.is_error() {
                mark.rounded(p.s(3.0)).bg(pal.text).text_color(pal.surface)
            } else {
                mark.text_color(pal.text)
            };
            let origin = f.origin();
            el.pl(p.s(NUMBER_W + SIGN_W) - p.s(22.0))
                .gap(p.s(6.0))
                .text_color(pal.text)
                .whitespace_nowrap()
                .child(mark)
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if f.is_error() { "Error" } else { "Warning" }),
                )
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(f.message.lines().next().unwrap_or_default().to_string()),
                )
                .when(!origin.is_empty(), |el| {
                    el.child(div().flex_none().text_color(pal.muted).child(origin))
                })
        }
        CardRow::Code(c) => {
            let (sign, color) = match c.kind {
                LineKind::Added => ("+", pal.added),
                LineKind::Removed => ("−", pal.removed),
                LineKind::Context => ("", pal.muted),
            };
            let no = if c.kind == LineKind::Removed {
                c.old_no
            } else {
                c.new_no
            };
            let colors: Vec<_> = c
                .colors
                .iter()
                .map(|(r, s)| (r.clone(), pal.syntax.style(*s)))
                .collect();
            el.font_family(fonts.mono.clone())
                .child(
                    div()
                        .flex_none()
                        .w(p.s(NUMBER_W - 6.0))
                        .mr(p.s(6.0))
                        .text_right()
                        .text_color(pal.muted)
                        .child(no.map(|n| n.to_string()).unwrap_or_default()),
                )
                .child(
                    div()
                        .flex_none()
                        .w(p.s(SIGN_W))
                        .text_color(color)
                        .child(sign),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(pal.text)
                        .child(StyledText::new(c.text.clone()).with_highlights(colors)),
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::hidden_line_near;
    use super::rows::{End, Hidden, RowLine};
    use crate::world::Rect;
    use kopling_canvas::{Link, file_id};

    #[test]
    fn a_click_finds_the_name_it_lands_on() {
        let text = "  const n = formatAmount(item.amount);";
        let col = text.find("Amount(").unwrap();
        assert_eq!(
            super::name_at(text, col).map(|n| n.1),
            Some("formatAmount".into())
        );
        assert_eq!(
            super::name_at(text, text.find("item").unwrap() + 2).map(|n| n.1),
            Some("item".into())
        );
        // Between names, or past the end: nothing.
        assert_eq!(super::name_at(text, 0), None);
        assert_eq!(super::name_at(text, text.find('(').unwrap()), None);
        assert_eq!(super::name_at(text, 200), None);
    }

    #[test]
    fn names_are_found_as_whole_words() {
        assert_eq!(super::word_starts("a(ab, b) + ab", "ab"), [2, 11]);
        assert_eq!(super::word_starts("abc", "ab"), Vec::<usize>::new());
    }

    #[test]
    fn lines_leave_and_enter_by_the_sides_that_face_each_other() {
        let card = |x: f32| Rect {
            x,
            y: 0.0,
            w: 100.0,
            h: 100.0,
        };
        assert_eq!(super::facing(card(0.0), card(200.0)), (1.0, -1.0));
        assert_eq!(super::facing(card(200.0), card(0.0)), (-1.0, 1.0));
        assert_eq!(super::facing(card(0.0), card(50.0)), (1.0, 1.0));
    }

    #[test]
    fn a_click_on_a_dotted_line_shows_the_card_that_hides_its_row() {
        let link = Link {
            id: "l".into(),
            source: file_id("main.ts"),
            target: file_id("lib.ts"),
            from: "main.ts".into(),
            to: "lib.ts".into(),
            uses: Vec::new(),
            added: Vec::new(),
            two_way: false,
        };
        let line = RowLine {
            link: 0,
            from: End::Row(0),
            to: End::Head,
            hidden: Hidden {
                from: false,
                to: true,
            },
        };
        let rect = |id: &str| {
            Some(if id == file_id("main.ts") {
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: 200.0,
                }
            } else {
                Rect {
                    x: 300.0,
                    y: 0.0,
                    w: 100.0,
                    h: 200.0,
                }
            })
        };
        // The line runs from (100, 49) to (300, 20): its middle is near (200, 34.5).
        let hit = hidden_line_near(
            std::slice::from_ref(&line),
            std::slice::from_ref(&link),
            rect,
            200.0,
            35.0,
            6.0,
        );
        assert_eq!(hit, Some(vec!["lib.ts".to_string()]));
        assert_eq!(
            hidden_line_near(
                std::slice::from_ref(&line),
                std::slice::from_ref(&link),
                rect,
                200.0,
                150.0,
                6.0
            ),
            None
        );
        // A line with both rows shown is no button.
        let shown = RowLine {
            hidden: Hidden::default(),
            ..line
        };
        assert_eq!(
            hidden_line_near(&[shown], &[link], rect, 200.0, 35.0, 6.0),
            None
        );
    }
}
