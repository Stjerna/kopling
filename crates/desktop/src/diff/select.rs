//! Selecting code in the diff panel. The panel draws only the rows on
//! screen, so it keeps its own selection, over the rows' data, not the
//! window's: a copy of 200 lines takes them all.
//!
//! A [`Caret`] is a place in a row: its index in the panel's rows and a
//! byte of the line as it shows (`Code::text`). The copy is the code as
//! it is in the file: tabs as tabs, without line numbers or signs,
//! without hunk headers and comments.
//!
//! All plain Rust, with tests. The panel finds the caret under the
//! mouse with the text system, for the row under it only.

use std::ops::Range;

use super::data::{LineKind, Row, Side};

/// A place in the rows: before byte `col` of row `row`'s text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Caret {
    pub row: usize,
    pub col: usize,
}

/// What a drag picks: letters, or whole words or lines, as a double or
/// triple click starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Char,
    Word,
    Line,
}

/// The selected code: from where the press was to where the mouse is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    pub anchor: Caret,
    pub head: Caret,
    pub unit: Unit,
    /// Side by side, the half it is in: it takes that half's code only.
    pub side: Option<Side>,
}

impl Selection {
    /// A press at `at` in `rows`, the `clicks`th in a row: 2 picks a
    /// word, 3 the line.
    pub fn press(rows: &[Row], at: Caret, clicks: usize) -> Selection {
        let unit = match clicks {
            2 => Unit::Word,
            n if n >= 3 => Unit::Line,
            _ => Unit::Char,
        };
        Selection {
            anchor: at,
            head: at,
            unit,
            side: None,
        }
        .snapped(rows)
    }

    /// The same, in one half of side by side.
    pub fn on(self, side: Option<Side>) -> Selection {
        Selection { side, ..self }
    }

    /// Whether it can take code from `row`: not from the other half.
    fn takes(&self, row: Option<&Row>) -> bool {
        match (self.side, row) {
            (Some(Side::Old), Some(Row::Code(code))) => code.kind != LineKind::Added,
            (Some(Side::New), Some(Row::Code(code))) => code.kind != LineKind::Removed,
            _ => true,
        }
    }

    /// The mouse moved to `at`, or a Shift+click there.
    pub fn drag(self, rows: &[Row], at: Caret) -> Selection {
        Selection { head: at, ..self }.snapped(rows)
    }

    /// Its two ends in order, grown to whole words or lines.
    pub fn span(&self, rows: &[Row]) -> (Caret, Caret) {
        let (a, b) = if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        };
        match self.unit {
            Unit::Char => (a, b),
            Unit::Word => {
                let start = word_at(text(rows, a.row), a.col).start;
                let end = word_at(text(rows, b.row), b.col).end;
                (Caret { col: start, ..a }, Caret { col: end, ..b })
            }
            Unit::Line => (
                Caret { col: 0, ..a },
                Caret {
                    col: text(rows, b.row).len(),
                    ..b
                },
            ),
        }
    }

    /// Whether it selects nothing: a click, not a drag.
    pub fn is_empty(&self, rows: &[Row]) -> bool {
        let (a, b) = self.span(rows);
        a == b
    }

    /// The bytes of row `row`'s text it selects, and whether it goes on
    /// past the end of the line, to the next. `None` for a row outside.
    pub fn in_row(&self, rows: &[Row], row: usize) -> Option<(Range<usize>, bool)> {
        let (a, b) = self.span(rows);
        if row < a.row || row > b.row || a == b || !self.takes(rows.get(row)) {
            return None;
        }
        let len = text(rows, row).len();
        let start = if row == a.row { a.col.min(len) } else { 0 };
        let end = if row == b.row { b.col.min(len) } else { len };
        Some((start..end, row < b.row))
    }

    /// Ends on character boundaries of their rows.
    fn snapped(mut self, rows: &[Row]) -> Selection {
        self.anchor = snap(rows, self.anchor);
        self.head = snap(rows, self.head);
        self
    }
}

/// `at`, on its row, at a character's start.
fn snap(rows: &[Row], at: Caret) -> Caret {
    let text = text(rows, at.row);
    let mut col = at.col.min(text.len());
    while !text.is_char_boundary(col) {
        col -= 1;
    }
    Caret { col, ..at }
}

/// The text a row shows: a line of code, or none.
fn text(rows: &[Row], row: usize) -> &str {
    match rows.get(row) {
        Some(Row::Code(code)) => &code.text,
        _ => "",
    }
}

/// The text the selection copies: each code row's part of it, as it
/// is in the file, one line each. Removed and added lines both, in the
/// order they show.
pub fn copied(rows: &[Row], selection: &Selection) -> String {
    let (a, b) = selection.span(rows);
    let mut lines = Vec::new();
    for row in a.row..=b.row.min(rows.len().saturating_sub(1)) {
        let Some(Row::Code(code)) = rows.get(row) else {
            continue;
        };
        let Some((range, _)) = selection.in_row(rows, row) else {
            continue;
        };
        let raw = source_range(&code.source, &code.text, range);
        lines.push(&code.source[raw]);
    }
    lines.join("\n")
}

/// Where `shown`, bytes of a line as it shows, is in `source`, the line
/// as it is in the file. A tab shows as spaces: a range that starts in
/// them takes the tab, and so does one that ends in them. A cut line's
/// `…` stands for the rest.
pub fn source_range(source: &str, shown: &str, range: Range<usize>) -> Range<usize> {
    // The byte in `shown` where each character of `source` starts, as
    // `data::shown` lays them out.
    let mut starts: Vec<(usize, usize)> = Vec::with_capacity(source.len() + 1);
    let mut at = 0;
    let mut column = 0;
    let tab = super::data::tab();
    for (i, c) in source.char_indices() {
        if at >= shown.len() || shown[at..].starts_with('…') && at + '…'.len_utf8() == shown.len()
        {
            // The cut: the rest of the line is the `…`.
            starts.push((i, at));
            at = shown.len();
            break;
        }
        starts.push((i, at));
        match c {
            '\t' => {
                let spaces = tab - column % tab;
                at += spaces;
                column += spaces;
            }
            '\u{2028}' | '\u{2029}' => {
                at += 1;
                column += 1;
            }
            c if c.is_control() => {}
            c => {
                at += c.len_utf8();
                column += 1;
            }
        }
    }
    let end_at = at.max(shown.len());
    let start = starts
        .iter()
        .rev()
        .find(|(_, s)| *s <= range.start)
        .map_or(0, |(i, _)| *i);
    let end = if range.end >= end_at {
        source.len()
    } else {
        starts
            .iter()
            .find(|(_, s)| *s >= range.end)
            .map_or(source.len(), |(i, _)| *i)
    };
    start..end.max(start)
}

/// The word at byte `col` of `text`, as a double click picks it: a
/// name, a run of spaces, or one other character.
pub fn word_at(text: &str, col: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let mut col = col.min(text.len());
    while !text.is_char_boundary(col) {
        col -= 1;
    }
    // At the end, the character before.
    if col == text.len() {
        col = text[..col].char_indices().last().map_or(0, |(i, _)| i);
    }
    let kind = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let here = text[col..].chars().next().map_or(2, kind);
    if here == 2 {
        let len = text[col..].chars().next().map_or(0, char::len_utf8);
        return col..col + len;
    }
    let start = text[..col]
        .char_indices()
        .rev()
        .take_while(|(_, c)| kind(*c) == here)
        .last()
        .map_or(col, |(i, _)| i);
    let end = text[col..]
        .char_indices()
        .find(|(_, c)| kind(*c) != here)
        .map_or(text.len(), |(i, _)| col + i);
    start..end
}

/// The row at `y`, pixels down from the top of the list's content, of
/// `count` rows `row` tall after `above` rows of sections. Above the
/// first row it is the first; below the last, the last.
pub fn row_at(y: f32, row: f32, above: usize, count: usize) -> usize {
    let ix = (y / row).floor().max(0.0) as usize;
    ix.saturating_sub(above).min(count.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::data::{Code, LineKind};

    fn code(source: &str) -> Row {
        let (text, colors) = super::super::data::shown(source, &[]);
        Row::Code(Code {
            kind: LineKind::Context,
            old_no: Some(1),
            new_no: Some(1),
            text,
            source: source.to_string(),
            colors,
            changed: Vec::new(),
            quiet: false,
            hunk: 0,
        })
    }

    fn at(row: usize, col: usize) -> Caret {
        Caret { row, col }
    }

    #[test]
    fn a_drag_on_one_line_copies_its_part() {
        let rows = vec![code("let a = 1;")];
        let s = Selection::press(&rows, at(0, 4), 1).drag(&rows, at(0, 9));
        assert_eq!(copied(&rows, &s), "a = 1");
    }

    #[test]
    fn a_drag_backwards_copies_the_same() {
        let rows = vec![code("let a = 1;")];
        let s = Selection::press(&rows, at(0, 9), 1).drag(&rows, at(0, 4));
        assert_eq!(copied(&rows, &s), "a = 1");
    }

    #[test]
    fn a_copy_skips_headers_and_comments_and_keeps_both_sides() {
        let rows = vec![
            Row::Hunk {
                from: 1,
                to: 2,
                hunk: 0,
            },
            code("old line"),
            code("new line"),
            Row::Comment(0),
            code("after"),
        ];
        let s = Selection::press(&rows, at(0, 0), 1).drag(&rows, at(4, 3));
        assert_eq!(copied(&rows, &s), "old line\nnew line\naft");
    }

    #[test]
    fn tabs_copy_as_tabs() {
        let rows = vec![code("\tif x {"), code("\t\treturn;")];
        // The second line shows as 16 spaces, then `return;`.
        let s = Selection::press(&rows, at(0, 0), 1).drag(&rows, at(1, 23));
        assert_eq!(copied(&rows, &s), "\tif x {\n\t\treturn;");
    }

    #[test]
    fn a_range_inside_a_tab_takes_the_tab() {
        let shown = "        x";
        assert_eq!(source_range("\tx", shown, 3..9), 0..2);
        assert_eq!(source_range("\tx", shown, 0..3), 0..1);
        assert_eq!(source_range("\tx", shown, 8..9), 1..2);
    }

    #[test]
    fn wide_letters_and_emoji_map_back() {
        let rows = vec![code("a😀é b")];
        let Row::Code(c) = &rows[0] else { panic!() };
        let start = c.text.find('é').unwrap();
        let s = Selection::press(&rows, at(0, start), 1).drag(&rows, at(0, c.text.len()));
        assert_eq!(copied(&rows, &s), "é b");
    }

    #[test]
    fn a_caret_inside_a_letter_goes_to_its_start() {
        let rows = vec![code("😀x")];
        let s = Selection::press(&rows, at(0, 2), 1);
        assert_eq!(s.anchor.col, 0);
    }

    #[test]
    fn a_cut_line_copies_whole() {
        let long = "x".repeat(2100);
        let rows = vec![code(&long)];
        let s = Selection::press(&rows, at(0, 0), 3);
        assert_eq!(copied(&rows, &s).len(), 2100);
    }

    #[test]
    fn a_double_click_picks_a_word_and_a_drag_grows_by_words() {
        let rows = vec![code("let total_sum = a + b;")];
        let s = Selection::press(&rows, at(0, 6), 2);
        assert_eq!(copied(&rows, &s), "total_sum");
        let s = s.drag(&rows, at(0, 16));
        assert_eq!(copied(&rows, &s), "total_sum = a");
    }

    #[test]
    fn a_triple_click_picks_the_line() {
        let rows = vec![code("  one();"), code("two();")];
        let s = Selection::press(&rows, at(0, 3), 3);
        assert_eq!(copied(&rows, &s), "  one();");
        let s = s.drag(&rows, at(1, 1));
        assert_eq!(copied(&rows, &s), "  one();\ntwo();");
    }

    #[test]
    fn words_are_names_spaces_or_one_mark() {
        assert_eq!(word_at("a.b_c(d)", 3), 2..5);
        assert_eq!(word_at("a.b_c(d)", 1), 1..2);
        assert_eq!(word_at("x   y", 2), 1..4);
        assert_eq!(word_at("abc", 3), 0..3);
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn a_click_selects_nothing() {
        let rows = vec![code("abc")];
        let s = Selection::press(&rows, at(0, 1), 1);
        assert!(s.is_empty(&rows));
        assert_eq!(s.in_row(&rows, 0), None);
    }

    #[test]
    fn rows_say_what_they_select_and_if_it_goes_on() {
        let rows = vec![code("abc"), code("def"), code("ghi")];
        let s = Selection::press(&rows, at(0, 1), 1).drag(&rows, at(2, 2));
        assert_eq!(s.in_row(&rows, 0), Some((1..3, true)));
        assert_eq!(s.in_row(&rows, 1), Some((0..3, true)));
        assert_eq!(s.in_row(&rows, 2), Some((0..2, false)));
        assert_eq!(s.in_row(&rows, 3), None);
    }

    #[test]
    fn the_row_under_the_mouse() {
        // Two rows of sections, then five of code, 21 px each.
        assert_eq!(row_at(0.0, 21.0, 2, 5), 0);
        assert_eq!(row_at(42.0, 21.0, 2, 5), 0);
        assert_eq!(row_at(64.0, 21.0, 2, 5), 1);
        assert_eq!(row_at(5000.0, 21.0, 2, 5), 4);
    }
}
