//! The rows the diff panel shows, from a file in the graph, and the
//! whole file as `/api/snippets` sends it.
//!
//! Only `serde`, `std` and `crate::graph` (and `serde_json` in its
//! tests), so `crates/cli/tests/server.rs` can take this file in as a
//! module, next to `graph.rs` as its `graph`, and read a real server's
//! answers into it.

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::Deserialize;

pub use crate::graph::{FileNode, Hunk, HunkKind, Line, LineKind, Span};

/// A tab reaches to the next column that divides by this. **Tab width**
/// in Settings sets it.
static TAB: AtomicUsize = AtomicUsize::new(8);

pub fn tab() -> usize {
    TAB.load(Ordering::Relaxed)
}

/// Lines worked out from now on have tabs of `columns`.
pub fn set_tab(columns: usize) {
    TAB.store(columns.max(1), Ordering::Relaxed);
}

/// A line shows this many characters. The rest is cut: a minified file's
/// one line can be megabytes, and laying that out would freeze the panel.
const MAX_CHARS: usize = 2000;

/// `/api/snippets?whole=true`: the whole file, as one block. An empty
/// file has no block.
#[derive(Debug, Clone, Deserialize)]
pub struct Snippets {
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Block {
    pub lines: Vec<WholeLine>,
}

/// One line of the whole file. Line `n` is at index `n - 1`. In
/// excerpts around some lines, `no` is its number and `hit` says it is
/// one of those lines.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WholeLine {
    #[serde(default)]
    pub no: u32,
    pub content: String,
    pub spans: Vec<Span>,
    #[serde(default)]
    pub hit: bool,
}

impl Snippets {
    /// The file's lines, in order.
    pub fn lines(self) -> Vec<WholeLine> {
        self.blocks
            .into_iter()
            .next()
            .map_or(Vec::new(), |b| b.lines)
    }
}

/// What a colored stretch is. The theme gives the highlight names their
/// colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Keyword,
    Function,
    Type,
    String,
    Number,
    Comment,
    Property,
    Parameter,
    Attribute,
    Punctuation,
    Emphasis,
    Strong,
}

impl Syntax {
    /// `None` for a name with no color of its own, like `variable`.
    pub fn of(name: &str) -> Option<Syntax> {
        use Syntax::*;
        Some(match name {
            "variable.member" => Property,
            "variable.parameter" => Parameter,
            "variable.builtin" => Keyword,
            "text.emphasis" => Emphasis,
            "text.strong" => Strong,
            _ => match name.split('.').next()? {
                "keyword" => Keyword,
                "function" => Function,
                // Grammars mark capitalized names as constructors; most
                // are types.
                "type" | "module" | "constructor" => Type,
                "string" | "escape" => String,
                "number" | "boolean" | "constant" => Number,
                "comment" => Comment,
                "property" => Property,
                "attribute" | "label" | "tag" => Attribute,
                "operator" | "punctuation" => Punctuation,
                _ => return None,
            },
        })
    }
}

/// One row of the panel. Every row is as tall as the next, so the panel
/// only has to draw the ones on screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// Room between two hunks.
    Gap,
    /// A hunk's header: the first and last line it covers in the new
    /// file, or in the old one for a deleted file.
    Hunk {
        from: u32,
        to: u32,
        /// Which hunk, for its note in `FileNode::hunk_notes`.
        hunk: usize,
    },
    /// Where a block of the hunk moved to or came from: its note's
    /// `moves[at]`.
    Move {
        hunk: usize,
        at: usize,
    },
    Code(Code),
    /// Lines of the file the diff hides, between hunk `after` and hunk
    /// `before`: `None` for the file's start or end. Its buttons show
    /// more of them (`expand.rs`).
    Hidden {
        after: Option<usize>,
        before: Option<usize>,
        lines: u32,
    },
    /// An error or warning under the added line it is on: the file's
    /// `findings[i]`.
    Finding(usize),
    /// A row of the line comments under the code row before it: the
    /// panel's comment rows' `[i]` (`comments/rows.rs`).
    Comment(usize),
    /// A row of a step's note under its line: the panel's notes' `[i]`,
    /// and which of its rows (`part`), as a long note takes several.
    Note {
        i: usize,
        part: usize,
    },
}

/// Which side of the diff a line number counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// A line of code, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Code {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    /// The line as it shows: see [`shown`].
    pub text: String,
    /// The line as it is in the file, with its tabs: what a copy takes.
    pub source: String,
    /// The colored stretches of `text`, as byte ranges: in order, apart
    /// from each other, and on character boundaries.
    pub colors: Vec<(Range<usize>, Syntax)>,
    /// The parts of `text` that changed, when only parts of it did: see
    /// `words.rs`.
    pub changed: Vec<Range<usize>>,
    /// In a hunk that only moves, renames or reformats: it shows faded.
    pub quiet: bool,
    /// The hunk it is in, by its index in the file, for a quiet hunk
    /// to brighten as a whole under the mouse.
    pub hunk: usize,
}

impl Code {
    pub(crate) fn new(
        kind: LineKind,
        old_no: Option<u32>,
        new_no: Option<u32>,
        content: &str,
        spans: &[Span],
    ) -> Code {
        let (text, colors) = shown(content, spans);
        Code {
            kind,
            old_no,
            new_no,
            text,
            source: content.to_string(),
            colors,
            changed: Vec::new(),
            quiet: false,
            hunk: 0,
        }
    }

    /// Its number on `side`.
    pub fn no(&self, side: Side) -> Option<u32> {
        match side {
            Side::Old => self.old_no,
            Side::New => self.new_no,
        }
    }
}

impl Row {
    /// How wide the row's text is, in columns of a fixed-width font. A
    /// rough count, to find the widest row.
    pub fn columns(&self) -> usize {
        match self {
            Row::Code(code) => code.text.chars().map(columns_of).sum(),
            Row::Gap
            | Row::Hidden { .. }
            | Row::Hunk { .. }
            | Row::Move { .. }
            | Row::Finding(_)
            | Row::Comment(_)
            | Row::Note { .. } => 0,
        }
    }
}

/// East Asian letters and emoji take two columns. Close enough.
fn columns_of(c: char) -> usize {
    let wide = matches!(
        c,
        '\u{1100}'..='\u{115f}'
            | '\u{2e80}'..='\u{a4cf}'
            | '\u{ac00}'..='\u{d7a3}'
            | '\u{f900}'..='\u{faff}'
            | '\u{fe30}'..='\u{fe4f}'
            | '\u{ff00}'..='\u{ff60}'
            | '\u{ffe0}'..='\u{ffe6}'
            | '\u{1f300}'..='\u{1faff}'
            | '\u{20000}'..='\u{3fffd}'
    );
    if wide { 2 } else { 1 }
}

/// The text of [`shown`] alone. Most lines show as they are.
pub fn shown_text(content: &str) -> std::borrow::Cow<'_, str> {
    let plain = content.len() <= MAX_CHARS && content.bytes().all(|b| (0x20..0x7f).contains(&b));
    match plain {
        true => content.into(),
        false => shown(content, &[]).0.into(),
    }
}

/// A line as it shows, and its colors as byte ranges of that text.
///
/// - Span columns count UTF-16 units. A `é` is one unit but two bytes,
///   and an emoji is two units and four bytes, so they are turned into
///   byte offsets here. A column inside an emoji goes to its start.
/// - A tab becomes spaces up to the next tab stop.
/// - Other control characters, like a stray carriage return, go: they
///   draw as boxes, or break the row in two.
/// - A very long line is cut, and ends in `…`.
pub fn shown(content: &str, spans: &[Span]) -> (String, Vec<(Range<usize>, Syntax)>) {
    shown_with(content, spans, tab())
}

/// [`shown`], with tabs of `tab` columns.
fn shown_with(content: &str, spans: &[Span], tab: usize) -> (String, Vec<(Range<usize>, Syntax)>) {
    let mut text = String::with_capacity(content.len());
    // The byte in `text` where each UTF-16 unit of `content` starts.
    let mut at: Vec<usize> = Vec::with_capacity(content.len() + 1);
    let mut column = 0;
    let mut cut = false;
    for c in content.chars() {
        if column >= MAX_CHARS {
            cut = true;
            break;
        }
        at.extend(std::iter::repeat_n(text.len(), c.len_utf16()));
        match c {
            '\t' => {
                let spaces = tab - column % tab;
                text.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            }
            '\u{2028}' | '\u{2029}' => {
                text.push(' ');
                column += 1;
            }
            c if c.is_control() => {}
            c => {
                text.push(c);
                column += 1;
            }
        }
    }
    let end = text.len();
    let byte = |unit: u32| at.get(unit as usize).copied().unwrap_or(end);

    let mut colors: Vec<(Range<usize>, Syntax)> = Vec::with_capacity(spans.len());
    let mut sorted: Vec<&Span> = spans.iter().collect();
    sorted.sort_by_key(|s| s.0);
    for Span(from, to, name) in sorted {
        let Some(syntax) = Syntax::of(name) else {
            continue;
        };
        // After the stretch before it, so no two overlap.
        let last = colors.last().map_or(0, |(r, _)| r.end);
        let range = byte(*from).max(last)..byte(*to);
        if range.start < range.end {
            colors.push((range, syntax));
        }
    }
    if cut {
        text.push('…');
    }
    (text, colors)
}

/// The rows of a file's diff: each hunk under its header and where its
/// lines moved, with a gap between two hunks. A hunk that only moves,
/// renames or reformats has quiet lines.
pub fn rows(file: &FileNode) -> Vec<Row> {
    let mut rows = Vec::new();
    for i in 0..file.hunks.len() {
        if i > 0 {
            rows.push(Row::Gap);
        }
        push_hunk(file, i, &mut rows);
    }
    with_findings(file, rows)
}

/// Hunk `i` under its header, and where its lines moved.
pub(crate) fn push_hunk(file: &FileNode, i: usize, rows: &mut Vec<Row>) {
    let hunk = &file.hunks[i];
    // A deleted file has no new lines: its header counts the old ones,
    // not "Lines 0–0".
    let (start, lines) = if file.new_path.is_none() {
        (hunk.old_start, hunk.old_lines)
    } else {
        (hunk.new_start, hunk.new_lines)
    };
    rows.push(Row::Hunk {
        from: start,
        to: start + lines.saturating_sub(1),
        hunk: i,
    });
    let note = file.hunk_notes.get(i);
    let moves = note.map_or(0, |n| n.moves.len());
    rows.extend((0..moves).map(|at| Row::Move { hunk: i, at }));
    let quiet = note.is_some_and(|n| n.kind != HunkKind::NewLogic);
    let start = rows.len();
    rows.extend(hunk_rows(file, i).map(|mut row| {
        if let Row::Code(code) = &mut row {
            code.quiet = quiet;
            code.hunk = i;
        }
        row
    }));
    super::words::mark(&mut rows[start..]);
}

/// `rows` with no findings, while they are switched off.
pub fn without_findings(mut rows: Vec<Row>) -> Vec<Row> {
    rows.retain(|r| !matches!(r, Row::Finding(_)));
    rows
}

/// `rows`, with each of the file's findings under the added line it is
/// on.
pub(crate) fn with_findings(file: &FileNode, rows: Vec<Row>) -> Vec<Row> {
    if file.findings.is_empty() {
        return rows;
    }
    let mut out = Vec::with_capacity(rows.len() + file.findings.len());
    for row in rows {
        let line = match &row {
            Row::Code(code) if code.kind == LineKind::Added => code.new_no,
            _ => None,
        };
        out.push(row);
        if let Some(line) = line {
            out.extend(
                (0..file.findings.len())
                    .filter(|&i| file.findings[i].line == line)
                    .map(Row::Finding),
            );
        }
    }
    out
}

/// How many characters of a note go on one row.
pub const NOTE_CHARS: usize = 90;

/// A note's text in rows of at most `width` characters, broken between
/// words. A folded note keeps its first row, with "…" when there is more.
pub fn note_parts(text: &str, width: usize, folded: bool) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let fits = line.is_empty() || line.chars().count() + 1 + word.chars().count() <= width;
        if !fits {
            parts.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() || parts.is_empty() {
        parts.push(line);
    }
    if folded && parts.len() > 1 {
        parts.truncate(1);
        parts[0].push_str(" …");
    }
    parts
}

/// `rows`, with each note (by its line and side, and its number of
/// rows) under the code row of its line. A note on a line that doesn't
/// show is left out.
pub fn with_notes(rows: Vec<Row>, notes: &[(u32, bool, usize)]) -> Vec<Row> {
    if notes.is_empty() {
        return rows;
    }
    let mut out = Vec::with_capacity(rows.len() + notes.len());
    for row in rows {
        let at = match &row {
            Row::Code(c) => Some((c.kind, c.old_no, c.new_no)),
            _ => None,
        };
        out.push(row);
        let Some((kind, old_no, new_no)) = at else {
            continue;
        };
        for (i, &(line, old, parts)) in notes.iter().enumerate() {
            let here = if old {
                kind != LineKind::Added && old_no == Some(line)
            } else {
                kind != LineKind::Removed && new_no == Some(line)
            };
            if here {
                out.extend((0..parts).map(|part| Row::Note { i, part }));
            }
        }
    }
    out
}

/// A hunk's lines, with their colors.
pub(crate) fn hunk_rows(file: &FileNode, i: usize) -> impl Iterator<Item = Row> + '_ {
    let colors = file.highlights.get(i);
    file.hunks[i]
        .lines
        .iter()
        .enumerate()
        .map(move |(j, line)| {
            let spans = colors.and_then(|c| c.get(j)).map_or(&[][..], Vec::as_slice);
            Row::Code(Code::new(
                line.kind,
                line.old_no,
                line.new_no,
                &line.content,
                spans,
            ))
        })
}

/// Every line of the file, with the diff's lines in place of the ones it
/// changed, so removed lines show too. `lines` is the file as it is now.
pub fn whole_rows(lines: &[WholeLine], file: &FileNode) -> Vec<Row> {
    let mut rows = Vec::with_capacity(lines.len());
    // The next line of the new file to show, and how far the old file's
    // numbers are ahead of the new one's outside the hunks.
    let mut next: u32 = 1;
    let mut ahead: i64 = 0;
    let plain = |rows: &mut Vec<Row>, next: &mut u32, until: u32, ahead: i64| {
        while *next <= until.min(lines.len() as u32) {
            let line = &lines[*next as usize - 1];
            let old_no = u32::try_from(*next as i64 + ahead).ok();
            rows.push(Row::Code(Code::new(
                LineKind::Context,
                old_no,
                Some(*next),
                &line.content,
                &line.spans,
            )));
            *next += 1;
        }
    };
    for (i, hunk) in file.hunks.iter().enumerate() {
        // A side with no lines starts at the line before it, as in git.
        let old_start = hunk.old_start + u32::from(hunk.old_lines == 0);
        let new_start = hunk.new_start + u32::from(hunk.new_lines == 0);
        plain(&mut rows, &mut next, new_start.saturating_sub(1), ahead);
        let start = rows.len();
        rows.extend(hunk_rows(file, i));
        super::words::mark(&mut rows[start..]);
        next = next.max(new_start + hunk.new_lines);
        ahead = (old_start + hunk.old_lines) as i64 - (new_start + hunk.new_lines) as i64;
    }
    plain(&mut rows, &mut next, u32::MAX, ahead);
    with_findings(file, rows)
}

/// Excerpts of a file outside the diff, as `/api/snippets?lines=` sends
/// them: each block under a header, with a gap between two. The header
/// is a `Row::Hunk` whose `hunk` is the block's index: the panel says
/// what the block's marked lines use there. Lines count on the new side.
pub fn snippet_rows(blocks: &[Block]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let (Some(first), Some(last)) = (block.lines.first(), block.lines.last()) else {
            continue;
        };
        if !rows.is_empty() {
            rows.push(Row::Gap);
        }
        rows.push(Row::Hunk {
            from: first.no,
            to: last.no,
            hunk: i,
        });
        rows.extend(block.lines.iter().map(|l| {
            Row::Code(Code::new(
                LineKind::Context,
                None,
                Some(l.no),
                &l.content,
                &l.spans,
            ))
        }));
    }
    rows
}

/// The code rows from `start` to `end` on `side`: the first changed one,
/// else the first. `None` when the rows have none of those lines.
pub fn find_span(rows: &[Row], side: Side, start: u32, end: u32) -> Option<usize> {
    let within = |row: &Row| match row {
        Row::Code(code) => code.no(side).is_some_and(|n| n >= start && n <= end),
        _ => false,
    };
    let changed = |row: &Row| matches!(row, Row::Code(code) if code.kind != LineKind::Context);
    rows.iter()
        .position(|r| within(r) && changed(r))
        .or_else(|| rows.iter().position(within))
}

/// The code rows of `lines` on `side`, when every one of them shows.
/// `None` when one is missing, or `lines` is empty.
pub fn find_lines(rows: &[Row], side: Side, lines: &[u32]) -> Option<Vec<usize>> {
    let found: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| match row {
            Row::Code(code) if code.no(side).is_some_and(|n| lines.contains(&n)) => Some(i),
            _ => None,
        })
        .collect();
    let all = lines.iter().all(|l| {
        found
            .iter()
            .any(|&i| matches!(&rows[i], Row::Code(c) if c.no(side) == Some(*l)))
    });
    (all && !found.is_empty()).then_some(found)
}

/// The row with the widest text: the panel measures it to know how far
/// it scrolls sideways.
pub fn widest(rows: &[Row]) -> Option<usize> {
    // The first of the widest, so the answer doesn't jump around.
    let width = rows.iter().map(Row::columns).max()?;
    rows.iter().position(|r| r.columns() == width)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(from: u32, to: u32, name: &str) -> Span {
        Span(from, to, name.to_string())
    }

    /// The text each color covers.
    fn colored<'a>(text: &'a str, colors: &[(Range<usize>, Syntax)]) -> Vec<(&'a str, Syntax)> {
        colors.iter().map(|(r, s)| (&text[r.clone()], *s)).collect()
    }

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>, content: &str) -> Line {
        Line {
            kind,
            old_no,
            new_no,
            content: content.to_string(),
        }
    }

    fn file(hunks: Vec<Hunk>) -> FileNode {
        FileNode {
            status: "modified".into(),
            old_path: Some("a.rs".into()),
            new_path: Some("a.rs".into()),
            language: Some("rust".into()),
            hunks,
            ..FileNode::default()
        }
    }

    /// What a row says, like `3 4 +text`.
    fn told(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Gap => "gap".to_string(),
                Row::Hidden { lines, .. } => format!("hidden {lines}"),
                Row::Hunk { from, to, .. } => format!("lines {from}-{to}"),
                Row::Move { at, .. } => format!("move {at}"),
                Row::Comment(i) => format!("comment {i}"),
                Row::Finding(i) => format!("finding {i}"),
                Row::Note { i, part } => format!("note {i}.{part}"),
                Row::Code(c) => {
                    let no = |n: Option<u32>| n.map_or("-".to_string(), |n| n.to_string());
                    let sign = match c.kind {
                        LineKind::Context => ' ',
                        LineKind::Added => '+',
                        LineKind::Removed => '-',
                    };
                    format!("{} {} {sign}{}", no(c.old_no), no(c.new_no), c.text)
                }
            })
            .collect()
    }

    #[test]
    fn a_tab_is_as_wide_as_set() {
        assert_eq!(shown_with("\tx", &[], 4).0, "    x");
        assert_eq!(shown_with("ab\tx", &[], 4).0, "ab  x");
        assert_eq!(shown_with("\tx", &[], 1).0, " x");
    }

    #[test]
    fn findings_sit_under_their_added_line() {
        let finding = |line: u32| crate::graph::Finding {
            line,
            end_line: line,
            severity: "error".into(),
            message: "m".into(),
            source: None,
            code: None,
        };
        let mut f = file(vec![Hunk {
            old_start: 1,
            old_lines: 2,
            new_start: 1,
            new_lines: 2,
            lines: vec![
                line(LineKind::Context, Some(1), Some(1), "a"),
                line(LineKind::Removed, Some(2), None, "b"),
                line(LineKind::Added, None, Some(2), "c"),
            ],
        }]);
        // On the context line 1: not the change's, so not shown.
        f.findings = vec![finding(1), finding(2), finding(2)];
        assert_eq!(
            told(&rows(&f)),
            [
                "lines 1-2",
                "1 1  a",
                "2 - -b",
                "- 2 +c",
                "finding 1",
                "finding 2"
            ]
        );
    }

    #[test]
    fn notes_sit_under_their_line_on_their_side() {
        let f = file(vec![Hunk {
            old_start: 1,
            old_lines: 2,
            new_start: 1,
            new_lines: 2,
            lines: vec![
                line(LineKind::Context, Some(1), Some(1), "a"),
                line(LineKind::Removed, Some(2), None, "b"),
                line(LineKind::Added, None, Some(2), "c"),
            ],
        }]);
        // New line 2, old line 2 (two rows), and new line 9: not shown.
        let notes = [(2, false, 1), (2, true, 2), (9, false, 1)];
        assert_eq!(
            told(&with_notes(rows(&f), &notes)),
            [
                "lines 1-2",
                "1 1  a",
                "2 - -b",
                "note 1.0",
                "note 1.1",
                "- 2 +c",
                "note 0.0",
            ]
        );
    }

    #[test]
    fn a_note_breaks_between_words() {
        assert_eq!(note_parts("one two three", 7, false), ["one two", "three"]);
        assert_eq!(note_parts("one two three", 7, true), ["one two …"]);
        assert_eq!(note_parts("short", 7, true), ["short"]);
        assert_eq!(note_parts("", 7, false), [""]);
        // A word longer than a row gets a row of its own.
        assert_eq!(
            note_parts("a verylongword b", 5, false),
            ["a", "verylongword", "b"]
        );
    }

    #[test]
    fn span_columns_count_utf16_units_not_bytes() {
        // In UTF-16: `é` is 1 unit, `→` is 1, `👍` is 2. In bytes: 2, 3, 4.
        let content = "let s = \"é→👍\"; // ok";
        let spans = [
            span(0, 3, "keyword"),
            span(8, 14, "string"),
            span(16, 21, "comment"),
        ];
        let (text, colors) = shown(content, &spans);
        assert_eq!(text, content);
        assert_eq!(
            colored(&text, &colors),
            [
                ("let", Syntax::Keyword),
                ("\"é→👍\"", Syntax::String),
                ("// ok", Syntax::Comment),
            ]
        );
    }

    #[test]
    fn every_column_of_any_line_is_a_character_boundary() {
        // Slicing a string off a boundary panics, so try them all, past
        // the end and inside the emoji too.
        let content = "a\té👍\r日本語 → z";
        let units = content.encode_utf16().count() as u32;
        for from in 0..units + 3 {
            for to in from..units + 3 {
                let (text, colors) = shown(content, &[span(from, to, "string")]);
                for (range, _) in &colors {
                    assert!(text.is_char_boundary(range.start), "{from}..{to}");
                    assert!(text.is_char_boundary(range.end), "{from}..{to}");
                    assert!(range.end <= text.len());
                }
            }
        }
    }

    #[test]
    fn a_column_inside_an_emoji_goes_to_its_start() {
        // `👍` is units 1 and 2.
        let (text, colors) = shown("a👍b", &[span(0, 2, "string"), span(2, 4, "number")]);
        assert_eq!(
            colored(&text, &colors),
            [("a", Syntax::String), ("👍b", Syntax::Number)]
        );
    }

    #[test]
    fn a_tab_reaches_the_next_tab_stop_and_colors_follow() {
        let (text, colors) = shown(
            "\tif x {\t// why",
            &[span(1, 3, "keyword"), span(8, 14, "comment")],
        );
        assert_eq!(text, "        if x {  // why");
        assert_eq!(
            colored(&text, &colors),
            [("if", Syntax::Keyword), ("// why", Syntax::Comment)]
        );
    }

    #[test]
    fn control_characters_go() {
        let (text, colors) = shown("a\rb\u{c}c\u{2028}d\r", &[span(2, 3, "string")]);
        assert_eq!(text, "abc d");
        assert_eq!(colored(&text, &colors), [("b", Syntax::String)]);
    }

    #[test]
    fn spans_out_of_order_or_on_top_of_each_other_stay_apart() {
        let spans = [
            span(4, 9, "string"),
            span(0, 6, "keyword"),
            span(2, 3, "number"),
            span(9, 9, "comment"),
            span(7, 5, "comment"),
        ];
        let (text, colors) = shown("0123456789", &spans);
        assert_eq!(
            colored(&text, &colors),
            [("012345", Syntax::Keyword), ("678", Syntax::String)]
        );
    }

    #[test]
    fn a_name_with_no_color_leaves_no_stretch() {
        let (_, colors) = shown("let x = y;", &[span(4, 5, "variable"), span(8, 9, "nope")]);
        assert_eq!(colors, []);
    }

    #[test]
    fn a_very_long_line_is_cut() {
        let content = "x".repeat(MAX_CHARS + 500);
        let spans = [
            span(0, 10, "keyword"),
            span(MAX_CHARS as u32 - 5, MAX_CHARS as u32 + 5, "string"),
        ];
        let (text, colors) = shown(&content, &spans);
        assert_eq!(text.chars().count(), MAX_CHARS + 1);
        assert!(text.ends_with('…'));
        assert_eq!(colors[1].0, MAX_CHARS - 5..MAX_CHARS);
    }

    #[test]
    fn highlight_names_get_the_web_uis_colors() {
        for (name, syntax) in [
            ("keyword", Some(Syntax::Keyword)),
            ("function.method", Some(Syntax::Function)),
            ("type.builtin", Some(Syntax::Type)),
            ("constructor", Some(Syntax::Type)),
            ("module", Some(Syntax::Type)),
            ("string.special", Some(Syntax::String)),
            ("escape", Some(Syntax::String)),
            ("constant.builtin", Some(Syntax::Number)),
            ("boolean", Some(Syntax::Number)),
            ("comment", Some(Syntax::Comment)),
            ("property", Some(Syntax::Property)),
            ("variable.member", Some(Syntax::Property)),
            ("variable.parameter", Some(Syntax::Parameter)),
            ("variable.builtin", Some(Syntax::Keyword)),
            ("variable", None),
            ("tag", Some(Syntax::Attribute)),
            ("punctuation.bracket", Some(Syntax::Punctuation)),
            ("operator", Some(Syntax::Punctuation)),
            ("text.strong", Some(Syntax::Strong)),
            ("text.emphasis", Some(Syntax::Emphasis)),
            ("text", None),
            ("", None),
        ] {
            assert_eq!(Syntax::of(name), syntax, "{name}");
        }
    }

    /// Lines 2 and 3 of 5 become one, and a line comes in after 5.
    fn two_hunks() -> FileNode {
        use LineKind::*;
        let mut file = file(vec![
            Hunk {
                old_start: 1,
                old_lines: 4,
                new_start: 1,
                new_lines: 3,
                lines: vec![
                    line(Context, Some(1), Some(1), "one"),
                    line(Removed, Some(2), None, "two"),
                    line(Removed, Some(3), None, "three"),
                    line(Added, None, Some(2), "2 and 3"),
                    line(Context, Some(4), Some(3), "four"),
                ],
            },
            Hunk {
                old_start: 9,
                old_lines: 0,
                new_start: 9,
                new_lines: 1,
                lines: vec![line(Added, None, Some(9), "nine")],
            },
        ]);
        file.highlights = vec![
            vec![vec![], vec![], vec![], vec![span(0, 1, "number")], vec![]],
            vec![vec![span(0, 4, "keyword")]],
        ];
        file
    }

    #[test]
    fn each_hunk_sits_under_its_header_with_a_gap_between() {
        let file = two_hunks();
        let rows = rows(&file);
        assert_eq!(
            told(&rows),
            [
                "lines 1-3",
                "1 1  one",
                "2 - -two",
                "3 - -three",
                "- 2 +2 and 3",
                "4 3  four",
                "gap",
                "lines 9-9",
                "- 9 +nine",
            ]
        );
        let Row::Code(added) = &rows[4] else {
            panic!("not code");
        };
        assert_eq!(colored(&added.text, &added.colors), [("2", Syntax::Number)]);
        let Row::Code(nine) = &rows[8] else {
            panic!("not code");
        };
        assert_eq!(
            colored(&nine.text, &nine.colors),
            [("nine", Syntax::Keyword)]
        );
    }

    #[test]
    fn a_hunk_that_only_removes_lines_covers_one_line() {
        let hunk = Hunk {
            old_start: 3,
            old_lines: 2,
            new_start: 2,
            new_lines: 0,
            lines: vec![
                line(LineKind::Removed, Some(3), None, "a"),
                line(LineKind::Removed, Some(4), None, "b"),
            ],
        };
        assert_eq!(told(&rows(&file(vec![hunk])))[0], "lines 2-2");
    }

    #[test]
    fn a_deleted_files_header_counts_its_old_lines() {
        let mut gone = file(vec![Hunk {
            old_start: 1,
            old_lines: 2,
            new_start: 0,
            new_lines: 0,
            lines: vec![
                line(LineKind::Removed, Some(1), None, "a"),
                line(LineKind::Removed, Some(2), None, "b"),
            ],
        }]);
        gone.new_path = None;
        assert_eq!(told(&rows(&gone))[0], "lines 1-2");
    }

    #[test]
    fn the_whole_file_shows_the_diff_in_place_and_counts_both_sides() {
        let file = two_hunks();
        // The new file: 9 lines.
        let lines: Vec<WholeLine> = [
            "one",
            "2 and 3",
            "four",
            "five",
            "six",
            "seven",
            "eight",
            "eight more",
            "nine",
        ]
        .iter()
        .enumerate()
        .map(|(i, content)| WholeLine {
            no: 0,
            hit: false,
            content: content.to_string(),
            // Line 5, "six", has a color.
            spans: if i == 4 {
                vec![span(0, 3, "string")]
            } else {
                vec![]
            },
        })
        .collect();
        let rows = whole_rows(&lines, &file);
        assert_eq!(
            told(&rows),
            [
                "1 1  one",
                "2 - -two",
                "3 - -three",
                "- 2 +2 and 3",
                "4 3  four",
                // The old file is one line ahead from here to the next hunk.
                "5 4  five",
                "6 5  six",
                "7 6  seven",
                "8 7  eight",
                "9 8  eight more",
                "- 9 +nine",
            ]
        );
        let Row::Code(six) = &rows[6] else {
            panic!("not code");
        };
        assert_eq!(colored(&six.text, &six.colors), [("six", Syntax::String)]);
    }

    #[test]
    fn the_whole_file_goes_on_after_the_last_hunk() {
        // Git says a hunk with no new lines starts at the line before it.
        let file = file(vec![Hunk {
            old_start: 2,
            old_lines: 1,
            new_start: 1,
            new_lines: 0,
            lines: vec![line(LineKind::Removed, Some(2), None, "gone")],
        }]);
        let lines: Vec<WholeLine> = ["a", "b", "c"]
            .iter()
            .map(|c| WholeLine {
                content: c.to_string(),
                ..Default::default()
            })
            .collect();
        assert_eq!(
            told(&whole_rows(&lines, &file)),
            ["1 1  a", "2 - -gone", "3 2  b", "4 3  c"]
        );
    }

    #[test]
    fn the_whole_of_a_new_file_is_its_one_hunk() {
        use LineKind::*;
        let mut file = file(vec![Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: 2,
            lines: vec![
                line(Added, None, Some(1), "a"),
                line(Added, None, Some(2), "b"),
            ],
        }]);
        file.old_path = None;
        let lines: Vec<WholeLine> = ["a", "b"]
            .iter()
            .map(|c| WholeLine {
                content: c.to_string(),
                ..Default::default()
            })
            .collect();
        assert_eq!(told(&whole_rows(&lines, &file)), ["- 1 +a", "- 2 +b"]);
        assert_eq!(told(&whole_rows(&[], &file)), ["- 1 +a", "- 2 +b"]);
    }

    #[test]
    fn the_widest_row_is_found_with_wide_letters_as_two() {
        let code = |text: &str| Row::Code(Code::new(LineKind::Context, None, None, text, &[]));
        let rows = [
            Row::Hunk {
                from: 1,
                to: 2,
                hunk: 0,
            },
            code("12345678"),
            code("日本語のテ"),
            code("abc"),
            code("1234567890"),
        ];
        assert_eq!(widest(&rows), Some(2));
        assert_eq!(widest(&[]), None);
    }

    #[test]
    fn a_hunks_moves_follow_its_header_and_quiet_hunks_have_quiet_lines() {
        use crate::graph::{HunkNote, Move, MoveWay};
        let mut file = two_hunks();
        file.hunk_notes = vec![
            HunkNote {
                kind: HunkKind::Moved,
                rename: None,
                moves: vec![Move {
                    way: MoveWay::To,
                    lines: vec![2, 3],
                    path: "b.rs".into(),
                    there: vec![1, 2],
                }],
            },
            HunkNote {
                kind: HunkKind::NewLogic,
                rename: None,
                moves: vec![],
            },
        ];
        let rows = rows(&file);
        assert_eq!(&told(&rows)[..3], ["lines 1-3", "move 0", "1 1  one"]);
        let quiet: Vec<bool> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Code(c) => Some(c.quiet),
                _ => None,
            })
            .collect();
        assert_eq!(quiet, [true, true, true, true, true, false]);
        assert_eq!(
            rows[8],
            Row::Hunk {
                from: 9,
                to: 9,
                hunk: 1
            }
        );
    }

    #[test]
    fn lines_are_found_on_their_side() {
        let rows = rows(&two_hunks());
        // Old lines 2 to 3 were removed: the first changed row.
        assert_eq!(find_span(&rows, Side::Old, 2, 3), Some(2));
        // New lines 1 to 3: line 2 is the first changed one.
        assert_eq!(find_span(&rows, Side::New, 1, 3), Some(4));
        assert_eq!(find_span(&rows, Side::New, 1, 1), Some(1));
        assert_eq!(find_span(&rows, Side::New, 5, 8), None);
        assert_eq!(find_lines(&rows, Side::New, &[2, 3]), Some(vec![4, 5]));
        assert_eq!(find_lines(&rows, Side::New, &[2, 5]), None);
        assert_eq!(find_lines(&rows, Side::New, &[]), None);
    }

    #[test]
    fn files_with_nothing_to_show_say_why() {
        let plain = file(vec![]);
        assert_eq!(plain.note(), Some("No line changes"));
        let binary = FileNode {
            binary: true,
            ..plain.clone()
        };
        assert_eq!(binary.note(), Some("Binary file. No text diff to show."));
        assert!(!binary.has_whole());
        let deleted = FileNode {
            new_path: None,
            ..two_hunks()
        };
        assert_eq!(deleted.note(), None);
        assert!(!deleted.has_whole());
        assert_eq!(deleted.path(), "a.rs");
        let moved = FileNode {
            old_path: Some("old/a.rs".into()),
            ..two_hunks()
        };
        assert_eq!(moved.renamed_from(), Some("old/a.rs"));
        assert_eq!(two_hunks().renamed_from(), None);
        assert!(two_hunks().has_whole());
    }

    #[test]
    fn the_whole_file_reads_in() {
        let whole = r#"{"path": "a.rs", "blocks": [{"lines": [
            {"no": 1, "content": "fn a() {}", "spans": [[0, 2, "keyword"]], "hit": false}
        ]}]}"#;
        let snippets: Snippets = serde_json::from_str(whole).unwrap();
        assert_eq!(snippets.lines()[0].spans, [span(0, 2, "keyword")]);
        let empty: Snippets = serde_json::from_str(r#"{"path": "a.rs", "blocks": []}"#).unwrap();
        assert!(empty.lines().is_empty());
    }

    #[test]
    fn excerpts_are_blocks_under_their_lines() {
        let snippets: Snippets = serde_json::from_str(
            r#"{"path": "a.rs", "blocks": [
                {"lines": [
                    {"no": 1, "content": "use b;", "spans": [], "hit": true},
                    {"no": 2, "content": "", "spans": []}
                ]},
                {"lines": [{"no": 9, "content": "b();", "spans": [], "hit": true}]}
            ]}"#,
        )
        .unwrap();
        assert!(snippets.blocks[0].lines[0].hit);
        assert!(!snippets.blocks[0].lines[1].hit);
        let rows = snippet_rows(&snippets.blocks);
        assert_eq!(
            told(&rows),
            [
                "lines 1-2",
                "- 1  use b;",
                "- 2  ",
                "gap",
                "lines 9-9",
                "- 9  b();"
            ]
        );
        assert!(matches!(rows[4], Row::Hunk { hunk: 1, .. }));
        assert!(snippet_rows(&[]).is_empty());
    }
}
