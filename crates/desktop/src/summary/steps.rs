//! The summary's steps: the change split by its agent into steps, in the
//! order to read them. The Summary panel lists them with a box to tick
//! each. A picked step narrows the canvas to its files, through the
//! filters (`Given::part`), and **N** walks them. **.** and **,** go to
//! the next and the previous step, **1** to **9** pick one, **0** shows
//! the whole change again.
//!
//! The steps of every repo on the canvas, one after the other, in the
//! tab's order. No GPUI.

use std::collections::HashSet;
use std::rc::Rc;

use super::data::{StepLines, StepNote, View};
use crate::graph::{FileNode, LineKind};

/// A step on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct TabStep {
    /// Its repo's key, its number in its summary and its title: the same
    /// while a summary is written again with the same steps.
    pub id: String,
    /// Its repo's key on the canvas.
    pub key: String,
    /// When its summary was written: its ticks belong to that summary.
    pub created_at: String,
    /// From 0, in its summary.
    pub index: usize,
    pub title: String,
    pub why: String,
    /// Its files by canvas path, each with its lines.
    pub files: Vec<(String, Option<StepLines>)>,
    /// Its files by canvas path, each once, in order.
    pub paths: Vec<String>,
    /// Its notes on lines, by canvas path.
    pub notes: Vec<StepNote>,
    /// Its summary is out of date: notes find their lines by their text.
    pub stale: bool,
}

impl TabStep {
    /// Its key in the checklist, the same for the same step.
    pub fn tick_key(&self) -> String {
        format!("step:{}:{}", self.index, self.title)
    }
}

/// Every step of `views`, in order. Their paths have the repo's key in
/// front already.
pub fn steps_of(views: &[(String, Rc<View>)]) -> Vec<TabStep> {
    let mut out = Vec::new();
    for (key, view) in views {
        for (index, step) in view.steps.iter().enumerate() {
            let files: Vec<(String, Option<StepLines>)> = step
                .files
                .iter()
                .map(|f| (f.path.clone(), f.lines))
                .collect();
            let mut seen = HashSet::new();
            let paths = files
                .iter()
                .filter(|(p, _)| seen.insert(p.clone()))
                .map(|(p, _)| p.clone())
                .collect();
            out.push(TabStep {
                id: format!("{key}#{index}:{}", step.title),
                key: key.clone(),
                created_at: view.created_at.clone(),
                index,
                title: step.title.clone(),
                why: step.why.clone(),
                files,
                paths,
                notes: step.notes.clone(),
                stale: view.out_of_date,
            });
        }
    }
    out
}

/// The changed files in the order to review them: step by step, then
/// the files no step names, in reading order. A file in several steps
/// comes in the first. Files that aren't in `order` (not changed, or not
/// on the canvas) are left out.
pub fn review_order(steps: &[TabStep], order: &[String]) -> Vec<String> {
    let changed: HashSet<&str> = order.iter().map(String::as_str).collect();
    let mut seen = HashSet::new();
    steps
        .iter()
        .flat_map(|s| &s.paths)
        .filter(|p| changed.contains(p.as_str()))
        .chain(order)
        .filter(|p| seen.insert(p.as_str()))
        .cloned()
        .collect()
}

/// The step in `steps` that `picked` became, after the summary was
/// written again: the same id, else the same title in the same repo.
pub fn follow<'a>(picked: &TabStep, steps: &'a [TabStep]) -> Option<&'a TabStep> {
    steps.iter().find(|s| s.id == picked.id).or_else(|| {
        steps
            .iter()
            .find(|s| s.key == picked.key && s.title == picked.title)
    })
}

/// The step **.** (`forward`) or **,** goes to from `at`. With none
/// picked, **.** goes to the first and **,** to the last. `None` past
/// either end.
pub fn neighbor(count: usize, at: Option<usize>, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match (at, forward) {
        (None, true) => Some(0),
        (None, false) => Some(count - 1),
        (Some(i), true) => (i + 1 < count).then_some(i + 1),
        (Some(i), false) => i.checked_sub(1),
    }
}

/// The changed files of the repo `key` that no step names, in `order`.
/// Empty when the repo's summary has no steps.
pub fn not_in_steps(steps: &[TabStep], key: &str, order: &[String]) -> Vec<String> {
    let own: Vec<&TabStep> = steps.iter().filter(|s| s.key == key).collect();
    if own.is_empty() {
        return Vec::new();
    }
    let named: HashSet<&str> = own
        .iter()
        .flat_map(|s| s.paths.iter().map(String::as_str))
        .collect();
    let prefix = format!("{key}/");
    order
        .iter()
        .filter(|p| key.is_empty() || p.starts_with(&prefix))
        .filter(|p| !named.contains(p.as_str()))
        .cloned()
        .collect()
}

/// How many of `paths` are in `reviewed`.
pub fn reviewed_count(paths: &[String], reviewed: &HashSet<String>) -> usize {
    paths.iter().filter(|p| reviewed.contains(*p)).count()
}

/// The steps `path` is in whose changed files are all in `reviewed`.
/// `changed` says which paths are changed files: a step's other files
/// don't count.
pub fn done_by<'a>(
    steps: &'a [TabStep],
    path: &str,
    reviewed: &HashSet<String>,
    changed: impl Fn(&str) -> bool,
) -> Vec<&'a TabStep> {
    steps
        .iter()
        .filter(|s| s.paths.iter().any(|p| p == path))
        .filter(|s| {
            s.paths
                .iter()
                .filter(|p| changed(p))
                .all(|p| reviewed.contains(p))
        })
        .collect()
}

/// A step's note on a line of the open file, as the diff shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineNote {
    /// "2.3": step 2's third note.
    pub label: String,
    /// From 1: in the new file, or in the old one when `old`.
    pub line: u32,
    pub old: bool,
    pub text: String,
    /// In a step other than the picked one: it shows faded.
    pub faded: bool,
}

/// Where a note shows now: its line, from 1, on its side. In a summary
/// that is up to date, the line it was given. Once the diff moved on
/// (`stale`), the line in `file`'s diff with the note's text, nearest
/// its old place; `None` when no line has it, or the note kept no text.
pub fn place(note: &StepNote, stale: bool, file: Option<&FileNode>) -> Option<u32> {
    if !stale {
        return Some(note.line);
    }
    let code = note.code.as_deref()?;
    file?
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter(|l| l.content == code)
        .filter_map(|l| match (note.old, l.kind) {
            (true, LineKind::Added) | (false, LineKind::Removed) => None,
            (true, _) => l.old_no,
            (false, _) => l.new_no,
        })
        .min_by_key(|&n| n.abs_diff(note.line))
}

/// The notes of every step on the file `path` (a canvas path), in step
/// order, each on the line it shows on now (see [`place`]). With a step
/// picked, the other steps' notes are faded.
pub fn notes_on(
    steps: &[TabStep],
    picked: Option<&str>,
    path: &str,
    file: Option<&FileNode>,
) -> Vec<LineNote> {
    let mut out = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        for (j, n) in step.notes.iter().enumerate() {
            if n.path != path {
                continue;
            }
            if let Some(line) = place(n, step.stale, file) {
                out.push(LineNote {
                    label: format!("{}.{}", i + 1, j + 1),
                    line,
                    old: n.old,
                    text: n.text.clone(),
                    faded: picked.is_some_and(|p| p != step.id),
                });
            }
        }
    }
    out
}

/// Room left above or below a step brought into view.
const REVEAL_ROOM: f32 = 12.0;

/// The scroll offset (negative, down from 0) that brings a row into a
/// view, as little as it takes: `None` when it shows already. A row
/// taller than the view lines up with its top. Tops and bottoms are on
/// the screen, as drawn at `offset`.
pub fn reveal(view: (f32, f32), row: (f32, f32), offset: f32) -> Option<f32> {
    let (view_top, view_bottom) = view;
    let (row_top, row_bottom) = row;
    let shift = if row_top < view_top || row_bottom - row_top > view_bottom - view_top {
        view_top - row_top + REVEAL_ROOM
    } else if row_bottom > view_bottom {
        view_bottom - row_bottom - REVEAL_ROOM
    } else {
        return None;
    };
    Some((offset + shift).min(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::summary::data::{Step, StepFile};

    fn view(created_at: &str, steps: &[(&str, &[&str])]) -> Rc<View> {
        Rc::new(View {
            out_of_date: false,
            not_mentioned: Vec::new(),
            author: "agent".into(),
            created_at: created_at.into(),
            body: String::new(),
            flags: Vec::new(),
            steps: steps
                .iter()
                .map(|(title, files)| Step {
                    title: (*title).into(),
                    why: String::new(),
                    notes: Vec::new(),
                    files: files
                        .iter()
                        .map(|p| StepFile {
                            path: (*p).into(),
                            lines: None,
                        })
                        .collect(),
                })
                .collect(),
            key: String::new(),
        })
    }

    #[test]
    fn notes_on_a_file_are_numbered_by_step_and_fade_outside_the_picked_one() {
        use crate::summary::data::StepNote;
        let mut v = (*view("t", &[("One", &["a.rs"]), ("Two", &["a.rs"])])).clone();
        let note = |path: &str, line| StepNote {
            path: path.into(),
            line,
            old: false,
            text: "x".into(),
            code: None,
        };
        v.steps[0].notes = vec![note("a.rs", 3), note("b.rs", 4)];
        v.steps[1].notes = vec![note("a.rs", 9)];
        let steps = steps_of(&[(String::new(), Rc::new(v.clone()))]);
        let notes = notes_on(&steps, Some(&steps[1].id), "a.rs", None);
        let told: Vec<(&str, u32, bool)> = notes
            .iter()
            .map(|n| (n.label.as_str(), n.line, n.faded))
            .collect();
        assert_eq!(told, [("1.1", 3, true), ("2.1", 9, false)]);
        // Out of date, and the notes kept no text: no place to show.
        v.out_of_date = true;
        let steps = steps_of(&[(String::new(), Rc::new(v))]);
        assert!(notes_on(&steps, None, "a.rs", None).is_empty());
    }

    #[test]
    fn reveal_scrolls_only_as_far_as_it_takes() {
        // In view: no scroll.
        assert_eq!(reveal((100.0, 500.0), (200.0, 260.0), -40.0), None);
        // Below: up until its bottom shows, with room.
        assert_eq!(reveal((100.0, 500.0), (480.0, 540.0), 0.0), Some(-52.0));
        // Above: down until its top shows, never past the start.
        assert_eq!(reveal((100.0, 500.0), (60.0, 120.0), -100.0), Some(-48.0));
        assert_eq!(reveal((100.0, 500.0), (90.0, 120.0), -5.0), Some(0.0));
        // Taller than the view: its top.
        assert_eq!(reveal((100.0, 200.0), (150.0, 400.0), -10.0), Some(-48.0));
    }

    #[test]
    fn a_step_is_done_once_its_changed_files_are_reviewed() {
        let views = vec![(
            String::new(),
            view(
                "t",
                &[
                    ("One", &["a.rs", "b.rs"]),
                    ("Two", &["b.rs", "gone.rs"]),
                    ("Three", &["c.rs"]),
                ],
            ),
        )];
        let steps = steps_of(&views);
        let changed = |p: &str| p != "gone.rs";
        let titles = |done: Vec<&TabStep>| done.iter().map(|s| s.title.clone()).collect::<Vec<_>>();
        let reviewed: HashSet<String> = ["b.rs".to_string()].into();
        // One still has a.rs to go; Two's other file isn't changed.
        assert_eq!(titles(done_by(&steps, "b.rs", &reviewed, changed)), ["Two"]);
        let reviewed: HashSet<String> = ["a.rs".to_string(), "b.rs".to_string()].into();
        assert_eq!(titles(done_by(&steps, "a.rs", &reviewed, changed)), ["One"]);
        // Only the steps the file is in.
        assert!(done_by(&steps, "c.rs", &reviewed, changed).is_empty());
    }

    #[test]
    fn a_stale_note_finds_the_line_with_its_text_nearest_its_old_place() {
        use crate::graph::{Hunk, Line};
        let line = |kind, old_no, new_no, content: &str| Line {
            kind,
            old_no,
            new_no,
            content: content.into(),
        };
        let file = FileNode {
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 3,
                new_start: 1,
                new_lines: 4,
                lines: vec![
                    line(LineKind::Added, None, Some(1), "x"),
                    line(LineKind::Context, Some(1), Some(2), "x"),
                    line(LineKind::Removed, Some(2), None, "gone"),
                    line(LineKind::Added, None, Some(3), "y"),
                    line(LineKind::Added, None, Some(9), "x"),
                ],
            }],
            ..FileNode::default()
        };
        let note = |line, old, code: Option<&str>| StepNote {
            path: "a.rs".into(),
            line,
            old,
            text: "t".into(),
            code: code.map(Into::into),
        };
        // Up to date: where it was given.
        assert_eq!(place(&note(5, false, None), false, None), Some(5));
        // Moved on: the nearest line with its text, on its side.
        assert_eq!(
            place(&note(7, false, Some("x")), true, Some(&file)),
            Some(9)
        );
        assert_eq!(
            place(&note(2, false, Some("x")), true, Some(&file)),
            Some(2)
        );
        assert_eq!(
            place(&note(5, true, Some("gone")), true, Some(&file)),
            Some(2)
        );
        assert_eq!(
            place(&note(3, false, Some("gone")), true, Some(&file)),
            None
        );
        // No text kept, or no file: nowhere.
        assert_eq!(place(&note(3, false, None), true, Some(&file)), None);
        assert_eq!(place(&note(3, false, Some("y")), true, None), None);
    }

    fn strings(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn steps_of_every_repo_in_order() {
        let views = vec![
            (
                "api".to_string(),
                view("t1", &[("One", &["api/a.rs", "api/a.rs", "api/b.rs"])]),
            ),
            ("web".to_string(), view("t2", &[("Two", &["web/c.ts"])])),
        ];
        let steps = steps_of(&views);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].id, "api#0:One");
        // A file twice, with other lines, is one path.
        assert_eq!(steps[0].files.len(), 3);
        assert_eq!(steps[0].paths, strings(&["api/a.rs", "api/b.rs"]));
        assert_eq!(
            (steps[1].key.as_str(), steps[1].created_at.as_str()),
            ("web", "t2")
        );
        assert_eq!(steps[1].tick_key(), "step:0:Two");
    }

    #[test]
    fn review_order_goes_step_by_step_then_the_rest() {
        let views = vec![(
            String::new(),
            view("t", &[("B", &["b", "gone"]), ("A", &["a", "b"])]),
        )];
        let steps = steps_of(&views);
        let order = strings(&["a", "b", "c"]);
        // "gone" isn't changed: left out. "b" comes in its first step.
        assert_eq!(review_order(&steps, &order), strings(&["b", "a", "c"]));
        assert_eq!(review_order(&[], &order), order);
    }

    #[test]
    fn a_picked_step_follows_a_new_summary() {
        let old = steps_of(&[(String::new(), view("t1", &[("A", &["a"]), ("B", &["b"])]))]);
        let new = steps_of(&[(String::new(), view("t2", &[("B", &["b", "c"])]))]);
        // Same title, other number.
        assert_eq!(follow(&old[1], &new).unwrap().paths, strings(&["b", "c"]));
        assert!(follow(&old[0], &new).is_none());
    }

    #[test]
    fn neighbors_stop_at_the_ends() {
        assert_eq!(neighbor(3, None, true), Some(0));
        assert_eq!(neighbor(3, None, false), Some(2));
        assert_eq!(neighbor(3, Some(1), true), Some(2));
        assert_eq!(neighbor(3, Some(2), true), None);
        assert_eq!(neighbor(3, Some(0), false), None);
        assert_eq!(neighbor(0, None, true), None);
    }

    #[test]
    fn files_no_step_names_by_repo() {
        let views = vec![
            ("api".to_string(), view("t", &[("A", &["api/a.rs"])])),
            ("web".to_string(), view("t", &[])),
        ];
        let steps = steps_of(&views);
        let order = strings(&["api/a.rs", "api/b.rs", "web/c.ts"]);
        assert_eq!(not_in_steps(&steps, "api", &order), strings(&["api/b.rs"]));
        // No steps: nothing to say.
        assert!(not_in_steps(&steps, "web", &order).is_empty());
        let one = steps_of(&[(String::new(), view("t", &[("A", &["a"])]))]);
        assert_eq!(
            not_in_steps(&one, "", &strings(&["a", "b"])),
            strings(&["b"])
        );
    }
}
