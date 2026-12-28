use std::path::{Path, PathBuf};

use kopling_git::{ChangeStatus, DiffLine, FileChange, Hunk, LineKind};

use super::*;

/// A hunk from lines like `" kept"`, `"-gone"` and `"+new"`, numbered from
/// `old` and `new`.
fn hunk(old: u32, new: u32, lines: &[&str]) -> Hunk {
    let (mut o, mut n) = (old, new);
    let lines: Vec<DiffLine> = lines
        .iter()
        .map(|l| {
            let (sign, content) = l.split_at(1);
            let (kind, old_no, new_no) = match sign {
                "-" => {
                    o += 1;
                    (LineKind::Removed, Some(o - 1), None)
                }
                "+" => {
                    n += 1;
                    (LineKind::Added, None, Some(n - 1))
                }
                _ => {
                    o += 1;
                    n += 1;
                    (LineKind::Context, Some(o - 1), Some(n - 1))
                }
            };
            DiffLine {
                kind,
                old_no,
                new_no,
                content: content.to_string(),
            }
        })
        .collect();
    Hunk {
        old_start: old,
        old_lines: o - old,
        new_start: new,
        new_lines: n - new,
        lines,
    }
}

fn file(path: &str, hunks: Vec<Hunk>) -> FileChange {
    FileChange {
        status: ChangeStatus::Modified,
        old_path: Some(PathBuf::from(path)),
        new_path: Some(PathBuf::from(path)),
        binary: false,
        whitespace_only: false,
        additions: 0,
        deletions: 0,
        hunks,
    }
}

fn notes_of(files: &[FileChange]) -> Vec<Vec<HunkNote>> {
    notes(&files.iter().collect::<Vec<_>>())
}

fn kinds(files: &[FileChange]) -> Vec<Vec<HunkKind>> {
    notes_of(files)
        .iter()
        .map(|n| n.iter().map(|n| n.kind).collect())
        .collect()
}

const BODY: [&str; 4] = [
    "fn total(items: &[u32]) -> u32 {",
    "    let sum = items.iter().sum();",
    "    sum * 2",
    "}",
];

fn signed(sign: &str, lines: &[&str]) -> Vec<String> {
    lines.iter().map(|l| format!("{sign}{l}")).collect()
}

fn refs(lines: &[String]) -> Vec<&str> {
    lines.iter().map(String::as_str).collect()
}

#[test]
fn new_lines_are_new_logic() {
    let f = file("a.rs", vec![hunk(1, 1, &[" a", "+let x = 1;", " b"])]);
    assert_eq!(kinds(&[f]), vec![vec![HunkKind::NewLogic]]);
}

#[test]
fn a_changed_line_is_new_logic() {
    let f = file("a.rs", vec![hunk(1, 1, &["-x + 1", "+x + 2"])]);
    assert_eq!(kinds(&[f]), vec![vec![HunkKind::NewLogic]]);
}

#[test]
fn whitespace_and_line_breaks_are_formatting() {
    let f = file(
        "a.rs",
        vec![
            hunk(1, 1, &["-    call(a, b);", "+\tcall(a,  b);"]),
            hunk(
                9,
                9,
                &["-call(a, b, c);", "+call(", "+    a, b,", "+    c);"],
            ),
            hunk(20, 22, &[" x", "+", " y"]),
        ],
    );
    assert_eq!(kinds(&[f]), vec![vec![HunkKind::Formatting; 3]]);
}

#[test]
fn removed_lines_are_deleted() {
    let f = file("a.rs", vec![hunk(1, 1, &[" a", "-gone();", " b"])]);
    assert_eq!(kinds(&[f]), vec![vec![HunkKind::Deleted]]);
}

#[test]
fn code_moved_to_another_file() {
    let from = file("a.rs", vec![hunk(10, 10, &refs(&signed("-", &BODY)))]);
    let added: Vec<String> = BODY.iter().map(|l| format!("+  {l}")).collect();
    let to = file(
        "b.rs",
        vec![hunk(
            3,
            3,
            &[" mod x {"]
                .into_iter()
                .chain(refs(&added))
                .collect::<Vec<_>>(),
        )],
    );
    let notes = notes_of(&[from, to]);
    assert_eq!(notes[0][0].kind, HunkKind::Moved);
    assert_eq!(notes[1][0].kind, HunkKind::Moved);
    assert_eq!(
        notes[0][0].moves,
        vec![Move {
            way: MoveWay::To,
            lines: vec![10, 11, 12, 13],
            path: PathBuf::from("b.rs"),
            there: vec![4, 5, 6, 7],
        }]
    );
    assert_eq!(
        notes[1][0].moves,
        vec![Move {
            way: MoveWay::From,
            lines: vec![4, 5, 6, 7],
            path: PathBuf::from("a.rs"),
            there: vec![10, 11, 12, 13],
        }]
    );
}

#[test]
fn code_moved_within_a_file() {
    let f = file(
        "a.rs",
        vec![
            hunk(1, 1, &refs(&signed("-", &BODY))),
            hunk(40, 36, &refs(&signed("+", &BODY))),
        ],
    );
    let notes = notes_of(&[f]);
    assert_eq!(notes[0][0].kind, HunkKind::Moved);
    assert_eq!(notes[0][1].kind, HunkKind::Moved);
    assert_eq!(notes[0][0].moves[0].path, Path::new("a.rs"));
    assert_eq!(notes[0][0].moves[0].there, vec![36, 37, 38, 39]);
}

#[test]
fn a_move_with_new_lines_is_new_logic_with_a_move() {
    let mut lines = signed("+", &BODY);
    lines.push("+fn extra() {}".into());
    let notes = notes_of(&[
        file("a.rs", vec![hunk(1, 1, &refs(&signed("-", &BODY)))]),
        file("b.rs", vec![hunk(1, 1, &refs(&lines))]),
    ]);
    assert_eq!(notes[0][0].kind, HunkKind::Moved);
    assert_eq!(notes[1][0].kind, HunkKind::NewLogic);
    assert_eq!(notes[1][0].moves.len(), 1);
}

#[test]
fn short_blocks_are_not_moves() {
    // Two lines with letters, and a brace, which doesn't count.
    let block = ["let a = 1;", "let b = 2;", "}"];
    let notes = notes_of(&[
        file("a.rs", vec![hunk(1, 1, &refs(&signed("-", &block)))]),
        file("b.rs", vec![hunk(1, 1, &refs(&signed("+", &block)))]),
    ]);
    assert_eq!(notes[0][0].kind, HunkKind::Deleted);
    assert_eq!(notes[1][0].kind, HunkKind::NewLogic);
    assert!(notes[0][0].moves.is_empty());
}

#[test]
fn indenting_within_a_hunk_is_not_a_move() {
    let mut lines = signed("-", &BODY[1..3]);
    lines.push("+if ok {".into());
    lines.extend(BODY[1..3].iter().map(|l| format!("+    {l}")));
    lines.push("+}".into());
    lines.splice(0..0, ["-let first = 0;".to_string()]);
    lines.insert(4, "+    let first = 0;".into());
    let notes = notes_of(&[file("a.rs", vec![hunk(1, 1, &refs(&lines))])]);
    assert_eq!(notes[0][0].kind, HunkKind::NewLogic);
    assert!(notes[0][0].moves.is_empty());
}

#[test]
fn an_added_block_is_used_once() {
    let notes = notes_of(&[
        file("a.rs", vec![hunk(1, 1, &refs(&signed("-", &BODY)))]),
        file("b.rs", vec![hunk(1, 1, &refs(&signed("-", &BODY)))]),
        file("c.rs", vec![hunk(1, 1, &refs(&signed("+", &BODY)))]),
    ]);
    assert_eq!(notes[0][0].kind, HunkKind::Moved);
    assert_eq!(notes[1][0].kind, HunkKind::Deleted);
    assert_eq!(notes[2][0].moves.len(), 1);
    assert_eq!(notes[2][0].moves[0].path, Path::new("a.rs"));
}

#[test]
fn one_name_swapped_is_a_rename() {
    let f = file(
        "a.rs",
        vec![hunk(
            1,
            1,
            &[
                "-let n = old_name(1);",
                "-old_name(n)",
                "+let n = new_name(1);",
                "+new_name(n)",
            ],
        )],
    );
    let notes = notes_of(&[f]);
    assert_eq!(notes[0][0].kind, HunkKind::Renamed);
    assert_eq!(
        notes[0][0].rename,
        Some(Rename {
            from: "old_name".into(),
            to: "new_name".into()
        })
    );
}

#[test]
fn two_names_swapped_are_not_a_rename() {
    let f = file("a.rs", vec![hunk(1, 1, &["-a(b)", "+c(d)"])]);
    assert_eq!(kinds(&[f]), vec![vec![HunkKind::NewLogic]]);
}

#[test]
fn a_changed_number_is_not_a_rename() {
    let f = file("a.rs", vec![hunk(1, 1, &["-a(1)", "+b(2)"])]);
    assert_eq!(notes_of(&[f])[0][0].rename, None);
}

#[test]
fn tokens_split_names_and_signs() {
    assert_eq!(
        tokens("  foo.bar(x_1, 22)"),
        ["foo", ".", "bar", "(", "x_1", ",", "22", ")"]
    );
}

fn renamed(path: &str) -> FileChange {
    file(
        path,
        vec![hunk(4, 4, &["-use crate::foo;", "+use crate::bar;"])],
    )
}

fn groups(files: &[FileChange]) -> Vec<SameEdit> {
    let refs: Vec<&FileChange> = files.iter().collect();
    same_edits(&refs, &notes(&refs))
}

#[test]
fn the_same_rename_in_three_files_is_a_group() {
    let found = groups(&[
        renamed("c.rs"),
        renamed("a.rs"),
        renamed("b.rs"),
        file("d.rs", vec![hunk(1, 1, &["-foo()", "+bar(1)"])]),
    ]);
    assert_eq!(
        found,
        vec![SameEdit {
            label: "renamed `foo` → `bar`".into(),
            paths: vec!["a.rs".into(), "b.rs".into(), "c.rs".into()],
        }]
    );
}

#[test]
fn two_files_are_not_a_group() {
    assert!(groups(&[renamed("a.rs"), renamed("b.rs")]).is_empty());
}

#[test]
fn a_file_with_more_than_the_edit_is_left_out() {
    let mut more = renamed("d.rs");
    more.hunks.push(hunk(20, 20, &["+fn extra() {}"]));
    let found = groups(&[renamed("a.rs"), renamed("b.rs"), renamed("c.rs"), more]);
    assert_eq!(found[0].paths.len(), 3);
}

#[test]
fn the_same_line_change_is_a_group() {
    let edit = || {
        hunk(
            1,
            1,
            &[
                "-import { a } from \"./x\";",
                "+import { a, b } from \"./x\";",
            ],
        )
    };
    let found = groups(&[
        file("a.ts", vec![edit()]),
        file("b.ts", vec![edit()]),
        file("c.ts", vec![edit()]),
    ]);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].label,
        "changed `import { a } from \"./x\";` → `import { a, b } from \"./x\";`"
    );
}

#[test]
fn added_files_are_not_grouped() {
    let added = |path: &str| FileChange {
        status: ChangeStatus::Added,
        old_path: None,
        ..file(path, vec![hunk(0, 1, &["+same"])])
    };
    assert!(groups(&[added("a"), added("b"), added("c")]).is_empty());
}

#[test]
fn long_lines_are_cut_in_labels() {
    let long = "x".repeat(60);
    assert_eq!(short(&long).chars().count(), LABEL_CHARS);
    assert!(short(&long).ends_with('…'));
}
