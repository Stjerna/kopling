//! Find in the file: **⌘F** (Ctrl+F elsewhere) opens a bar over the
//! open file's code. Type a name, like a method or a variable, and every
//! place it shows is marked; the one you are on stands out. Enter or ↓
//! goes to the next, Shift+Enter or ↑ to the one before, Esc closes.
//!
//! It finds in the rows that show: the changes, or the whole file when
//! it shows whole. Lowercase finds any case; a capital letter makes
//! case count, as in most editors.
//!
//! - [`hits`] and friends: what matches, worked out without GPUI.
//! - The bar, on [`DiffPanel`]: its field, its count and its buttons.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::*;

use super::data::{Row, shown_text};
use super::{DiffPanel, row_height};
use crate::graph::FileNode;
use crate::keys::Close;
use crate::theme::Palette;
use crate::widgets::{icon_button, note as note_of, spot};

/// One place the text was found: its row in the diff's rows, and where
/// in the row's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub row: usize,
    pub range: Range<usize>,
}

/// Every place `query` shows in the code rows, in order. Case counts
/// only when `query` has a capital letter.
pub fn hits(rows: &[Row], query: &str) -> Vec<Hit> {
    if query.is_empty() {
        return Vec::new();
    }
    let fold = !query.chars().any(char::is_uppercase);
    rows.iter()
        .enumerate()
        .filter_map(|(i, r)| match r {
            Row::Code(code) => Some((i, code.text.as_str())),
            _ => None,
        })
        .flat_map(|(row, text)| {
            places(text, query, fold)
                .into_iter()
                .map(move |range| Hit { row, range })
        })
        .collect()
}

/// [`hits`] in a file's diff, before it has rows: the same places in the
/// same order. `row` counts only its code lines.
pub fn hits_in_diff(file: &FileNode, query: &str) -> Vec<Hit> {
    if query.is_empty() {
        return Vec::new();
    }
    let fold = !query.chars().any(char::is_uppercase);
    file.hunks
        .iter()
        .flat_map(|h| &h.lines)
        .enumerate()
        .flat_map(|(row, line)| {
            places(&shown_text(&line.content), query, fold)
                .into_iter()
                .map(move |range| Hit { row, range })
        })
        .collect()
}

/// Where `query` is in `text`, as byte ranges that don't overlap. With
/// `fold`, A to Z match a to z: other letters must match as they are,
/// so the byte ranges stay those of `text`.
fn places(text: &str, query: &str, fold: bool) -> Vec<Range<usize>> {
    let (t, q) = (text.as_bytes(), query.as_bytes());
    let same = |a: &[u8]| {
        if fold {
            a.eq_ignore_ascii_case(q)
        } else {
            a == q
        }
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= t.len() {
        if text.is_char_boundary(i) && same(&t[i..i + q.len()]) {
            out.push(i..i + q.len());
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

/// The first hit on row `row` or after it, or the first of all past the
/// last: where a search starts, from the row at the top.
pub fn first_from(hits: &[Hit], row: usize) -> usize {
    hits.iter().position(|h| h.row >= row).unwrap_or(0)
}

/// The next hit, or the one before, round from the end to the start.
pub fn step(at: usize, n: usize, forward: bool) -> usize {
    match (n, forward) {
        (0, _) => 0,
        (_, true) => (at + 1) % n,
        (_, false) => (at + n - 1) % n,
    }
}

/// What the bar says of the hits: "3 of 12", "No match", or nothing
/// before you type.
pub fn count(at: usize, n: usize, query: &str) -> String {
    match n {
        _ if query.is_empty() => String::new(),
        0 => "No match".into(),
        n => format!("{} of {n}", at.min(n - 1) + 1),
    }
}

/// The hits as the rows draw them: each row's, and the one you are on.
#[derive(Debug, Default)]
pub(crate) struct Lit {
    pub by_row: HashMap<usize, Vec<Range<usize>>>,
    pub at: Option<Hit>,
}

impl Lit {
    /// `at`: which of them you are on, if any.
    pub fn of(hits: &[Hit], at: Option<usize>) -> Lit {
        let mut by_row: HashMap<usize, Vec<Range<usize>>> = HashMap::new();
        for h in hits {
            by_row.entry(h.row).or_default().push(h.range.clone());
        }
        Lit {
            by_row,
            at: at.and_then(|at| hits.get(at)).cloned(),
        }
    }

    /// The marks on row `row`, each with whether it's the one you are on.
    pub fn on(&self, row: usize) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
        self.by_row.get(&row).into_iter().flatten().map(move |r| {
            let here = self
                .at
                .as_ref()
                .is_some_and(|a| a.row == row && a.range == *r);
            (r.clone(), here)
        })
    }
}

/// The marks' grounds: every hit, and the one you are on. The same in
/// both themes, as editors do.
pub(super) fn ground(here: bool) -> Hsla {
    if here {
        hsla(0.08, 0.95, 0.55, 0.65)
    } else {
        hsla(0.14, 0.95, 0.5, 0.3)
    }
}

/// The bar, while it shows.
pub(super) struct FindBar {
    query: Entity<InputState>,
    text: String,
    hits: Rc<Vec<Hit>>,
    pub(super) lit: Rc<Lit>,
    at: usize,
    /// The rows the hits are of. New rows find again.
    rows: Rc<Vec<Row>>,
    /// Gets the focus back when it closes.
    back: Option<FocusHandle>,
    _changes: Subscription,
}

impl DiffPanel {
    /// Opens the bar with the cursor in its field, or puts the cursor
    /// back there with its text selected, to type anew.
    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        if let Some(bar) = &self.find {
            bar.query.update(cx, |q, cx| {
                q.focus(window, cx);
                q.select_all(window, cx);
            });
            return;
        }
        let back = window.focused(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find in this file"));
        query.update(cx, |q, cx| q.focus(window, cx));
        let changes = cx.subscribe_in(&query, window, |this, _, e: &InputEvent, _, cx| match e {
            InputEvent::Change => this.search(cx),
            InputEvent::PressEnter { shift, .. } => this.find_step(!shift, cx),
            _ => {}
        });
        self.find = Some(FindBar {
            query,
            text: String::new(),
            hits: Rc::default(),
            lit: Rc::default(),
            at: 0,
            rows: self.body.rows.clone(),
            back,
            _changes: changes,
        });
        cx.notify();
    }

    /// Closes the bar, and gives the focus back.
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(bar) = self.find.take() {
            if let Some(back) = bar.back {
                window.focus(&back, cx);
            }
            cx.notify();
        }
    }

    /// Finds what the field has, from the row at the top, and goes to
    /// the first hit.
    fn search(&mut self, cx: &mut Context<Self>) {
        let top = self.top_row();
        let Some(bar) = &mut self.find else {
            return;
        };
        bar.text = bar.query.read(cx).value().to_string();
        bar.rows = self.body.rows.clone();
        let hits = hits(&bar.rows, &bar.text);
        bar.at = first_from(&hits, top);
        bar.lit = Rc::new(Lit::of(&hits, Some(bar.at)));
        bar.hits = Rc::new(hits);
        self.show_hit();
        cx.notify();
    }

    /// The rows changed, like a whole file that loaded: finds again in
    /// them, where you are, without moving.
    pub(super) fn find_again(&mut self) {
        let top = self.top_row();
        let Some(bar) = &mut self.find else {
            return;
        };
        if Rc::ptr_eq(&bar.rows, &self.body.rows) {
            return;
        }
        bar.rows = self.body.rows.clone();
        let hits = hits(&bar.rows, &bar.text);
        bar.at = first_from(&hits, top);
        bar.lit = Rc::new(Lit::of(&hits, Some(bar.at)));
        bar.hits = Rc::new(hits);
    }

    /// Goes to the next hit, or the one before.
    fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(bar) = &mut self.find else {
            return;
        };
        bar.at = step(bar.at, bar.hits.len(), forward);
        bar.lit = Rc::new(Lit::of(&bar.hits, Some(bar.at)));
        self.show_hit();
        cx.notify();
    }

    /// Scrolls the hit you are on to the middle.
    fn show_hit(&mut self) {
        let Some(row) = self
            .find
            .as_ref()
            .and_then(|b| b.hits.get(b.at))
            .map(|h| h.row)
        else {
            return;
        };
        self.show_row(row);
    }

    /// The diff's row at the top of the list: 0 while the sections show.
    pub(crate) fn top_row(&self) -> usize {
        // An offset is zero at the top, and goes down from there.
        let scrolled = -self.scroll.0.borrow().base_handle.offset().y.as_f32();
        let top = (scrolled / row_height()).floor().max(0.0) as usize;
        self.lines().row(top.saturating_sub(self.above()))
    }

    /// Scrolls row `row` to the middle of the list.
    pub(crate) fn show_row(&self, row: usize) {
        self.scroll
            .scroll_to_item_strict(self.above() + self.lines().of(row), ScrollStrategy::Center);
    }

    /// The rows it shows, for the page to find in.
    pub(crate) fn rows(&self) -> Rc<Vec<Row>> {
        self.body.rows.clone()
    }

    /// The marks of the page's find bar.
    pub(crate) fn set_lit(&mut self, lit: Option<Rc<Lit>>) {
        self.lit = lit;
    }

    /// The bar, over the code, while it shows.
    pub(crate) fn find_bar(&self, pal: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let label = count(find.at, find.hits.len(), &find.text);
        let none = !find.text.is_empty() && find.hits.is_empty();
        let panel = cx.entity().downgrade();
        Some(bar(
            &find.query,
            label,
            none,
            pal,
            Rc::new(move |ask, window, cx| {
                let _ = panel.update(cx, |p, cx| match ask {
                    Ask::Next => p.find_step(true, cx),
                    Ask::Previous => p.find_step(false, cx),
                    Ask::Close => p.close_find(window, cx),
                });
            }),
        ))
    }
}

/// What the bar's keys and buttons ask for.
#[derive(Clone, Copy)]
pub(crate) enum Ask {
    Next,
    Previous,
    Close,
}

/// Does what the bar asks for.
pub(crate) type OnAsk = Rc<dyn Fn(Ask, &mut Window, &mut App)>;

/// The bar: the field, `label` with the count, and its buttons. The
/// label is red with no match (`none`).
pub(crate) fn bar(
    query: &Entity<InputState>,
    label: String,
    none: bool,
    pal: Palette,
    on: OnAsk,
) -> AnyElement {
    let button = |id: &'static str, icon: &'static str, note: &'static str, ask: Ask| {
        let on = on.clone();
        icon_button(id, icon, pal.muted, pal)
            .tooltip(note_of(note, ""))
            .on_click(move |_, window, cx| on(ask, window, cx))
    };
    let (close, down, up) = (on.clone(), on.clone(), on.clone());
    let el = div()
        .id("find-in-file")
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px_3()
        .py_1()
        .border_b_1()
        .border_color(pal.border)
        .bg(pal.surface)
        // Esc closes the bar, not the file.
        .on_action(move |_: &Close, window, cx| close(Ask::Close, window, cx))
        // ↓ and ↑ step through the hits, not the cursor in the field.
        .capture_action(move |_: &MoveDown, window, cx| {
            down(Ask::Next, window, cx);
            cx.stop_propagation();
        })
        .capture_action(move |_: &MoveUp, window, cx| {
            up(Ask::Previous, window, cx);
            cx.stop_propagation();
        })
        .child(
            svg()
                .path("icons/search.svg")
                .size(px(14.0))
                .flex_none()
                .text_color(pal.muted),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(query).appearance(false)),
        )
        .child(
            div()
                .flex_none()
                .px_2()
                .text_size(px(12.0))
                .text_color(if none { pal.removed } else { pal.muted })
                .child(label),
        )
        .child(button(
            "find-previous",
            "icons/chevron-up.svg",
            "Previous (Shift+Enter)",
            Ask::Previous,
        ))
        .child(button(
            "find-next",
            "icons/chevron-down.svg",
            "Next (Enter)",
            Ask::Next,
        ))
        .child(button(
            "find-close",
            "icons/close.svg",
            "Close (Esc)",
            Ask::Close,
        ));
    spot(el, "find-in-file").into_any_element()
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::{Hit, Lit, count, first_from, hits, hits_in_diff, places, step};
    use crate::diff::data::{Code, LineKind, Row, rows};
    use crate::graph::{FileNode, Hunk, Line};

    fn code(text: &str) -> Row {
        Row::Code(Code {
            kind: LineKind::Context,
            old_no: Some(1),
            new_no: Some(1),
            text: text.into(),
            source: text.into(),
            colors: Vec::new(),
            changed: Vec::new(),
            quiet: false,
            hunk: 0,
        })
    }

    #[test]
    fn lowercase_finds_any_case() {
        let rows = vec![code("let userId = user_id();"), Row::Gap, code("USER")];
        let found = hits(&rows, "user");
        assert_eq!(
            found,
            vec![
                Hit {
                    row: 0,
                    range: 4..8
                },
                Hit {
                    row: 0,
                    range: 13..17
                },
                Hit {
                    row: 2,
                    range: 0..4
                },
            ]
        );
    }

    #[test]
    fn a_capital_makes_case_count() {
        let rows = vec![code("userId UserId")];
        assert_eq!(
            hits(&rows, "User"),
            vec![Hit {
                row: 0,
                range: 7..11
            }]
        );
    }

    #[test]
    fn only_code_rows_are_searched() {
        let rows = vec![Row::Gap, code("fn go()")];
        assert_eq!(
            hits(&rows, "go"),
            vec![Hit {
                row: 1,
                range: 3..5
            }]
        );
        assert!(hits(&rows, "").is_empty());
    }

    #[test]
    fn a_diff_has_the_hits_its_rows_have() {
        let line = |content: &str| Line {
            kind: LineKind::Added,
            old_no: None,
            new_no: Some(1),
            content: content.into(),
        };
        let hunk = |lines| Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: 2,
            lines,
        };
        let file = FileNode {
            hunks: vec![
                hunk(vec![line("\tgo(é, go)"), line("stop")]),
                hunk(vec![line(&format!("{}go", "x".repeat(20_000))), line("Go")]),
            ],
            ..FileNode::default()
        };
        let ranges = |hits: Vec<Hit>| hits.into_iter().map(|h| h.range).collect::<Vec<_>>();
        let of_rows = ranges(hits(&rows(&file), "go"));
        assert_eq!(of_rows.len(), 3, "the very long line is cut");
        assert_eq!(ranges(hits_in_diff(&file, "go")), of_rows);
        assert!(hits_in_diff(&file, "").is_empty());
    }

    #[test]
    fn hits_do_not_overlap_and_keep_byte_places() {
        assert_eq!(places("aaaa", "aa", true), vec![0..2, 2..4]);
        // "é" is two bytes: the hit after it starts at byte 3.
        assert_eq!(places("é ab", "ab", true), vec![3..5]);
        assert_eq!(places("É", "é", true), Vec::<Range<usize>>::new());
    }

    #[test]
    fn steps_go_round() {
        assert_eq!(step(2, 3, true), 0);
        assert_eq!(step(0, 3, false), 2);
        assert_eq!(step(0, 0, true), 0);
    }

    #[test]
    fn a_search_starts_at_the_top_row() {
        let found = vec![
            Hit {
                row: 2,
                range: 0..1,
            },
            Hit {
                row: 9,
                range: 0..1,
            },
        ];
        assert_eq!(first_from(&found, 5), 1);
        assert_eq!(first_from(&found, 0), 0);
        // Past the last, it starts over.
        assert_eq!(first_from(&found, 10), 0);
    }

    #[test]
    fn the_count_reads_well() {
        assert_eq!(count(0, 0, ""), "");
        assert_eq!(count(0, 0, "x"), "No match");
        assert_eq!(count(2, 12, "x"), "3 of 12");
    }

    #[test]
    fn the_hit_you_are_on_stands_out() {
        let found = vec![
            Hit {
                row: 1,
                range: 0..2,
            },
            Hit {
                row: 1,
                range: 4..6,
            },
        ];
        let lit = Lit::of(&found, Some(1));
        assert_eq!(
            lit.on(1).collect::<Vec<_>>(),
            vec![(0..2, false), (4..6, true)]
        );
        assert_eq!(lit.on(0).count(), 0);
    }
}
