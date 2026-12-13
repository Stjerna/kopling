//! What a card in the Diff view shows, and where its lines start and end.

use crate::summary::steps::LineNote;
use std::collections::HashMap;
use std::sync::Arc;

use kopling_canvas::{Link, file_id};

use crate::diff::data::{self, Code, FileNode, LineKind, Row, WholeLine};
use crate::graph::Finding;

/// A row on a card: a line of code, a gap between two hunks, or a note
/// in place of code, like "Binary file".
#[derive(Debug, Clone, PartialEq)]
pub enum CardRow {
    Code(Code),
    /// Says how many lines it skips, like "⋯ 17 lines".
    Gap(String),
    Note(&'static str),
    /// An error or warning, under the added line it is on.
    Finding(Finding),
    /// A row of a summary step's note, under its line: `label` like
    /// "2.1" on its first row, empty on the rest.
    StepNote {
        label: String,
        text: String,
    },
}

/// How many characters of a step's note go on one row of a card.
const CARD_NOTE_CHARS: usize = 60;

/// `rows`, with each note under the row of its line, as in the diff
/// panel, broken into rows. One on a line the card doesn't show is left
/// out.
pub fn with_notes(rows: &[CardRow], notes: &[LineNote]) -> Vec<CardRow> {
    let mut out = Vec::with_capacity(rows.len() + notes.len());
    for row in rows {
        out.push(row.clone());
        let CardRow::Code(c) = row else { continue };
        for n in notes {
            let here = if n.old {
                c.kind != LineKind::Added && c.old_no == Some(n.line)
            } else {
                c.kind != LineKind::Removed && c.new_no == Some(n.line)
            };
            if !here {
                continue;
            }
            for (k, part) in data::note_parts(&n.text, CARD_NOTE_CHARS, false)
                .into_iter()
                .enumerate()
            {
                out.push(CardRow::StepNote {
                    label: if k == 0 {
                        n.label.clone()
                    } else {
                        String::new()
                    },
                    text: part,
                });
            }
        }
    }
    out
}

/// `rows` with no findings, while they are switched off.
pub fn without_findings(rows: &[CardRow]) -> Vec<CardRow> {
    rows.iter()
        .filter(|r| !matches!(r, CardRow::Finding(_)))
        .cloned()
        .collect()
}

/// `rows`, with each of the file's findings under the added line it is
/// on, as in the diff panel. One on a line the card doesn't show is
/// left out.
fn with_findings(file: &FileNode, rows: Vec<CardRow>) -> Vec<CardRow> {
    if file.findings.is_empty() {
        return rows;
    }
    let mut out = Vec::with_capacity(rows.len() + file.findings.len());
    for row in rows {
        let line = match &row {
            CardRow::Code(c) if c.kind == LineKind::Added => c.new_no,
            _ => None,
        };
        out.push(row);
        if let Some(line) = line {
            out.extend(
                file.findings
                    .iter()
                    .filter(|f| f.line == line)
                    .cloned()
                    .map(CardRow::Finding),
            );
        }
    }
    out
}

/// The rows of each card, by canvas path.
pub type Rows = HashMap<String, Arc<Vec<CardRow>>>;

/// The changed parts of a file: each hunk's lines, with a gap row
/// between two hunks.
pub fn changes(file: &FileNode) -> Vec<CardRow> {
    if file.binary {
        return vec![CardRow::Note("Binary file")];
    }
    if file.hunks.is_empty() {
        let note = if file.status == "renamed" {
            "Renamed, no lines changed"
        } else {
            "No lines changed"
        };
        return vec![CardRow::Note(note)];
    }
    let mut rows = Vec::new();
    for (i, hunk) in file.hunks.iter().enumerate() {
        if i > 0 {
            let prev = &file.hunks[i - 1];
            let skipped = hunk
                .new_start
                .saturating_sub(prev.new_start + prev.new_lines);
            rows.push(CardRow::Gap(match skipped {
                0 => "⋯".to_string(),
                1 => "⋯ 1 line".to_string(),
                n => format!("⋯ {n} lines"),
            }));
        }
        rows.extend(data::hunk_rows(file, i).filter_map(code));
    }
    with_findings(file, rows)
}

/// Every line of the file, with the changes in place.
pub fn whole(lines: &[WholeLine], file: &FileNode) -> Vec<CardRow> {
    let rows: Vec<CardRow> = data::whole_rows(lines, file)
        .into_iter()
        .filter_map(code)
        .collect();
    if rows.is_empty() {
        return vec![CardRow::Note("The file is empty")];
    }
    with_findings(file, rows)
}

fn code(row: Row) -> Option<CardRow> {
    match row {
        Row::Code(c) => Some(CardRow::Code(c)),
        _ => None,
    }
}

/// The first row with an added or removed line, if any: where reading
/// a card starts.
pub fn first_change(rows: &[CardRow]) -> Option<usize> {
    rows.iter()
        .position(|r| matches!(r, CardRow::Code(c) if c.kind != LineKind::Context))
}

/// The row showing `line` of the new file, if the card shows it.
pub fn row_of(rows: &[CardRow], line: u32) -> Option<usize> {
    rows.iter().position(
        |r| matches!(r, CardRow::Code(c) if c.new_no == Some(line) && c.kind != LineKind::Removed),
    )
}

/// A line that only brings a name in, like `import { a } from "./b"` or
/// `use b::a;`.
fn imports(text: &str) -> bool {
    let t = text.trim_start();
    let word = |w: &str| {
        t.strip_prefix(w)
            .is_some_and(|rest| rest.starts_with([' ', '\t', '{', '*', '"', '\'']))
    };
    word("import")
        || word("use")
        || word("using")
        || t.starts_with("#include")
        || (word("from") && t.contains(" import "))
        || (word("export") && t.contains(" from "))
        || t.contains("= require(")
}

/// Where a line meets a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// At a row of a card that shows code.
    Row(usize),
    /// At the top of a card that shows code, which doesn't show the row.
    Head,
    /// At the middle of the side of a card with no code, like a file
    /// outside the diff.
    Middle,
}

/// A line in the Diff view: part of a link, from one row to another.
#[derive(Debug, Clone, PartialEq)]
pub struct RowLine {
    /// The link it is part of: an index into the world's links.
    pub link: usize,
    pub from: End,
    pub to: End,
    /// An end at a card's top stands for a line of code the card doesn't
    /// show: the line is dotted, and a click shows the whole file.
    pub hidden: Hidden,
}

/// Which ends of a line stand for code their card doesn't show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Hidden {
    pub from: bool,
    pub to: bool,
}

impl Hidden {
    pub fn any(self) -> bool {
        self.from || self.to
    }
}

impl RowLine {
    /// Whether the line starts or ends at `row` of `path`'s card.
    pub fn meets(&self, links: &[Link], path: &str, row: usize) -> bool {
        let link = &links[self.link];
        (link.from == path && self.from == End::Row(row))
            || (link.to == path && self.to == End::Row(row))
    }
}

/// The rows at the ends of the lit lines, by path: the reader sees where
/// they go.
pub fn lit_rows<'a>(
    lines: &[RowLine],
    links: &'a [Link],
    lit: impl Fn(&RowLine) -> bool,
) -> HashMap<&'a str, Vec<usize>> {
    let mut rows: HashMap<&str, Vec<usize>> = HashMap::new();
    for l in lines.iter().filter(|l| lit(l)) {
        let link = &links[l.link];
        for (path, end) in [(&link.from, l.from), (&link.to, l.to)] {
            if let End::Row(r) = end {
                rows.entry(path.as_str()).or_default().push(r);
            }
        }
    }
    rows
}

/// Splits links between cards into lines from row to row: from each row
/// that uses a name to the row that defines it. A row the card doesn't
/// show is its top instead. Once a card shows where a name is used, its
/// import line gets no line of its own.
pub fn row_lines(links: &[Link], rows: &Rows) -> Vec<RowLine> {
    let mut out = Vec::new();
    for (i, link) in links.iter().enumerate() {
        let code = |end: &str, path: &str| (end == file_id(path)).then(|| rows.get(path)).flatten();
        let from_rows = code(&link.source, &link.from);
        let to_rows = code(&link.target, &link.to);
        if from_rows.is_none() && to_rows.is_none() {
            out.push(RowLine {
                link: i,
                from: End::Middle,
                to: End::Middle,
                hidden: Hidden::default(),
            });
            continue;
        }
        let mut seen: Vec<(End, End)> = Vec::new();
        for u in &link.uses {
            let to = match to_rows {
                None => End::Middle,
                Some(r) => u
                    .defined_at
                    .and_then(|line| row_of(r, line))
                    .map_or(End::Head, End::Row),
            };
            let froms: Vec<End> = match from_rows {
                None => vec![End::Middle],
                Some(r) => {
                    let mut starts: Vec<usize> =
                        u.lines.iter().filter_map(|&l| row_of(r, l)).collect();
                    let used: Vec<usize> = starts
                        .iter()
                        .copied()
                        .filter(|&s| !matches!(&r[s], CardRow::Code(c) if imports(&c.text)))
                        .collect();
                    if !used.is_empty() {
                        starts = used;
                    }
                    starts.sort_unstable();
                    starts.dedup();
                    if starts.is_empty() {
                        vec![End::Head]
                    } else {
                        starts.into_iter().map(End::Row).collect()
                    }
                }
            };
            for from in froms {
                if !seen.contains(&(from, to)) {
                    seen.push((from, to));
                    let hidden = Hidden {
                        from: from == End::Head && !u.lines.is_empty(),
                        to: to == End::Head && u.defined_at.is_some(),
                    };
                    out.push(RowLine {
                        link: i,
                        from,
                        to,
                        hidden,
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Hunk, Line};
    use kopling_canvas::Use;

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>, text: &str) -> Line {
        Line {
            kind,
            old_no,
            new_no,
            content: text.to_string(),
        }
    }

    fn two_hunks() -> FileNode {
        FileNode {
            status: "modified".into(),
            old_path: Some("lib.ts".into()),
            new_path: Some("lib.ts".into()),
            hunks: vec![
                Hunk {
                    old_start: 1,
                    old_lines: 2,
                    new_start: 1,
                    new_lines: 2,
                    lines: vec![
                        line(LineKind::Context, Some(1), Some(1), "a"),
                        line(LineKind::Added, None, Some(2), "b"),
                        line(LineKind::Removed, Some(2), None, "c"),
                    ],
                },
                Hunk {
                    old_start: 20,
                    old_lines: 1,
                    new_start: 20,
                    new_lines: 2,
                    lines: vec![
                        line(LineKind::Context, Some(20), Some(20), "d"),
                        line(LineKind::Added, None, Some(21), "e"),
                    ],
                },
            ],
            ..FileNode::default()
        }
    }

    fn told(rows: &[CardRow]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                CardRow::Code(c) => c.text.clone(),
                CardRow::Gap(g) => g.clone(),
                CardRow::Note(n) => n.to_string(),
                CardRow::Finding(f) => format!("! {}", f.message),
                CardRow::StepNote { label, text } => format!("{label}> {text}"),
            })
            .collect()
    }

    #[test]
    fn reading_starts_at_the_first_added_or_removed_row() {
        let rows = changes(&two_hunks());
        assert_eq!(told(&rows)[first_change(&rows).unwrap()], "b");
        assert_eq!(first_change(&[CardRow::Note("Binary file")]), None);
    }

    #[test]
    fn notes_sit_under_their_line_broken_into_rows() {
        let note = |label: &str, line, old, text: &str| LineNote {
            label: label.into(),
            line,
            old,
            text: text.into(),
            faded: false,
        };
        let long = "word ".repeat(20);
        let notes = [
            note("1.1", 2, false, "On b."),
            note("1.2", 2, true, long.trim()),
            note("2.1", 9, false, "Not on the card."),
        ];
        let told = told(&with_notes(&changes(&two_hunks()), &notes));
        assert_eq!(
            told,
            [
                "a",
                "b",
                "1.1> On b.",
                "c",
                &format!("1.2> {}", "word ".repeat(12).trim()),
                &format!("> {}", "word ".repeat(8).trim()),
                "⋯ 17 lines",
                "d",
                "e",
            ]
        );
    }

    #[test]
    fn findings_sit_under_their_added_line() {
        let finding = |line: u32| Finding {
            line,
            end_line: line,
            severity: "error".into(),
            message: format!("on {line}"),
            source: None,
            code: None,
        };
        let mut file = two_hunks();
        // Line 99 isn't on the card.
        file.findings = vec![finding(2), finding(99)];
        let rows = changes(&file);
        assert_eq!(
            told(&rows),
            ["a", "b", "! on 2", "c", "⋯ 17 lines", "d", "e"]
        );
        // A line still finds its row, below the finding.
        assert_eq!(row_of(&rows, 21), Some(6));
    }

    #[test]
    fn changes_list_each_hunk_with_a_gap_between() {
        let rows = changes(&two_hunks());
        assert_eq!(told(&rows), ["a", "b", "c", "⋯ 17 lines", "d", "e"]);
        assert_eq!(row_of(&rows, 2), Some(1));
        assert_eq!(row_of(&rows, 21), Some(5));
        assert_eq!(row_of(&rows, 10), None);
    }

    #[test]
    fn a_binary_file_or_one_with_no_lines_has_a_note() {
        let binary = FileNode {
            binary: true,
            ..FileNode::default()
        };
        assert_eq!(changes(&binary), [CardRow::Note("Binary file")]);
        assert!(matches!(
            changes(&FileNode::default())[..],
            [CardRow::Note(_)]
        ));
    }

    fn code_rows(lines: &[(u32, &str)]) -> Arc<Vec<CardRow>> {
        let file = FileNode {
            status: "modified".into(),
            hunks: vec![Hunk {
                old_start: lines[0].0,
                old_lines: lines.len() as u32,
                new_start: lines[0].0,
                new_lines: lines.len() as u32,
                lines: lines
                    .iter()
                    .map(|&(n, t)| line(LineKind::Context, Some(n), Some(n), t))
                    .collect(),
            }],
            ..FileNode::default()
        };
        Arc::new(changes(&file))
    }

    fn link(uses: Vec<Use>) -> Link {
        Link {
            id: "link:file:main.ts->file:lib.ts".into(),
            source: file_id("main.ts"),
            target: file_id("lib.ts"),
            from: "main.ts".into(),
            to: "lib.ts".into(),
            uses,
            added: Vec::new(),
            two_way: false,
        }
    }

    fn uses(name: &str, lines: Vec<u32>, defined_at: Option<u32>) -> Use {
        Use {
            name: name.into(),
            changed: true,
            confirmed: true,
            lines,
            called: true,
            defined_at,
            operation: None,
        }
    }

    fn rows() -> Rows {
        HashMap::from([
            (
                "main.ts".to_string(),
                code_rows(&[(1, "import { helper } from \"./lib\";"), (2, "helper();")]),
            ),
            (
                "lib.ts".to_string(),
                code_rows(&[(1, "x"), (2, "export function helper() {")]),
            ),
        ])
    }

    #[test]
    fn a_line_runs_from_the_row_that_uses_a_name_to_the_row_that_defines_it() {
        let lines = row_lines(&[link(vec![uses("helper", vec![1, 2], Some(2))])], &rows());
        let ends: Vec<_> = lines.iter().map(|l| (l.from, l.to)).collect();
        // The import line is left out: the call shows.
        assert_eq!(ends, [(End::Row(1), End::Row(1))]);
    }

    #[test]
    fn an_import_alone_still_gets_its_line() {
        let lines = row_lines(&[link(vec![uses("helper", vec![1], Some(2))])], &rows());
        assert_eq!(lines[0].from, End::Row(0));
    }

    #[test]
    fn rows_a_card_doesnt_show_end_at_its_top() {
        let lines = row_lines(&[link(vec![uses("helper", vec![50], Some(90))])], &rows());
        assert_eq!((lines[0].from, lines[0].to), (End::Head, End::Head));
        assert_eq!(
            lines[0].hidden,
            Hidden {
                from: true,
                to: true
            }
        );
    }

    #[test]
    fn an_end_with_no_known_line_is_not_hidden() {
        let lines = row_lines(&[link(vec![uses("helper", vec![], None)])], &rows());
        assert!(!lines[0].hidden.any());
    }

    #[test]
    fn lit_lines_light_the_rows_at_their_ends() {
        let links = [link(vec![uses("helper", vec![2], Some(2))])];
        let lines = row_lines(&links, &rows());
        assert!(lines[0].meets(&links, "main.ts", 1));
        assert!(lines[0].meets(&links, "lib.ts", 1));
        assert!(!lines[0].meets(&links, "lib.ts", 0));
        let lit = lit_rows(&lines, &links, |_| true);
        assert_eq!(lit["main.ts"], [1]);
        assert_eq!(lit["lib.ts"], [1]);
        assert!(lit_rows(&lines, &links, |_| false).is_empty());
    }

    #[test]
    fn names_between_the_same_rows_share_one_line() {
        let both = vec![uses("a", vec![2], Some(2)), uses("b", vec![2], Some(2))];
        assert_eq!(row_lines(&[link(both)], &rows()).len(), 1);
    }

    #[test]
    fn a_card_with_no_code_keeps_the_middle_of_its_side() {
        let lines = row_lines(
            &[link(vec![uses("helper", vec![2], Some(2))])],
            &Rows::new(),
        );
        assert_eq!((lines[0].from, lines[0].to), (End::Middle, End::Middle));
    }

    #[test]
    fn imports_are_told_apart_from_uses() {
        assert!(imports("import { a } from \"./b\";"));
        assert!(imports("use crate::a;"));
        assert!(imports("from a import b"));
        assert!(imports("export { a } from \"./b\";"));
        assert!(!imports("useState(1);"));
        assert!(!imports("const used = helper();"));
    }
}
