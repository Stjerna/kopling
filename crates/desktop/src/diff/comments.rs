//! Line comments in the diff panel: threads under their lines, the `+`
//! that starts one, and the form to write or reply. `comments/rows.rs`
//! lays them out in rows; this file keeps what the person is doing.
//! [`sending`] calls the server; [`cards`] and [`form`] draw.
//!
//! Each comment of kopling's own goes to the tab's agent as it's written
//! (`agents`), and its answer comes back on the thread. While the agent
//! answers, nothing else goes to it. Without a terminal kopling knows, only GitHub's
//! comments show.
//!
//! A file in a pull request on the canvas has two places for comments:
//! kopling's own, and GitHub's (`github::review`). Its threads from both
//! show, GitHub's with their reactions, and the form has a button for
//! each. Threads on GitHub can be resolved here, not changed or deleted.
//!
//! The form is taller than a row and grows. It takes rows of its own
//! under its line, and the first of them that shows draws it over all of
//! them, so it stays drawn, and keeps the focus, while any of it shows.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::component::input::{Enter, Escape, InputEvent, Textarea, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::{Code, Row};
use super::draw::Look;
use super::{DiffPanel, row_height};
use crate::agents::For;
use crate::agents::data::{Delivery, Status, Writ, open_send};
use crate::api;
use crate::comments::data::{Comment, CommentSide, LineAt, Place, ReactionKind, Thread};
use crate::comments::place::{YOU, line_at, threads_on};
use crate::comments::rows::{self, CommentRow, Laid, Part, Ui, Widths, Writing};
use crate::comments::time;
use crate::text::{self, draw::Fonts};
use crate::widgets::spot;

mod cards;
mod form;
mod sending;

use cards::{card, card_menu, head, link, reactions, small_button, text_look};
use form::form;

/// A card is at most this wide.
const CARD_MAX: f32 = 560.0;
/// Room left of a card, and between its border and its text.
const CARD_LEFT: f32 = 12.0;
const CARD_PAD: f32 = 10.0;
/// How far answers sit in, and the thread's buttons and reply form.
const REPLY_INDENT: f32 = 28.0;
const MORE_INDENT: f32 = 16.0;
/// The text's size, as the diff's.
const TEXT_SIZE: f32 = 13.0;
/// Rows the form takes before it is measured: a field of three lines
/// and its buttons.
const FORM_ROWS: usize = 6;

/// The open file's comments, and what the person is doing with them.
pub(super) struct LineComments {
    pub ui: Ui,
    /// The model's comments it last read, by their version.
    version: usize,
    /// The threads on the open file, on the range shown.
    threads: Vec<Thread>,
    /// The field being written in, while the form shows.
    form: Option<Form>,
    /// The width the text was wrapped to.
    pub width: f32,
    /// The form's height, as it last drew.
    measured: Rc<Cell<f32>>,
    /// The code host the open file's change request is on, which takes
    /// comments. `None` when it's in none.
    host: Option<crate::hosts::HostKind>,
    /// What the tab's agents say, for this file's repo.
    agents: AgentsNow,
    /// When the app first saw each send being answered, by its comment.
    since: HashMap<u64, std::time::Instant>,
}

/// What the agents say, as the comments show it.
#[derive(Debug, Clone, Default, PartialEq)]
struct AgentsNow {
    /// A terminal kopling knows is here: kopling's comments show and go.
    on: bool,
    /// Where comments go: "Claude Code · Rex".
    to: Option<String>,
    /// Why the next comment can't go yet.
    held: Option<String>,
    /// Each thread's newest send not answered yet, by its first comment.
    sends: Vec<(u64, Delivery)>,
    /// Where an answer in each thread goes, and why it can't yet, by its
    /// first comment.
    replies: Vec<(u64, Option<String>, Option<String>)>,
}

impl AgentsNow {
    /// Where what's being written goes, and why it can't yet.
    fn target(&self, writing: Option<Writing>) -> (Option<String>, Option<String>) {
        match writing {
            Some(Writing::Reply(root)) => self
                .replies
                .iter()
                .find(|(r, _, _)| *r == root)
                .map(|(_, to, held)| (to.clone(), held.clone()))
                .unwrap_or_default(),
            _ => (self.to.clone(), self.held.clone()),
        }
    }
}

struct Form {
    input: Entity<TextareaState>,
    sending: bool,
    error: Option<String>,
    _changes: Subscription,
}

impl Default for LineComments {
    fn default() -> Self {
        LineComments {
            ui: Ui {
                form_rows: FORM_ROWS,
                ..Ui::default()
            },
            version: usize::MAX,
            threads: Vec::new(),
            form: None,
            width: CARD_MAX,
            measured: Rc::default(),
            host: None,
            agents: AgentsNow::default(),
            since: HashMap::new(),
        }
    }
}

/// What the rows need to draw the comments, worked out when they change.
pub(super) struct Shown {
    laid: Rc<Laid>,
    writing: Option<Writing>,
    deleting: Option<u64>,
    busy: HashSet<u64>,
    asking: HashMap<u64, std::time::Instant>,
    errors: HashMap<u64, String>,
    form: Option<(Entity<TextareaState>, bool, Option<String>)>,
    measured: Rc<Cell<f32>>,
    /// The lines that take comments; `None` when all do.
    takes: Option<Rc<HashSet<LineAt>>>,
    /// How wide a card is, by the panel.
    card: f32,
    /// Comments go to this code host too: say which place a thread is in.
    host: Option<crate::hosts::HostKind>,
    /// The comment whose emoji to pick from show.
    reacting: Option<u64>,
    /// What the agents say.
    agents: AgentsNow,
}

impl Shown {
    /// What comment row `i` shows.
    pub fn part(&self, i: usize) -> Part {
        self.laid.rows[i].part
    }

    /// Whether the code row takes a comment: it shows the `+`.
    pub fn takes(&self, code: &Code) -> Option<LineAt> {
        // Nowhere for a comment to go.
        if !self.agents.on && self.host.is_none() {
            return None;
        }
        let at = line_at(code)?;
        match &self.takes {
            Some(lines) => lines.contains(&at).then_some(at),
            None => Some(at),
        }
    }
}

/// The lines in a file's hunks, which take comments in the whole file.
fn hunk_lines(file: &super::data::FileNode) -> HashSet<LineAt> {
    file.hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter_map(|l| {
            let removed = l.kind == super::data::LineKind::Removed;
            let (no, side) = if removed {
                (l.old_no, CommentSide::Old)
            } else {
                (l.new_no, CommentSide::New)
            };
            no.map(|line| LineAt { line, side })
        })
        .collect()
}

/// `text` with a suggestion block of `line` after it: what Suggest
/// puts in the field.
fn with_suggestion(text: &str, line: &str) -> String {
    let block = format!("```suggestion\n{line}\n```");
    if text.trim().is_empty() {
        return block;
    }
    format!("{}\n{block}", text.trim_end())
}

impl DiffPanel {
    /// Reads the open file's threads from the model, when they changed.
    /// True when they did.
    pub(super) fn read_comments(&mut self, cx: &mut Context<Self>) -> bool {
        let m = self.model.read(cx);
        let version = m.comments.version;
        let a = &m.agents;
        let mut agents = AgentsNow {
            on: a.on(),
            to: a.connection(&self.repo, For::Comments).map(|c| c.label()),
            held: a.held(&self.repo, For::Comments),
            sends: {
                let sends = a.sends(&self.repo);
                let mut roots: Vec<u64> = sends.iter().filter_map(|d| d.thread()).collect();
                roots.sort_unstable();
                roots.dedup();
                roots
                    .into_iter()
                    .filter_map(|r| open_send(sends, r).map(|d| (r, d.clone())))
                    .collect()
            },
            replies: Vec::new(),
        };
        let host = m.review_target(&self.repo).map(|t| t.host);
        // Off while stepping: comments are on the whole range's lines.
        let threads = match self.path().filter(|_| !m.stepping()) {
            Some(path) => {
                let mut on: Vec<Thread> =
                    threads_on(&m.comments.threads, path, &self.range.label())
                        .into_iter()
                        .cloned()
                        .collect();
                on.extend(m.github_threads(&self.repo, self.own(path), &self.key));
                on
            }
            None => Vec::new(),
        };
        agents.replies = threads
            .iter()
            .filter(|t| t.root().place == Place::Kopling)
            .map(|t| {
                let to = a.reply_to(&self.repo, t).map(|c| c.label());
                (t.root().id, to, a.reply_held(&self.repo, t))
            })
            .collect();
        let c = &mut self.comments;
        let changed =
            c.version != version || c.host != host || c.threads != threads || c.agents != agents;
        for (_, d) in &agents.sends {
            c.since.entry(d.id).or_insert_with(std::time::Instant::now);
        }
        c.version = version;
        c.host = host;
        c.threads = threads;
        c.agents = agents;
        changed
    }

    /// Another file: what was being done goes.
    pub(super) fn reset_comments(&mut self) {
        self.comments = LineComments::default();
    }

    /// `rows` with the comments in, where their lines are.
    pub(super) fn weave(&self, base: &Rc<Vec<Row>>, cx: &App) -> (Rc<Vec<Row>>, Option<Shown>) {
        let c = &self.comments;
        let Some(file) = self
            .file
            .as_ref()
            .filter(|_| !self.model.read(cx).stepping())
        else {
            return (base.clone(), None);
        };
        let takes = self.shows_whole().then(|| Rc::new(hunk_lines(file)));
        let refs: Vec<&Thread> = c.threads.iter().collect();
        let theme = cx.theme();
        let fonts = Fonts::new(
            cx.text_system(),
            theme.font_family.clone(),
            theme.mono_font_family.clone(),
            px(TEXT_SIZE),
        );
        let card = c.width.min(CARD_MAX);
        let widths = Widths {
            text: card - 2.0 * CARD_PAD - 4.0,
            indent: REPLY_INDENT,
        };
        // A thread an agent is answering shows its card; one it ended
        // without an answer says why.
        let mut ui = c.ui.clone();
        for (root, d) in &c.agents.sends {
            if d.waiting() {
                let since = c
                    .since
                    .get(&d.id)
                    .copied()
                    .unwrap_or_else(std::time::Instant::now);
                ui.asking.insert(*root, since);
            } else if d.status == Status::NoAnswer {
                let why = d.why.clone().unwrap_or_else(|| "No answer.".into());
                ui.errors
                    .entry(*root)
                    .or_insert(format!("No answer: {why}"));
            }
        }
        let laid = rows::lay_out(
            base,
            |code| match (&takes, line_at(code)) {
                (Some(lines), Some(at)) => lines.contains(&at),
                (None, Some(_)) => true,
                _ => false,
            },
            &refs,
            &ui,
            widths,
            &fonts,
        );
        let (rows, laid) = match laid {
            Some((rows, laid)) => (Rc::new(rows), laid),
            None => (base.clone(), Laid::default()),
        };
        let shown = Shown {
            laid: Rc::new(laid),
            writing: c.ui.writing,
            deleting: c.ui.deleting,
            busy: c.ui.busy.clone(),
            asking: ui.asking.clone(),
            errors: ui.errors.clone(),
            form: c
                .form
                .as_ref()
                .map(|f| (f.input.clone(), f.sending, f.error.clone())),
            measured: c.measured.clone(),
            takes,
            card,
            host: c.host,
            reacting: c.ui.reacting,
            agents: c.agents.clone(),
        };
        (rows, Some(shown))
    }

    /// Lays the comments out again, keeping the rows that show where
    /// they are: the code line at the top, or above the comment there.
    pub(super) fn relay_comments(&mut self, cx: &mut Context<Self>) {
        let place = self.place();
        let base = self.body.base.clone();
        let (rows, shown) = self.weave(&base, cx);
        self.body.set_rows(rows, shown);
        self.go_to_place(place);
        cx.notify();
    }

    /// The code row at or above the top of the view, and how many rows
    /// the top is below it.
    pub(crate) fn place(&self) -> Option<CodePlace> {
        let scrolled = -self.scroll.0.borrow().base_handle.offset().y.as_f32();
        let top = (scrolled / row_height()).floor().max(0.0) as usize;
        let into = px(scrolled - top as f32 * row_height());
        let top = top.checked_sub(self.above())?;
        let (rows, lines) = (&self.body.rows, self.lines());
        let at = (0..=top.min(lines.len().checked_sub(1)?))
            .rev()
            .find(|&i| matches!(rows[lines.row(i)], Row::Code(_)))?;
        let Row::Code(code) = &rows[lines.row(at)] else {
            return None;
        };
        Some((code.old_no, code.new_no, top - at, into))
    }

    pub(crate) fn go_to_place(&mut self, place: Option<CodePlace>) {
        let Some((old_no, new_no, below, into)) = place else {
            return;
        };
        let rows = &self.body.rows;
        let Some(at) = rows
            .iter()
            .position(|r| matches!(r, Row::Code(c) if c.old_no == old_no && c.new_no == new_no))
        else {
            return;
        };
        let lines = self.lines();
        let top = self.above() + (lines.of(at) + below).min(lines.len().saturating_sub(1));
        let handle = self.scroll.0.borrow().base_handle.clone();
        // The list's height may not know the new rows yet: no clamp.
        let y = -(px(top as f32 * row_height()) + into);
        handle.set_offset(point(handle.offset().x, y.min(px(0.0))));
    }

    /// Starts writing: a new comment, an answer or new text. The field
    /// takes the focus.
    pub(super) fn write(&mut self, writing: Writing, window: &mut Window, cx: &mut Context<Self>) {
        let initial = match writing {
            Writing::Edit(id) => self
                .comments
                .threads
                .iter()
                .flat_map(|t| &t.comments)
                .find(|c| c.id == id)
                .map(|c| c.body.clone()),
            _ => None,
        };
        let placeholder = match writing {
            Writing::New(_) => "Comment on this line",
            Writing::Reply(_) => "Answer this thread",
            Writing::Edit(_) => "Comment",
        };
        let input = cx.new(|cx| {
            let state = TextareaState::new(window, cx)
                .auto_grow(3, 12)
                .placeholder(placeholder);
            match initial {
                Some(text) => state.default_value(text),
                None => state,
            }
        });
        let changes = cx.subscribe_in(&input, window, |_, _, e: &InputEvent, _, cx| {
            if let InputEvent::Change = e {
                // Its height may change: the measure after the next draw
                // tells.
                cx.notify();
            }
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        self.comments.form = Some(Form {
            input,
            sending: false,
            error: None,
            _changes: changes,
        });
        self.comments.ui.writing = Some(writing);
        self.comments.ui.deleting = None;
        self.relay_comments(cx);
        // The line it is on, and the form, in view.
        if let Some(i) = self.body.rows.iter().position(|r| {
            matches!(r, Row::Comment(i) if matches!(self.body.shown_part(*i), Some(Part::Form { k: 0, .. })))
        }) {
            let n = self.comments.ui.form_rows;
            let i = self.lines().of(i);
            self.scroll
                .scroll_to_item(self.above() + i + n - 1, ScrollStrategy::Nearest);
            self.scroll
                .scroll_to_item(self.above() + i.saturating_sub(1), ScrollStrategy::Nearest);
        }
    }

    /// Stops writing, and gives the focus back to the tab.
    pub(super) fn stop_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comments.form = None;
        self.comments.ui.writing = None;
        self.comments.ui.form_rows = FORM_ROWS;
        window.blur(cx);
        self.relay_comments(cx);
    }

    /// Puts the line the new comment is on into the field, as a GitHub
    /// suggestion to edit.
    fn suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // GitHub takes suggestions on the new side only.
        let Some(Writing::New(at)) = self.comments.ui.writing else {
            return;
        };
        if at.side != CommentSide::New {
            return;
        }
        let Some(line) = self
            .body
            .base
            .iter()
            .filter_map(|r| match r {
                Row::Code(code) => Some(code),
                _ => None,
            })
            .find(|code| line_at(code) == Some(at))
            .map(|code| code.source.clone())
        else {
            return;
        };
        let Some(form) = &self.comments.form else {
            return;
        };
        let text = form.input.read(cx).value().to_string();
        let new = with_suggestion(&text, &line);
        form.input.update(cx, |i, cx| i.set_value(new, window, cx));
        self.relay_comments(cx);
    }

    /// The place the thread that starts with `root` is in.
    fn place_of(&self, root: u64) -> Place {
        self.comments
            .threads
            .iter()
            .find(|t| t.root().id == root)
            .map_or(Place::Kopling, |t| t.root().place)
    }

    fn set_deleting(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.comments.ui.deleting = id;
        self.relay_comments(cx);
    }

    fn set_shown(&mut self, root: u64, on: bool, cx: &mut Context<Self>) {
        if on {
            self.comments.ui.shown.insert(root);
        } else {
            self.comments.ui.shown.remove(&root);
        }
        self.relay_comments(cx);
    }

    /// The form drew `height` tall: it takes that many rows from now on.
    fn fit_form(&mut self, height: f32, cx: &mut Context<Self>) {
        let rows = ((height + 8.0) / row_height()).ceil().max(2.0) as usize;
        if rows != self.comments.ui.form_rows && self.comments.form.is_some() {
            self.comments.ui.form_rows = rows;
            self.relay_comments(cx);
        }
    }

    /// The width the panel has for comments changed: wrap again.
    pub(super) fn comments_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = (width - 2.0 * CARD_LEFT).max(160.0);
        if (width.min(CARD_MAX) - self.comments.width.min(CARD_MAX)).abs() >= 1.0 {
            self.comments.width = width;
            if !self.comments.threads.is_empty() || self.comments.form.is_some() {
                self.relay_comments(cx);
            }
        } else {
            self.comments.width = width;
        }
    }
}

/// A line of code by its old and new number, how many lines the top of
/// the view is below it, and how far into that one.
pub(crate) type CodePlace = (Option<u32>, Option<u32>, usize, Pixels);

pub(super) fn row(
    ix: usize,
    i: usize,
    first: usize,
    look: &Look,
    left: Pixels,
    width: Pixels,
) -> AnyElement {
    let pal = look.pal;
    let row = div()
        .h(px(row_height()))
        .ml(left)
        .w(width)
        .flex_none()
        .relative()
        .bg(pal.surface_2)
        .text_size(px(TEXT_SIZE));
    let Some(shown) = &look.comments else {
        return row.into_any_element();
    };
    let r = &shown.laid.rows[i];
    let thread = r.thread.map(|t| &shown.laid.threads[t]);
    let comment = thread.zip(r.comment).map(|(t, c)| &t.comments[c]);
    let indent = match r.part {
        Part::Actions | Part::Error | Part::Progress { .. } => MORE_INDENT,
        Part::Form { .. } if r.reply && r.comment.is_none() => MORE_INDENT,
        _ if r.reply => REPLY_INDENT,
        _ => 0.0,
    };
    let x = px(CARD_LEFT + indent);
    let card_w = px(shown.card - indent);
    let id = |name: &'static str| ElementId::NamedInteger(name.into(), ix as u64);
    match r.part {
        Part::Head | Part::Text(_) | Part::Confirm | Part::Reactions => {
            let c = comment.expect("a card's row has its comment");
            let inner = match r.part {
                Part::Head => head(ix, r, c, thread.expect("it has a thread"), shown, look),
                Part::Reactions => {
                    let root = thread.expect("it has a thread").root().id;
                    reactions(ix, c, root, shown, look)
                }
                Part::Text(n) => {
                    let lines = shown.laid.texts.get(&c.id);
                    match lines.and_then(|l| l.get(n)) {
                        Some(line) => text::draw::selectable_line(
                            line,
                            &text_look(look),
                            text::draw::Selecting {
                                id: id("comment-line"),
                                order: text::select::order(
                                    text::select::Place::DiffComments,
                                    ix as u64,
                                ),
                                base: font(look.font.clone()),
                            },
                        ),
                        None => div(),
                    }
                }
                _ => {
                    let first = c.reply_to.is_none();
                    let (root, idc) = (thread.expect("it has a thread").root().id, c.id);
                    div()
                        .flex()
                        .items_center()
                        .h_full()
                        .gap(px(6.0))
                        .child(div().flex_1().text_size(px(12.0)).child(if first {
                            "Delete this thread, with its answers?"
                        } else {
                            "Delete this comment?"
                        }))
                        .child(
                            small_button(
                                id("cancel-delete"),
                                "cancel-delete".into(),
                                "Cancel",
                                look,
                                false,
                            )
                            .on_click(look.on(|p, cx| p.set_deleting(None, cx))),
                        )
                        .child(
                            small_button(
                                id("confirm-delete"),
                                "confirm-delete".into(),
                                "Delete",
                                look,
                                false,
                            )
                            .text_color(pal.removed)
                            .on_click(look.on(move |p, cx| p.delete(root, idc, cx))),
                        )
                }
            };
            // An opened resolved thread shows faded.
            let faded = thread.is_some_and(Thread::resolved);
            let row = row.child(card(r, x, card_w, look, inner).when(faded, |el| el.opacity(0.75)));
            match (r.part, thread) {
                (Part::Confirm, _) | (_, None) => row.into_any_element(),
                // Around the row, so the menu keeps its own text size.
                (_, Some(t)) => div()
                    .id(id("comment-menu"))
                    .child(row)
                    .context_menu(card_menu(t, c, look))
                    .into_any_element(),
            }
        }
        Part::Folded => {
            let t = thread.expect("it has a thread");
            let root = t.root();
            let rid = root.id;
            let first_line = root.body.split('\n').next().unwrap_or("");
            let summary = text::Line {
                kind: text::LineKind::Text {
                    heading: false,
                    marker: None,
                    hang: false,
                },
                spans: text::code_spans(first_line),
            };
            row.child(
                div()
                    .absolute()
                    .left(x)
                    .w(card_w)
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::BOLD)
                            .child("Resolved"),
                    )
                    .child(div().flex_none().child(format!("{}:", root.author)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(text::draw::line(
                                &summary,
                                &text::draw::Look {
                                    size: px(12.0),
                                    ..text_look(look)
                                },
                            )),
                    )
                    .child(
                        link(
                            id("show-thread"),
                            format!("show-thread:{rid}"),
                            "Show",
                            look,
                        )
                        .on_click(look.on(move |p, cx| p.set_shown(rid, true, cx))),
                    ),
            )
            .into_any_element()
        }
        Part::Actions => {
            let t = thread.expect("it has a thread");
            let root = t.root().id;
            let resolved = t.resolved();
            let busy = shown.busy.contains(&root);
            let panel = look.panel.clone();
            row.child(
                div()
                    .absolute()
                    .left(x)
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        small_button(id("reply"), format!("reply:{root}"), "Reply", look, false)
                            .on_click(move |_, window, cx| {
                                let _ = panel
                                    .update(cx, |p, cx| p.write(Writing::Reply(root), window, cx));
                            }),
                    )
                    .child(
                        small_button(
                            id("resolve"),
                            format!("resolve:{root}"),
                            if resolved { "Reopen" } else { "Resolve" },
                            look,
                            false,
                        )
                        .when(busy, |el| el.opacity(0.6))
                        .on_click(look.on(move |p, cx| p.resolve(root, !resolved, cx))),
                    )
                    .when(resolved, |el| {
                        el.child(
                            link(
                                id("hide-thread"),
                                format!("hide-thread:{root}"),
                                "Hide",
                                look,
                            )
                            .on_click(look.on(move |p, cx| p.set_shown(root, false, cx))),
                        )
                    }),
            )
            .into_any_element()
        }
        Part::Error => {
            let root = thread.map(|t| t.root().id).unwrap_or_default();
            let error = shown.errors.get(&root).cloned().unwrap_or_default();
            row.child(
                div()
                    .absolute()
                    .left(x)
                    .w(card_w)
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(12.0))
                    .text_color(pal.removed)
                    .child(div().flex_1().min_w_0().truncate().child(error)),
            )
            .into_any_element()
        }
        Part::Progress { k, n } => {
            // As the form: the first row that shows draws the card over
            // all of its rows.
            let row = div()
                .h(px(row_height()))
                .ml(left)
                .w(width)
                .flex_none()
                .relative();
            let root = thread.map(|t| t.root().id).unwrap_or_default();
            let Some(started) = shown.asking.get(&root).copied() else {
                return row.into_any_element();
            };
            if k > 0 && ix != first {
                return row.into_any_element();
            }
            let send = shown
                .agents
                .sends
                .iter()
                .find(|(r, _)| *r == root)
                .map(|(_, d)| d);
            let words = match send {
                Some(d) if d.status == Status::Blocked => {
                    format!("{} waits for you in {}.", d.kind.name(), d.host.name())
                }
                Some(d) => format!("{} is on it…", d.kind.name()),
                None => "Waiting for the answer…".to_string(),
            };
            let progress = crate::progress::card(
                ElementId::NamedInteger("agent-progress".into(), root),
                words,
                started,
                pal,
            );
            let stop = link(
                id("stop-waiting"),
                format!("stop-waiting:{root}"),
                "Stop waiting",
                look,
            )
            .on_click(look.on(move |p, cx| p.stop_waiting(root, cx)));
            row.child(
                div()
                    .absolute()
                    .top(px(-(k as f32) * row_height()))
                    .left_0()
                    .w(width)
                    .h(px(n as f32 * row_height()))
                    .bg(pal.surface_2),
            )
            .child(
                div()
                    .absolute()
                    .top(px(-(k as f32) * row_height() + 4.0))
                    .left(x)
                    .w(card_w.min(px(460.0)))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(progress)
                    .child(stop),
            )
            .into_any_element()
        }
        Part::Form { k, n } => {
            // Rows drawn later paint over earlier ones: the form's other
            // rows stay clear, and the one that draws it paints the
            // ground for all of them.
            let row = div()
                .h(px(row_height()))
                .ml(left)
                .w(width)
                .flex_none()
                .relative();
            if k > 0 && ix != first {
                return row.into_any_element();
            }
            let Some((input, sending, error)) = &shown.form else {
                return row.into_any_element();
            };
            let form = form(input, *sending, error.clone(), shown, look);
            row.child(
                div()
                    .absolute()
                    .top(px(-(k as f32) * row_height()))
                    .left_0()
                    .w(width)
                    .h(px(n as f32 * row_height()))
                    .bg(pal.surface_2),
            )
            .child(
                div()
                    .absolute()
                    .top(px(-(k as f32) * row_height() + 4.0))
                    .left(x)
                    .w(card_w)
                    .h(px(n as f32 * row_height() - 8.0))
                    .child(form),
            )
            .into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::with_suggestion;

    #[test]
    fn an_empty_field_takes_just_the_block() {
        assert_eq!(
            with_suggestion("", "let a = 1;"),
            "```suggestion\nlet a = 1;\n```"
        );
    }

    #[test]
    fn what_is_written_stays_over_the_block() {
        assert_eq!(
            with_suggestion("Try:\n", "x"),
            "Try:\n```suggestion\nx\n```"
        );
    }

    #[test]
    fn blank_text_is_no_text() {
        assert_eq!(with_suggestion("  ", "x"), "```suggestion\nx\n```");
    }
}
