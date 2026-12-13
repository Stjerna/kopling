//! What in a summary doesn't fit the diff it was written for: paths with
//! no changes, step lines and notes that fall outside the diff, notes too
//! long or too many to read, changed files no step mentions. The agent
//! reads the report and fixes the summary.

use kopling_git::{ChangeStatus, FileChange, LineKind};

use crate::{Flag, Lines, Note, Step};

/// How much a problem matters; sorted with the errors first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The reviewer can't see what the summary points at.
    Error,
    /// Probably wrong, worth a look.
    Warning,
    /// Only for information.
    Info,
}

/// One thing that doesn't fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    pub text: String,
}

/// What in `flags` and `steps` doesn't fit the diff `files` of `range`
/// (like "uncommitted changes"). Errors first, then warnings, then info;
/// in the order found within each.
pub fn check(flags: &[Flag], steps: &[Step], files: &[FileChange], range: &str) -> Vec<Problem> {
    // The change that shows `path`, if any.
    let at = |path: &str| files.iter().find(|f| name(f) == slash(path));
    let mut found: Vec<Problem> = Vec::new();
    let mut add = |severity: Severity, text: String| {
        found.push(Problem { severity, text });
    };

    // A path with no changes is likely a typo: the flags' first, then
    // the steps', each one only once.
    let mut said: Vec<&String> = Vec::new();
    for path in flags
        .iter()
        .map(|f| &f.path)
        .chain(steps.iter().flat_map(|s| s.files.iter().map(|f| &f.path)))
    {
        if said.contains(&path) {
            continue;
        }
        said.push(path);
        if at(path).is_none() {
            add(
                Severity::Warning,
                format!("{path} has no changes in {range}."),
            );
        }
    }

    for (step_at, step) in steps.iter().enumerate() {
        let i = step_at + 1;
        // A step's lines that no hunk touches. A deleted file has no
        // new lines, so its steps are not checked.
        for file in &step.files {
            let Some(lines) = file.lines else { continue };
            let Some(change) = at(&file.path) else {
                continue;
            };
            if change.status == ChangeStatus::Deleted || touches(change, lines) {
                continue;
            }
            add(
                Severity::Warning,
                format!(
                    "Step {i} \"{title}\": {path}:{start}-{end} has no changed lines.",
                    title = step.title,
                    path = file.path,
                    start = lines.start,
                    end = lines.end,
                ),
            );
        }

        for (nt, note) in step.notes.iter().enumerate() {
            let n = nt + 1;
            let at_line = match note.old {
                true => format!("old line {line}", line = note.line),
                false => format!("line {line}", line = note.line),
            };
            match at(&note.path) {
                None => add(
                    Severity::Error,
                    format!(
                        "Step {i} note {n}: {path} has no changes in {range}, so the note can't show.",
                        path = note.path,
                    ),
                ),
                Some(change) if !in_diff(change, note) => add(
                    Severity::Error,
                    format!(
                        "Step {i} note {n}: {at} of {path} isn't in the diff, so the note can't show.",
                        at = at_line,
                        path = note.path,
                    ),
                ),
                Some(_) => {}
            }
            let long = note.text.chars().count();
            if long > 180 {
                add(
                    Severity::Warning,
                    format!("Step {i} note {n} is {long} characters. Keep it under 180."),
                );
            }
        }

        let notes = step.notes.len();
        if notes > 5 {
            add(
                Severity::Warning,
                format!("Step {i} has {notes} notes. Give at most 5."),
            );
        }
    }

    // The changed files a reviewer would look for in no step.
    if !steps.is_empty() {
        let named: Vec<String> = steps
            .iter()
            .flat_map(|s| s.files.iter().map(|f| slash(&f.path)))
            .collect();
        let missing: Vec<String> = files
            .iter()
            .filter(|f| !named.contains(&name(f)))
            .map(name)
            .collect();
        if !missing.is_empty() {
            add(
                Severity::Info,
                format!("In no step: {}.", missing.join(", ")),
            );
        }
    }

    found.sort_by_key(|p| p.severity);
    found
}

/// The problems, one per line: "Error: ", "Warning: " or "Note: " and
/// the text. When there is an error or a warning, a last line `again`.
/// Empty when there are no problems.
pub fn report(problems: &[Problem], again: &str) -> String {
    if problems.is_empty() {
        return "".into();
    }
    let said: Vec<String> = problems
        .iter()
        .map(|p| {
            format!(
                "{lead} {text}",
                lead = match p.severity {
                    Severity::Error => "Error:",
                    Severity::Warning => "Warning:",
                    Severity::Info => "Note:",
                },
                text = p.text,
            )
        })
        .collect();
    // A summary that only leaves a file out is fine: nothing to fix.
    let to_fix = problems.iter().any(|p| p.severity != Severity::Info);
    let out = said.join("\n");
    match to_fix {
        true => format!("{out}\n{again}"),
        false => out,
    }
}

/// The path a change shows, with `/` between the parts.
fn name(file: &FileChange) -> String {
    file.path().to_string_lossy().replace("\\", "/").to_string()
}

/// A written path the same way, to compare them.
fn slash(path: &str) -> String {
    path.replace("\\", "/")
}

/// Whether any hunk's new lines overlap `lines`. A hunk with no new
/// lines is its `new_start` alone.
fn touches(file: &FileChange, lines: Lines) -> bool {
    file.hunks.iter().any(|h| {
        let end = if h.new_lines == 0 {
            h.new_start
        } else {
            h.new_start + h.new_lines - 1
        };
        h.new_start <= lines.end && lines.start <= end
    })
}

/// Whether the line a note pins itself to is in the diff: a kept or
/// added line in the new file, a kept or removed one in the old.
fn in_diff(file: &FileChange, note: &Note) -> bool {
    file.hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .any(|l| match (note.old, l.kind) {
            (true, LineKind::Added) | (false, LineKind::Removed) => false,
            (true, _) => l.old_no == Some(note.line),
            (false, _) => l.new_no == Some(note.line),
        })
}

/// The text of line `line` of `path` in the diff `files`: in the old file
/// when `old`. `None` when the diff doesn't show it.
pub(crate) fn line_text(files: &[FileChange], path: &str, line: u32, old: bool) -> Option<String> {
    let file = files.iter().find(|f| name(f) == slash(path))?;
    file.hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .find(|l| match (old, l.kind) {
            (true, LineKind::Added) | (false, LineKind::Removed) => false,
            (true, _) => l.old_no == Some(line),
            (false, _) => l.new_no == Some(line),
        })
        .map(|l| l.content.clone())
}
