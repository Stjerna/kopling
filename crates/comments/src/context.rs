//! The lines around a comment, saved when it is written, so the comment
//! still makes sense after the code moves.

use kopling_git::comments::CommentSide;
use kopling_git::{DiffLine, Hunk, LineKind};

/// How many lines to keep before and after the commented line.
pub const AROUND: usize = 3;

/// The commented line, with up to [`AROUND`] lines on each side from the
/// same hunk. Empty when the line is in no hunk.
pub fn context(hunks: &[Hunk], line: u32, side: CommentSide) -> Vec<DiffLine> {
    for hunk in hunks {
        if let Some(i) = hunk.lines.iter().position(|l| is_at(l, line, side)) {
            let start = i.saturating_sub(AROUND);
            let end = (i + AROUND + 1).min(hunk.lines.len());
            return hunk.lines[start..end].to_vec();
        }
    }
    Vec::new()
}

/// Whether `l` is the line a comment at `line` on `side` points to.
/// Removed lines are on the old side, the rest on the new, as in the UI.
pub fn is_at(l: &DiffLine, line: u32, side: CommentSide) -> bool {
    match side {
        CommentSide::Old => l.kind == LineKind::Removed && l.old_no == Some(line),
        CommentSide::New => l.kind != LineKind::Removed && l.new_no == Some(line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>) -> DiffLine {
        DiffLine {
            kind,
            old_no,
            new_no,
            content: format!("{old_no:?} {new_no:?}"),
        }
    }

    /// Old lines 1..=10, with old line 5 replaced by new line 5.
    fn hunk() -> Hunk {
        let mut lines = Vec::new();
        for n in 1..=4 {
            lines.push(line(LineKind::Context, Some(n), Some(n)));
        }
        lines.push(line(LineKind::Removed, Some(5), None));
        lines.push(line(LineKind::Added, None, Some(5)));
        for n in 6..=10 {
            lines.push(line(LineKind::Context, Some(n), Some(n)));
        }
        Hunk {
            old_start: 1,
            old_lines: 10,
            new_start: 1,
            new_lines: 10,
            lines,
        }
    }

    #[test]
    fn keeps_three_lines_each_side() {
        let got = context(&[hunk()], 5, CommentSide::New);
        let new: Vec<_> = got.iter().map(|l| (l.old_no, l.new_no)).collect();
        assert_eq!(
            new,
            [
                (Some(3), Some(3)),
                (Some(4), Some(4)),
                (Some(5), None),
                (None, Some(5)),
                (Some(6), Some(6)),
                (Some(7), Some(7)),
                (Some(8), Some(8)),
            ]
        );
    }

    #[test]
    fn finds_removed_lines_on_the_old_side() {
        let got = context(&[hunk()], 5, CommentSide::Old);
        assert_eq!(got.len(), 7);
        assert_eq!(got[3].kind, LineKind::Removed);
    }

    #[test]
    fn stops_at_the_hunk_edge() {
        let got = context(&[hunk()], 1, CommentSide::New);
        assert_eq!(got.first().unwrap().new_no, Some(1));
        assert_eq!(got.len(), 4);
    }

    #[test]
    fn is_empty_outside_every_hunk() {
        assert!(context(&[hunk()], 40, CommentSide::New).is_empty());
    }
}
