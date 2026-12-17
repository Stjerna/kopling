//! The lines the diff hides around its hunks. A row stands for each run
//! of them, with buttons that show 20 more above or below, or all. No
//! GPUI.

use std::collections::HashMap;

use super::data::{self, Code, FileNode, Hunk, LineKind, Row, WholeLine};

/// How many lines one click shows.
pub const STEP: u32 = 20;

/// Which lines of a hidden run a click shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The next lines below the hunk over the run.
    Down,
    /// The lines just above the hunk under the run.
    Up,
    All,
}

/// How many lines show around each hunk, past the diff's own, by hunk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Expand {
    above: HashMap<usize, u32>,
    below: HashMap<usize, u32>,
}

impl Expand {
    /// Shows more of the run between hunk `after` and hunk `before`.
    pub fn more(&mut self, after: Option<usize>, before: Option<usize>, way: Way) {
        let (side, hunk, n) = match (way, after, before) {
            (Way::Down, Some(h), _) => (&mut self.below, h, STEP),
            (Way::Up, _, Some(h)) => (&mut self.above, h, STEP),
            (Way::All, _, Some(h)) => (&mut self.above, h, u32::MAX),
            (Way::All, Some(h), None) => (&mut self.below, h, u32::MAX),
            _ => return,
        };
        let shown = side.entry(hunk).or_default();
        *shown = shown.saturating_add(n);
    }

    fn above(&self, hunk: usize) -> u32 {
        self.above.get(&hunk).copied().unwrap_or(0)
    }

    fn below(&self, hunk: usize) -> u32 {
        self.below.get(&hunk).copied().unwrap_or(0)
    }
}

/// A hunk's lines on the new side, from `first` up to `end`, and how far
/// the old file's numbers are ahead of the new one's after it.
fn bounds(hunk: &Hunk) -> (u32, u32, i64) {
    // A side with no lines starts at the line before it, as in git.
    let old_start = hunk.old_start + u32::from(hunk.old_lines == 0);
    let first = hunk.new_start + u32::from(hunk.new_lines == 0);
    let end = first + hunk.new_lines;
    (first, end, (old_start + hunk.old_lines) as i64 - end as i64)
}

/// The rows of a file's diff, with the lines `expand` shows around its
/// hunks, and a `Row::Hidden` for each run of lines still hidden. `lines`
/// is the file as it is now: until it loads, no more lines show, and the
/// run after the last hunk isn't known.
pub fn rows(file: &FileNode, lines: Option<&[WholeLine]>, expand: &Expand) -> Vec<Row> {
    let mut rows = Vec::new();
    // Lines `from` up to `to`, as context, `ahead` on the old side.
    let context = |rows: &mut Vec<Row>, from: u32, to: u32, ahead: i64| {
        let Some(lines) = lines else {
            return;
        };
        for no in from..to {
            let Some(line) = lines.get(no as usize - 1) else {
                break;
            };
            rows.push(Row::Code(Code::new(
                LineKind::Context,
                u32::try_from(no as i64 + ahead).ok(),
                Some(no),
                &line.content,
                &line.spans,
            )));
        }
    };
    let loaded = lines.is_some();
    // The first line after the hunk before, and its old side's lead.
    let mut next = 1;
    let mut ahead = 0;
    for (i, hunk) in file.hunks.iter().enumerate() {
        let (first, end, after) = bounds(hunk);
        let run = first.saturating_sub(next);
        let prev = i.checked_sub(1);
        let (down, up) = match loaded {
            true => {
                let down = prev.map_or(0, |p| expand.below(p)).min(run);
                (down, expand.above(i).min(run - down))
            }
            false => (0, 0),
        };
        context(&mut rows, next, next + down, ahead);
        let left = run - down - up;
        if left > 0 {
            rows.push(Row::Hidden {
                after: prev,
                before: Some(i),
                lines: left,
            });
        } else if run == 0 && i > 0 {
            // Two hunks back to back: apart, as before.
            rows.push(Row::Gap);
        }
        context(&mut rows, first - up, first, ahead);
        data::push_hunk(file, i, &mut rows);
        next = next.max(end);
        ahead = after;
    }
    if let (Some(all), Some(last)) = (lines, file.hunks.len().checked_sub(1)) {
        let run = (all.len() as u32 + 1).saturating_sub(next);
        let down = expand.below(last).min(run);
        context(&mut rows, next, next + down, ahead);
        if run > down {
            rows.push(Row::Hidden {
                after: Some(last),
                before: None,
                lines: run - down,
            });
        }
    }
    data::with_findings(file, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::data::Line;

    fn whole(n: u32) -> Vec<WholeLine> {
        (1..=n)
            .map(|no| WholeLine {
                no,
                content: format!("line {no}"),
                spans: Vec::new(),
                hit: false,
            })
            .collect()
    }

    /// Hunk at new line `at`: one line changed, no context.
    fn changed(at: u32) -> Hunk {
        let line = |kind, old_no, new_no| Line {
            kind,
            old_no,
            new_no,
            content: format!("changed {at}"),
        };
        Hunk {
            old_start: at,
            old_lines: 1,
            new_start: at,
            new_lines: 1,
            lines: vec![
                line(LineKind::Removed, Some(at), None),
                line(LineKind::Added, None, Some(at)),
            ],
        }
    }

    fn file(hunks: Vec<Hunk>) -> FileNode {
        FileNode {
            status: "modified".into(),
            old_path: Some("a.rs".into()),
            new_path: Some("a.rs".into()),
            hunks,
            ..FileNode::default()
        }
    }

    /// What each row is: `hidden 9`, `lines 10-10`, a context line's new
    /// number, or `+` and `-`.
    fn told(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Hidden { lines, .. } => format!("hidden {lines}"),
                Row::Hunk { from, to, .. } => format!("lines {from}-{to}"),
                Row::Gap => "gap".into(),
                Row::Code(c) => match c.kind {
                    LineKind::Context => format!(
                        "{}:{}",
                        c.old_no.unwrap_or_default(),
                        c.new_no.unwrap_or_default()
                    ),
                    LineKind::Added => "+".into(),
                    LineKind::Removed => "-".into(),
                },
                _ => "other".into(),
            })
            .collect()
    }

    #[test]
    fn before_the_file_loads_runs_between_hunks_show_their_size() {
        let file = file(vec![changed(10), changed(40)]);
        let rows = rows(&file, None, &Expand::default());
        assert_eq!(
            told(&rows),
            [
                "hidden 9",
                "lines 10-10",
                "-",
                "+",
                "hidden 29",
                "lines 40-40",
                "-",
                "+"
            ]
        );
        assert_eq!(
            rows[4],
            Row::Hidden {
                after: Some(0),
                before: Some(1),
                lines: 29
            }
        );
    }

    #[test]
    fn up_and_down_show_lines_and_the_run_shrinks() {
        let file = file(vec![changed(10), changed(40)]);
        let lines = whole(50);
        let mut expand = Expand::default();
        expand.more(None, Some(0), Way::Up);
        expand.more(Some(0), Some(1), Way::Down);
        let told = told(&rows(&file, Some(&lines), &expand));
        // All 9 above the first hunk, 20 below it, then 9 hidden.
        let mut want: Vec<String> = (1..10).map(|n| format!("{n}:{n}")).collect();
        want.extend(["lines 10-10", "-", "+"].map(String::from));
        want.extend((11..31).map(|n| format!("{n}:{n}")));
        want.extend(["hidden 9", "lines 40-40", "-", "+", "hidden 10"].map(String::from));
        assert_eq!(told, want);
    }

    #[test]
    fn a_run_shown_whole_joins_the_hunks_and_the_end_can_show() {
        let file = file(vec![changed(10), changed(13)]);
        let lines = whole(15);
        let mut expand = Expand::default();
        expand.more(Some(0), Some(1), Way::All);
        expand.more(Some(1), None, Way::Down);
        assert_eq!(
            told(&rows(&file, Some(&lines), &expand)),
            [
                "hidden 9",
                "lines 10-10",
                "-",
                "+",
                "11:11",
                "12:12",
                "lines 13-13",
                "-",
                "+",
                "14:14",
                "15:15"
            ]
        );
    }

    #[test]
    fn old_numbers_follow_what_the_hunks_added() {
        // Two lines added after line 3: the old file is two behind.
        let add = |new_no| Line {
            kind: LineKind::Added,
            old_no: None,
            new_no: Some(new_no),
            content: "new".into(),
        };
        let hunk = Hunk {
            old_start: 3,
            old_lines: 0,
            new_start: 4,
            new_lines: 2,
            lines: vec![add(4), add(5)],
        };
        let lines = whole(8);
        let mut expand = Expand::default();
        expand.more(Some(0), None, Way::All);
        assert_eq!(
            told(&rows(&file(vec![hunk]), Some(&lines), &expand)),
            ["hidden 3", "lines 4-5", "+", "+", "4:6", "5:7", "6:8"]
        );
    }
}
