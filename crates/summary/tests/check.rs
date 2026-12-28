//! What a summary names that doesn't fit the diff: the problems the check
//! finds, one per rule, and the report those problems print as.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

use std::path::PathBuf;

use kopling_git::{ChangeStatus, DiffLine, FileChange, Hunk, LineKind};
use kopling_summary::{Flag, Level, Lines, Note, Problem, Severity, Step, StepFile, check, report};

/// A changed file with these hunks.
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

/// One hunk whose new side covers `new_lines` lines from `new_start`.
fn hunk(new_start: u32, new_lines: u32, lines: Vec<DiffLine>) -> Hunk {
    Hunk {
        old_start: 9,
        old_lines: 3,
        new_start,
        new_lines,
        lines,
    }
}

fn kept(new_no: u32) -> DiffLine {
    DiffLine {
        kind: LineKind::Context,
        old_no: Some(new_no),
        new_no: Some(new_no),
        content: "kept".into(),
    }
}

fn added(new_no: u32) -> DiffLine {
    DiffLine {
        kind: LineKind::Added,
        old_no: None,
        new_no: Some(new_no),
        content: "added".into(),
    }
}

fn removed(old_no: u32) -> DiffLine {
    DiffLine {
        kind: LineKind::Removed,
        old_no: Some(old_no),
        new_no: None,
        content: "removed".into(),
    }
}

/// A deleted file: a step may point at its lines without complaint.
fn deleted(path: &str) -> FileChange {
    FileChange {
        status: ChangeStatus::Deleted,
        old_path: Some(PathBuf::from(path)),
        new_path: None,
        binary: false,
        whitespace_only: false,
        additions: 0,
        deletions: 2,
        hunks: vec![hunk(1, 0, vec![removed(1), removed(2)])],
    }
}

/// The file most tests check against: src/a.rs touched at lines 9 to 11.
fn a_file() -> FileChange {
    file(
        "src/a.rs",
        vec![hunk(9, 3, vec![kept(9), added(10), removed(11), added(11)])],
    )
}

/// The diff most tests check against.
fn changed() -> Vec<FileChange> {
    vec![a_file()]
}

#[test]
fn an_unchanged_path_warns_once_wherever_it_appears() {
    let flags = vec![
        Flag {
            path: "nope.rs".into(),
            line: None,
            reason: "New.".into(),
            level: Level::Look,
        },
        Flag {
            path: "nope.rs".into(),
            line: Some(3),
            reason: "Again.".into(),
            level: Level::Must,
        },
    ];
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![
            StepFile {
                path: "nope.rs".into(),
                lines: None,
            },
            StepFile {
                path: "still/nothing.rs".into(),
                lines: Some(Lines { start: 1, end: 4 }),
            },
        ],
        notes: Vec::new(),
    }];

    assert_eq!(
        check(&flags, &steps, &changed(), "uncommitted changes"),
        [
            Problem {
                severity: Severity::Warning,
                text: "nope.rs has no changes in uncommitted changes.".into(),
            },
            Problem {
                severity: Severity::Warning,
                text: "still/nothing.rs has no changes in uncommitted changes.".into(),
            },
            Problem {
                severity: Severity::Info,
                text: "In no step: src/a.rs.".into(),
            },
        ],
    );
}

#[test]
fn step_lines_outside_the_change_warn_a_deleted_file_may_be_pointed_at() {
    let no_flags: Vec<Flag> = Vec::new();
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![
            StepFile {
                path: "src/a.rs".into(),
                lines: Some(Lines { start: 20, end: 30 }),
            },
            StepFile {
                path: "gone.rs".into(),
                lines: Some(Lines { start: 1, end: 9 }),
            },
        ],
        notes: Vec::new(),
    }];
    let files = vec![a_file(), deleted("gone.rs")];

    assert_eq!(
        check(&no_flags, &steps, &files, "uncommitted changes"),
        [Problem {
            severity: Severity::Warning,
            text: "Step 1 \"Read it\": src/a.rs:20-30 has no changed lines.".into(),
        },],
    );
}

#[test]
fn a_note_on_a_file_nothing_changed_is_an_error() {
    let no_flags: Vec<Flag> = Vec::new();
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![StepFile {
            path: "src/a.rs".into(),
            lines: None,
        }],
        notes: vec![Note {
            path: "gone.rs".into(),
            line: 3,
            old: false,
            text: "Why it is there.".into(),
            code: None,
        }],
    }];

    assert_eq!(
        check(&no_flags, &steps, &changed(), "uncommitted changes"),
        [
            Problem {
                severity: Severity::Error,
                text: "Step 1 note 1: gone.rs has no changes in uncommitted changes, so the note can't show.".into(),
            },
        ],
    );
}

#[test]
fn a_note_off_the_diff_says_which_side_is_missing() {
    let no_flags: Vec<Flag> = Vec::new();
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![StepFile {
            path: "src/a.rs".into(),
            lines: None,
        }],
        notes: vec![
            Note {
                path: "src/a.rs".into(),
                line: 40,
                old: false,
                text: "What it now does.".into(),
                code: None,
            },
            Note {
                path: "src/a.rs".into(),
                line: 40,
                old: true,
                text: "What it did before.".into(),
                code: None,
            },
        ],
    }];

    assert_eq!(
        check(&no_flags, &steps, &changed(), "uncommitted changes"),
        [
            Problem {
                severity: Severity::Error,
                text: "Step 1 note 1: line 40 of src/a.rs isn't in the diff, so the note can't show.".into(),
            },
            Problem {
                severity: Severity::Error,
                text: "Step 1 note 2: old line 40 of src/a.rs isn't in the diff, so the note can't show.".into(),
            },
        ],
    );
}

#[test]
fn a_note_longer_than_the_limit_warns_with_its_length() {
    let no_flags: Vec<Flag> = Vec::new();
    let long = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx".to_string();
    assert_eq!(long.chars().count(), 181);
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![StepFile {
            path: "src/a.rs".into(),
            lines: None,
        }],
        notes: vec![Note {
            path: "src/a.rs".into(),
            line: 10,
            old: false,
            text: long,
            code: None,
        }],
    }];

    assert_eq!(
        check(&no_flags, &steps, &changed(), "uncommitted changes"),
        [Problem {
            severity: Severity::Warning,
            text: "Step 1 note 1 is 181 characters. Keep it under 180.".into(),
        },],
    );
}

#[test]
fn a_step_with_too_many_notes_warns_with_the_count() {
    let no_flags: Vec<Flag> = Vec::new();
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![StepFile {
            path: "src/a.rs".into(),
            lines: None,
        }],
        notes: vec![
            Note {
                path: "src/a.rs".into(),
                line: 9,
                old: false,
                text: "One.".into(),
                code: None,
            },
            Note {
                path: "src/a.rs".into(),
                line: 10,
                old: false,
                text: "Two.".into(),
                code: None,
            },
            Note {
                path: "src/a.rs".into(),
                line: 11,
                old: false,
                text: "Three.".into(),
                code: None,
            },
            Note {
                path: "src/a.rs".into(),
                line: 9,
                old: false,
                text: "Four.".into(),
                code: None,
            },
            Note {
                path: "src/a.rs".into(),
                line: 9,
                old: true,
                text: "Five.".into(),
                code: None,
            },
            Note {
                path: "src/a.rs".into(),
                line: 11,
                old: true,
                text: "Six.".into(),
                code: None,
            },
        ],
    }];

    assert_eq!(
        check(&no_flags, &steps, &changed(), "uncommitted changes"),
        [Problem {
            severity: Severity::Warning,
            text: "Step 1 has 6 notes. Give at most 5.".into(),
        },],
    );
}

#[test]
fn a_changed_file_no_step_names_is_info() {
    let files = vec![
        a_file(),
        file("src/b.rs", vec![hunk(3, 1, vec![added(3)])]),
        file("src/c.rs", vec![hunk(1, 1, vec![added(1)])]),
    ];
    let no_flags: Vec<Flag> = Vec::new();
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![StepFile {
            path: "src/a.rs".into(),
            lines: None,
        }],
        notes: Vec::new(),
    }];

    assert_eq!(
        check(&no_flags, &steps, &files, "uncommitted changes"),
        [Problem {
            severity: Severity::Info,
            text: "In no step: src/b.rs, src/c.rs.".into(),
        },],
    );
}

#[test]
fn errors_come_before_warnings_and_before_notes() {
    let flags = vec![Flag {
        path: "nope.rs".into(),
        line: None,
        reason: "New.".into(),
        level: Level::Look,
    }];
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![StepFile {
            path: "src/a.rs".into(),
            lines: None,
        }],
        notes: vec![Note {
            path: "gone.rs".into(),
            line: 3,
            old: false,
            text: "Why it is there.".into(),
            code: None,
        }],
    }];
    let files = vec![a_file(), file("src/b.rs", vec![hunk(3, 1, vec![added(3)])])];

    let problems = check(&flags, &steps, &files, "uncommitted changes");
    let kinds: Vec<Severity> = problems.iter().map(|p| p.severity).collect();
    let texts: Vec<String> = problems.iter().map(|p| p.text.clone()).collect();
    assert_eq!(kinds, [Severity::Error, Severity::Warning, Severity::Info]);
    assert_eq!(
        texts,
        [
            "Step 1 note 1: gone.rs has no changes in uncommitted changes, so the note can't show.",
            "nope.rs has no changes in uncommitted changes.",
            "In no step: src/b.rs.",
        ],
    );
}

#[test]
fn a_summary_that_fits_the_diff_says_nothing() {
    let flags = vec![Flag {
        path: "src/a.rs".into(),
        line: Some(10),
        reason: "Changed.".into(),
        level: Level::Must,
    }];
    let steps = vec![Step {
        title: "Read it".into(),
        why: String::new(),
        files: vec![StepFile {
            path: "src/a.rs".into(),
            lines: Some(Lines { start: 9, end: 12 }),
        }],
        notes: vec![
            Note {
                path: "src/a.rs".into(),
                line: 10,
                old: false,
                text: "What it now does.".into(),
                code: None,
            },
            Note {
                path: "src/a.rs".into(),
                line: 11,
                old: true,
                text: "What it did before.".into(),
                code: None,
            },
        ],
    }];

    let problems = check(&flags, &steps, &changed(), "uncommitted changes");
    assert!(problems.is_empty());
    assert_eq!(
        report(&problems, "Fix them and call set_summary again."),
        ""
    );
}

#[test]
fn report_prints_each_kind_then_the_line_to_try_again() {
    let expected = "Error: Step 1 note 1: gone.rs has no changes in uncommitted changes, so the note can't show.\nWarning: nope.rs has no changes in uncommitted changes.\nNote: In no step: b.rs.\nFix them and call set_summary again.";
    let problems = vec![
        Problem {
            severity: Severity::Error,
            text: "Step 1 note 1: gone.rs has no changes in uncommitted changes, so the note can't show.".into(),
        },
        Problem {
            severity: Severity::Warning,
            text: "nope.rs has no changes in uncommitted changes.".into(),
        },
        Problem {
            severity: Severity::Info,
            text: "In no step: b.rs.".into(),
        },
    ];

    assert_eq!(
        report(&problems, "Fix them and call set_summary again."),
        expected,
    );
}

#[test]
fn a_note_on_its_own_leaves_nothing_to_fix() {
    let problems = vec![Problem {
        severity: Severity::Info,
        text: "In no step: b.rs.".into(),
    }];
    assert_eq!(
        report(&problems, "Fix them and call set_summary again."),
        "Note: In no step: b.rs.",
    );
}
