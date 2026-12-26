//! Side by side: which rows share a line. The panel's rows stay as they
//! are, one after another: comments, find, jumps and the selection count
//! in them. This only says on which line of the list each row shows, and
//! what is on a line. No GPUI.
//!
//! - An unchanged line of code shows in both halves.
//! - A run of removed lines and the added lines right after it pair up,
//!   first with first. The longer run's rest has nothing beside it.
//! - Comments, findings and notes take the full width, under the pair
//!   that has their line. Headers take the full width too.

use super::data::{LineKind, Row, Side};

/// What a line of the list shows: rows, by their index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// A row over the full width.
    Full(usize),
    /// Old code on the left, and new code on the right.
    Pair(Option<usize>, Option<usize>),
}

impl Line {
    /// The row that stands for the line.
    fn first(self) -> usize {
        match self {
            Line::Full(row) => row,
            Line::Pair(old, new) => old.or(new).unwrap_or(0),
        }
    }

    /// The row of code on `side`.
    fn on(self, side: Side) -> Option<usize> {
        match (self, side) {
            (Line::Full(_), _) => None,
            (Line::Pair(old, _), Side::Old) => old,
            (Line::Pair(_, new), Side::New) => new,
        }
    }
}

/// The lines of the list, from the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lines {
    /// One row on each line: this many.
    Unified(usize),
    Split {
        lines: Vec<Line>,
        /// Each row's line.
        of: Vec<usize>,
    },
}

impl Lines {
    pub fn unified(rows: &[Row]) -> Lines {
        Lines::Unified(rows.len())
    }

    pub fn split(rows: &[Row]) -> Lines {
        let mut out = Vec::with_capacity(rows.len());
        // Changed lines on their way, each with what is under it.
        let mut old: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut new: Vec<(usize, Vec<usize>)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            match row {
                Row::Code(code) if code.kind == LineKind::Removed => {
                    // Removed lines after added ones: another change.
                    if !new.is_empty() {
                        pair_up(&mut old, &mut new, &mut out);
                    }
                    old.push((i, Vec::new()));
                }
                Row::Code(code) if code.kind == LineKind::Added => new.push((i, Vec::new())),
                Row::Finding(_) | Row::Comment(_) | Row::Note { .. } => {
                    match new.last_mut().or(old.last_mut()) {
                        Some((_, under)) => under.push(i),
                        None => out.push(Line::Full(i)),
                    }
                }
                _ => {
                    pair_up(&mut old, &mut new, &mut out);
                    out.push(match row {
                        Row::Code(_) => Line::Pair(Some(i), Some(i)),
                        _ => Line::Full(i),
                    });
                }
            }
        }
        pair_up(&mut old, &mut new, &mut out);
        let mut of = vec![0; rows.len()];
        for (at, line) in out.iter().enumerate() {
            match *line {
                Line::Full(row) => of[row] = at,
                Line::Pair(a, b) => a.into_iter().chain(b).for_each(|row| of[row] = at),
            }
        }
        Lines::Split { lines: out, of }
    }

    pub fn is_split(&self) -> bool {
        matches!(self, Lines::Split { .. })
    }

    /// Whether line `at` is code, side by side.
    #[cfg(test)]
    pub fn is_pair(&self, at: usize) -> bool {
        matches!(self.get(at), Some(Line::Pair(..)))
    }

    /// How many lines there are.
    pub fn len(&self) -> usize {
        match self {
            Lines::Unified(n) => *n,
            Lines::Split { lines, .. } => lines.len(),
        }
    }

    /// What line `at` shows.
    pub fn get(&self, at: usize) -> Option<Line> {
        match self {
            Lines::Unified(n) => (at < *n).then_some(Line::Full(at)),
            Lines::Split { lines, .. } => lines.get(at).copied(),
        }
    }

    /// The line row `row` shows on.
    pub fn of(&self, row: usize) -> usize {
        match self {
            Lines::Unified(_) => row,
            Lines::Split { of, .. } => of.get(row).copied().unwrap_or(0),
        }
    }

    /// The row that stands for line `at`, or the last line's past the
    /// end.
    pub fn row(&self, at: usize) -> usize {
        match self {
            Lines::Unified(_) => at,
            Lines::Split { lines, .. } => lines.get(at).or(lines.last()).map_or(0, |l| l.first()),
        }
    }

    /// The row of code on `side` at line `at`, or the nearest one above
    /// it, and whether it is on that line. For the mouse: it may be over
    /// a line with no code on that side.
    pub fn row_on(&self, at: usize, side: Side) -> Option<(usize, bool)> {
        let Lines::Split { lines, .. } = self else {
            return Some((at, true));
        };
        let upto = lines.get(..=at).unwrap_or(lines);
        upto.iter()
            .enumerate()
            .rev()
            .find_map(|(i, line)| Some((line.on(side)?, i == at)))
    }
}

/// Puts the changed lines so far side by side, each pair with what is
/// under its lines.
fn pair_up(
    old: &mut Vec<(usize, Vec<usize>)>,
    new: &mut Vec<(usize, Vec<usize>)>,
    out: &mut Vec<Line>,
) {
    let (mut a, mut b) = (old.drain(..), new.drain(..));
    loop {
        let (left, right) = (a.next(), b.next());
        if left.is_none() && right.is_none() {
            return;
        }
        out.push(Line::Pair(
            left.as_ref().map(|(row, _)| *row),
            right.as_ref().map(|(row, _)| *row),
        ));
        let under = left.into_iter().chain(right).flat_map(|(_, under)| under);
        out.extend(under.map(Line::Full));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::data::Code;

    /// Rows from letters: ` ` unchanged, `-` removed, `+` added, `h` a
    /// header, `c` a comment.
    fn rows(kinds: &str) -> Vec<Row> {
        let code = |kind| Row::Code(Code::new(kind, None, None, "x", &[]));
        kinds
            .chars()
            .map(|k| match k {
                '-' => code(LineKind::Removed),
                '+' => code(LineKind::Added),
                ' ' => code(LineKind::Context),
                'c' => Row::Comment(0),
                _ => Row::Gap,
            })
            .collect()
    }

    /// The lines, like `0|2` for a pair and `1` for a full one.
    fn told(kinds: &str) -> Vec<String> {
        let lines = Lines::split(&rows(kinds));
        let no = |r: Option<usize>| r.map_or(String::new(), |r| r.to_string());
        (0..lines.len())
            .filter_map(|i| lines.get(i))
            .map(|l| match l {
                Line::Full(row) => row.to_string(),
                Line::Pair(a, b) => format!("{}|{}", no(a), no(b)),
            })
            .collect()
    }

    #[test]
    fn removed_and_added_lines_sit_side_by_side() {
        assert_eq!(told("h --++ "), ["0", "1|1", "2|4", "3|5", "6|6"]);
    }

    #[test]
    fn the_longer_run_has_nothing_beside_its_rest() {
        assert_eq!(told("--+"), ["0|2", "1|"]);
        assert_eq!(told("-++"), ["0|1", "|2"]);
        assert_eq!(told("++"), ["|0", "|1"]);
    }

    #[test]
    fn removed_lines_after_added_ones_start_another_change() {
        assert_eq!(told("-+-+"), ["0|1", "2|3"]);
        assert_eq!(told("+-"), ["|0", "1|"]);
    }

    #[test]
    fn comments_go_under_the_pair_of_their_line() {
        // Two on the first removed line, one on the second added line.
        assert_eq!(told("-cc-++c "), ["0|4", "1", "2", "3|5", "6", "7|7"]);
        // On an unchanged line, before a change.
        assert_eq!(told(" c-+"), ["0|0", "1", "2|3"]);
    }

    #[test]
    fn every_row_knows_its_line_and_back() {
        for kinds in ["h --++ ", "-cc-++c h +-", "", "+++", " c-+"] {
            let rows = rows(kinds);
            let lines = Lines::split(&rows);
            for row in 0..rows.len() {
                let at = lines.of(row);
                let here = match lines.get(at).expect("a line") {
                    Line::Full(r) => r == row,
                    Line::Pair(a, b) => a == Some(row) || b == Some(row),
                };
                assert!(here, "row {row} of {kinds:?}");
                assert_eq!(lines.of(lines.row(at)), at);
            }
        }
    }

    #[test]
    fn the_mouse_finds_the_nearest_code_above_on_its_side() {
        let lines = Lines::split(&rows(" -c++"));
        // 0|0, 1|3, comment 2, |4
        assert_eq!(lines.row_on(1, Side::Old), Some((1, true)));
        assert_eq!(lines.row_on(3, Side::New), Some((4, true)));
        assert_eq!(lines.row_on(3, Side::Old), Some((1, false)));
        assert_eq!(lines.row_on(2, Side::New), Some((3, false)));
        assert_eq!(lines.row_on(99, Side::New), Some((4, false)));
        assert_eq!(Lines::split(&rows("h+")).row_on(1, Side::Old), None);
    }

    #[test]
    fn unified_has_one_row_on_each_line() {
        let lines = Lines::unified(&rows("h-+"));
        assert_eq!(lines.len(), 3);
        assert_eq!(lines.get(2), Some(Line::Full(2)));
        assert_eq!(lines.get(3), None);
        assert_eq!((lines.of(2), lines.row(2)), (2, 2));
    }
}
