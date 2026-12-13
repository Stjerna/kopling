//! What the function view says. No GPUI.

use crate::graph::{ChangedSymbol, FileNode, LineKind, SymbolChange};

/// The button on a file card: `▸ 3` closed, `▾ 3` open.
pub fn button_text(count: usize, opened: bool) -> String {
    format!("{} {count}", if opened { "▾" } else { "▸" })
}

/// What the button does, for its note.
pub fn button_title(count: usize, opened: bool) -> String {
    match (opened, count) {
        (true, _) => "Hide functions".to_string(),
        (false, 1) => "Show 1 changed symbol".to_string(),
        (false, n) => format!("Show {n} changed symbols"),
    }
}

/// A symbol's sign.
pub fn sign(change: SymbolChange) -> &'static str {
    match change {
        SymbolChange::Added => "+",
        SymbolChange::Modified => "~",
        SymbolChange::Removed => "−",
    }
}

/// A symbol card's note: "function parse, line 12".
pub fn symbol_note(symbol: &ChangedSymbol) -> String {
    format!(
        "{} {}, line {}",
        symbol.kind, symbol.name, symbol.start_line
    )
}

/// The line to show for a symbol in its file's diff: the first changed
/// line inside it, else its first line the diff shows, else its first
/// line. In the old file for a removed symbol.
pub fn focus_line(file: &FileNode, symbol: &ChangedSymbol) -> u32 {
    let old = symbol.change == SymbolChange::Removed;
    let (start, end) = (symbol.start_line, symbol.end_line);
    let lines = || file.hunks.iter().flat_map(|h| h.lines.iter());
    let no = |l: &crate::graph::Line| if old { l.old_no } else { l.new_no };
    let within = |l: &&crate::graph::Line| no(l).is_some_and(|n| n >= start && n <= end);
    lines()
        .filter(within)
        .find(|l| l.kind != LineKind::Context)
        .or_else(|| lines().find(within))
        .and_then(no)
        .unwrap_or(start)
}

#[cfg(test)]
mod tests {
    use super::{button_text, button_title, focus_line, sign, symbol_note};
    use crate::graph::{ChangedSymbol, FileNode, Hunk, Line, LineKind, SymbolChange};

    fn symbol(change: SymbolChange, start: u32, end: u32) -> ChangedSymbol {
        ChangedSymbol {
            name: "parse".into(),
            kind: "function".into(),
            change,
            start_line: start,
            end_line: end,
            used_elsewhere: Vec::new(),
            unused: false,
            signature_changed: false,
            fields: Vec::new(),
        }
    }

    fn line(kind: LineKind, old: Option<u32>, new: Option<u32>) -> Line {
        Line {
            kind,
            old_no: old,
            new_no: new,
            content: String::new(),
        }
    }

    /// A file with one hunk: line 10 the same, 11 added, old 11 removed,
    /// 12 the same (old 12).
    fn file() -> FileNode {
        let lines = vec![
            line(LineKind::Context, Some(10), Some(10)),
            line(LineKind::Removed, Some(11), None),
            line(LineKind::Added, None, Some(11)),
            line(LineKind::Context, Some(12), Some(12)),
        ];
        FileNode {
            status: "modified".into(),
            hunks: vec![Hunk {
                old_start: 10,
                old_lines: 3,
                new_start: 10,
                new_lines: 3,
                lines,
            }],
            ..FileNode::default()
        }
    }

    #[test]
    fn the_button_says_how_many_and_which_way() {
        assert_eq!(button_text(3, false), "▸ 3");
        assert_eq!(button_text(3, true), "▾ 3");
        assert_eq!(button_title(1, false), "Show 1 changed symbol");
        assert_eq!(button_title(4, false), "Show 4 changed symbols");
        assert_eq!(button_title(4, true), "Hide functions");
    }

    #[test]
    fn a_symbol_says_its_sign_and_where_it_is() {
        assert_eq!(sign(SymbolChange::Added), "+");
        assert_eq!(sign(SymbolChange::Modified), "~");
        assert_eq!(sign(SymbolChange::Removed), "−");
        let s = symbol(SymbolChange::Modified, 10, 12);
        assert_eq!(symbol_note(&s), "function parse, line 10");
    }

    #[test]
    fn a_symbol_shows_at_its_first_changed_line() {
        let f = file();
        assert_eq!(focus_line(&f, &symbol(SymbolChange::Modified, 10, 12)), 11);
        // A removed one, in the old file.
        assert_eq!(focus_line(&f, &symbol(SymbolChange::Removed, 11, 11)), 11);
        // No change inside: its first line the diff shows.
        assert_eq!(focus_line(&f, &symbol(SymbolChange::Modified, 12, 20)), 12);
        // Not in the diff at all: its first line.
        assert_eq!(focus_line(&f, &symbol(SymbolChange::Modified, 40, 50)), 40);
    }
}
