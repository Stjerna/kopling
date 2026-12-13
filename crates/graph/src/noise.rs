//! Finds the mechanical parts of a diff, so the UI can fade them: hunks
//! that only change formatting, code that moved, a name swapped for
//! another, and the same edit made in many files.
//!
//! It reads only the hunks, so it is quick, and gives the same answer
//! each time for the same diff.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use kopling_git::{ChangeStatus, FileChange, Hunk, LineKind};
use serde::Serialize;

/// A block of moved code needs this many non-trivial lines.
const MOVE_LINES: usize = 3;
/// A group of files with the same edit needs this many files.
const SAME_EDIT_FILES: usize = 3;
/// Lines longer than this are cut short in a group's label.
const LABEL_CHARS: usize = 40;

/// What kind of change a hunk makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HunkKind {
    /// Only whitespace or line breaks changed.
    Formatting,
    /// Every changed line moved here from elsewhere, or away from here.
    Moved,
    /// The only change is one name swapped for another.
    Renamed,
    /// Lines only removed, and not moved anywhere.
    Deleted,
    /// Anything else.
    NewLogic,
}

/// What a hunk does, for the hunk at the same place in `hunks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HunkNote {
    pub kind: HunkKind,
    /// For `renamed`: the old name and the new one.
    pub rename: Option<Rename>,
    /// Blocks of this hunk that moved, whatever its kind.
    pub moves: Vec<Move>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveWay {
    /// Removed here, added in `path`.
    To,
    /// Added here, removed from `path`.
    From,
}

/// A block of lines that moved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Move {
    pub way: MoveWay,
    /// The block's lines here: in the old file when it moved away, in the
    /// new file when it moved here. From 1.
    pub lines: Vec<u32>,
    /// The other end: a file in the diff, maybe this one.
    pub path: PathBuf,
    /// The block's lines there: in its new file when it moved there, in
    /// its old file when it came from there.
    pub there: Vec<u32>,
}

/// Files whose whole diff is the same mechanical edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SameEdit {
    /// What the edit is, like "renamed `foo` → `bar`".
    pub label: String,
    /// Sorted.
    pub paths: Vec<PathBuf>,
}

/// A line's text with all whitespace taken out.
fn normalize(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Blank lines, and lines with no letter or digit, like `}` or `);`.
fn trivial(text: &str) -> bool {
    !text.chars().any(char::is_alphanumeric)
}

/// Lines next to each other in one hunk, all removed or all added.
struct Run {
    file: usize,
    hunk: usize,
    kind: LineKind,
    /// Each line's index in the hunk, its number, and its normalized text.
    lines: Vec<(usize, u32, String)>,
}

fn runs_of(changes: &[&FileChange]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (file, change) in changes.iter().enumerate() {
        for (hunk, h) in change.hunks.iter().enumerate() {
            let mut last: Option<LineKind> = None;
            for (i, line) in h.lines.iter().enumerate() {
                let no = match line.kind {
                    LineKind::Context => {
                        last = None;
                        continue;
                    }
                    LineKind::Removed => line.old_no,
                    LineKind::Added => line.new_no,
                };
                let entry = (i, no.unwrap_or_default(), normalize(&line.content));
                if last == Some(line.kind) {
                    runs.last_mut()
                        .expect("a run was started")
                        .lines
                        .push(entry);
                } else {
                    runs.push(Run {
                        file,
                        hunk,
                        kind: line.kind,
                        lines: vec![entry],
                    });
                }
                last = Some(line.kind);
            }
        }
    }
    runs
}

/// What moving found: each hunk's moves, and which of its lines moved.
#[derive(Default)]
struct Moves {
    /// By (file, hunk).
    moves: HashMap<(usize, usize), Vec<Move>>,
    /// (file, hunk, line index in the hunk).
    moved: HashSet<(usize, usize, usize)>,
}

/// Matches blocks removed in one place and added in another. Goes through
/// removed runs in order, and takes the longest block at each line, so the
/// answer is the same each time.
fn find_moves(changes: &[&FileChange]) -> Moves {
    let runs = runs_of(changes);
    let added: Vec<usize> = (0..runs.len())
        .filter(|&r| runs[r].kind == LineKind::Added)
        .collect();
    // Where each non-trivial added text starts: (run, index in run).
    let mut starts: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    for &r in &added {
        for (j, (_, _, text)) in runs[r].lines.iter().enumerate() {
            if !trivial(text) {
                starts.entry(text.as_str()).or_default().push((r, j));
            }
        }
    }
    let mut used: HashMap<usize, Vec<bool>> = added
        .iter()
        .map(|&r| (r, vec![false; runs[r].lines.len()]))
        .collect();
    let mut found = Moves::default();
    for run in &runs {
        if run.kind != LineKind::Removed {
            continue;
        }
        let mut i = 0;
        while i < run.lines.len() {
            // (non-trivial lines, length, added run, index in it)
            let mut best: Option<(usize, usize, usize, usize)> = None;
            let text = run.lines[i].2.as_str();
            for &(a, j) in starts.get(text).map_or(&[][..], Vec::as_slice) {
                let other = &runs[a];
                // Within one hunk it is indenting, not moving.
                if (other.file, other.hunk) == (run.file, run.hunk) {
                    continue;
                }
                let free = &used[&a];
                let mut len = 0;
                let mut solid = 0;
                while i + len < run.lines.len()
                    && j + len < other.lines.len()
                    && !free[j + len]
                    && run.lines[i + len].2 == other.lines[j + len].2
                {
                    if !trivial(&run.lines[i + len].2) {
                        solid += 1;
                    }
                    len += 1;
                }
                if best.is_none_or(|(s, ..)| solid > s) {
                    best = Some((solid, len, a, j));
                }
            }
            let Some((_, len, a, j)) = best.filter(|&(s, ..)| s >= MOVE_LINES) else {
                i += 1;
                continue;
            };
            let other = &runs[a];
            let here = &run.lines[i..i + len];
            let there = &other.lines[j..j + len];
            let numbers = |lines: &[(usize, u32, String)]| lines.iter().map(|l| l.1).collect();
            found
                .moves
                .entry((run.file, run.hunk))
                .or_default()
                .push(Move {
                    way: MoveWay::To,
                    lines: numbers(here),
                    path: changes[other.file].path().to_path_buf(),
                    there: numbers(there),
                });
            found
                .moves
                .entry((other.file, other.hunk))
                .or_default()
                .push(Move {
                    way: MoveWay::From,
                    lines: numbers(there),
                    path: changes[run.file].path().to_path_buf(),
                    there: numbers(here),
                });
            for l in here {
                found.moved.insert((run.file, run.hunk, l.0));
            }
            for l in there {
                found.moved.insert((other.file, other.hunk, l.0));
            }
            let free = used.get_mut(&a).expect("every added run has a list");
            free[j..j + len].fill(true);
            i += len;
        }
    }
    // Moves into a hunk show in the order of its lines.
    for list in found.moves.values_mut() {
        list.sort_by_key(|m| m.lines.first().copied());
    }
    found
}

/// A line's parts: names, numbers, and each other character. Whitespace
/// is dropped.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut end = start + c.len_utf8();
        if is_word(c) {
            while let Some(&(i, next)) = chars.peek() {
                if !is_word(next) {
                    break;
                }
                end = i + next.len_utf8();
                chars.next();
            }
        }
        out.push(&text[start..end]);
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn is_name(token: &str) -> bool {
    token
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
}

/// The one name swapped for another, when removed and added lines pair up
/// one to one and differ only by it.
fn rename_in(hunk: &Hunk) -> Option<Rename> {
    let side = |kind| {
        hunk.lines
            .iter()
            .filter(move |l| l.kind == kind)
            .map(|l| l.content.as_str())
    };
    let removed: Vec<&str> = side(LineKind::Removed).collect();
    let added: Vec<&str> = side(LineKind::Added).collect();
    if removed.is_empty() || removed.len() != added.len() {
        return None;
    }
    let mut found: Option<Rename> = None;
    for (old, new) in removed.iter().zip(&added) {
        let (old, new) = (tokens(old), tokens(new));
        if old.len() != new.len() {
            return None;
        }
        for (a, b) in old.iter().zip(&new) {
            if a == b {
                continue;
            }
            if !is_name(a) || !is_name(b) {
                return None;
            }
            match &found {
                Some(r) if r.from != *a || r.to != *b => return None,
                Some(_) => {}
                None => {
                    found = Some(Rename {
                        from: a.to_string(),
                        to: b.to_string(),
                    })
                }
            }
        }
    }
    found
}

/// The removed and added lines of a hunk give the same text once
/// whitespace is taken out.
fn only_formatting(hunk: &Hunk) -> bool {
    let joined = |kind| -> String {
        hunk.lines
            .iter()
            .filter(|l| l.kind == kind)
            .map(|l| normalize(&l.content))
            .collect()
    };
    hunk.lines.iter().any(|l| l.kind != LineKind::Context)
        && joined(LineKind::Removed) == joined(LineKind::Added)
}

fn note_for(file: usize, h: usize, hunk: &Hunk, moves: &mut Moves) -> HunkNote {
    let list = moves.moves.remove(&(file, h)).unwrap_or_default();
    let changed = || {
        hunk.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind != LineKind::Context)
    };
    let all_moved = !list.is_empty()
        && changed().all(|(i, l)| trivial(&l.content) || moves.moved.contains(&(file, h, i)));
    let rename = rename_in(hunk);
    let kind = if only_formatting(hunk) {
        HunkKind::Formatting
    } else if all_moved {
        HunkKind::Moved
    } else if rename.is_some() {
        HunkKind::Renamed
    } else if changed().all(|(_, l)| l.kind == LineKind::Removed) {
        HunkKind::Deleted
    } else {
        HunkKind::NewLogic
    };
    HunkNote {
        rename: rename.filter(|_| kind == HunkKind::Renamed),
        kind,
        moves: list,
    }
}

/// A note for each hunk of each file, in the same order.
pub fn notes(changes: &[&FileChange]) -> Vec<Vec<HunkNote>> {
    let mut moves = find_moves(changes);
    changes
        .iter()
        .enumerate()
        .map(|(f, change)| {
            change
                .hunks
                .iter()
                .enumerate()
                .map(|(h, hunk)| note_for(f, h, hunk, &mut moves))
                .collect()
        })
        .collect()
}

/// What makes two files' edits the same.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Signature {
    Rename(Rename),
    /// The changed lines of every hunk: removed or not, and normalized.
    Lines(Vec<(bool, String)>),
}

fn changed_lines(hunk: &Hunk) -> Vec<(bool, String)> {
    hunk.lines
        .iter()
        .filter(|l| l.kind != LineKind::Context)
        .map(|l| (l.kind == LineKind::Removed, normalize(&l.content)))
        .collect()
}

/// The file's edit, when every hunk makes the same mechanical one.
fn signature(change: &FileChange, notes: &[HunkNote]) -> Option<Signature> {
    let edited = matches!(
        change.status,
        ChangeStatus::Modified | ChangeStatus::Renamed
    );
    if !edited || change.binary || change.hunks.is_empty() {
        return None;
    }
    let renames: Vec<&Rename> = notes.iter().filter_map(|n| n.rename.as_ref()).collect();
    if renames.len() == notes.len() && renames.iter().all(|r| *r == renames[0]) {
        return Some(Signature::Rename(renames[0].clone()));
    }
    let first = changed_lines(&change.hunks[0]);
    change
        .hunks
        .iter()
        .all(|h| changed_lines(h) == first)
        .then_some(Signature::Lines(first))
}

/// A line for a label: trimmed, and cut short when long.
fn short(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= LABEL_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(LABEL_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

fn label(signature: &Signature, example: &FileChange) -> String {
    match signature {
        Signature::Rename(r) => format!("renamed `{}` → `{}`", r.from, r.to),
        Signature::Lines(_) => {
            let lines = |kind| -> Vec<&str> {
                example.hunks[0]
                    .lines
                    .iter()
                    .filter(|l| l.kind == kind)
                    .map(|l| l.content.as_str())
                    .collect()
            };
            match (&lines(LineKind::Removed)[..], &lines(LineKind::Added)[..]) {
                ([old], [new]) => format!("changed `{}` → `{}`", short(old), short(new)),
                ([], [new]) => format!("added `{}`", short(new)),
                ([old], []) => format!("removed `{}`", short(old)),
                (old, new) => format!("the same edit, −{} +{} lines", old.len(), new.len()),
            }
        }
    }
}

/// Groups of 3 or more files whose whole diff is the same mechanical
/// edit. Sorted by their first path.
pub fn same_edits(changes: &[&FileChange], notes: &[Vec<HunkNote>]) -> Vec<SameEdit> {
    let mut groups: BTreeMap<Signature, Vec<usize>> = BTreeMap::new();
    for (i, (change, notes)) in changes.iter().zip(notes).enumerate() {
        if let Some(s) = signature(change, notes) {
            groups.entry(s).or_default().push(i);
        }
    }
    let mut out: Vec<SameEdit> = groups
        .into_iter()
        .filter(|(_, files)| files.len() >= SAME_EDIT_FILES)
        .map(|(signature, files)| {
            let mut paths: Vec<PathBuf> = files
                .iter()
                .map(|&i| changes[i].path().to_path_buf())
                .collect();
            paths.sort();
            SameEdit {
                label: label(&signature, changes[files[0]]),
                paths,
            }
        })
        .collect();
    out.sort_by(|a, b| a.paths.cmp(&b.paths));
    out
}

#[cfg(test)]
mod tests;
