//! What a live update changed, in words the note and History use, and
//! when a change in the repo needs a load. No GPUI.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use crate::api::live::Print;
use crate::graph::{DiffRange, FileNode, LineKind};

/// Updates kept in History, newest first. Older ones drop off.
pub const MAX_EVENTS: usize = 200;

/// Files a live update touched, by what happened to them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    /// No longer in the diff, like an edit that was undone.
    pub removed: Vec<String>,
}

impl News {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.removed.is_empty()
    }

    /// How many of the new and changed files `passes` leaves out: the
    /// note's "Filtered out" line.
    pub fn filtered_out(&self, passes: impl Fn(&str) -> bool) -> usize {
        self.added
            .iter()
            .chain(&self.changed)
            .filter(|p| !passes(p))
            .count()
    }

    /// The groups with files in them, with their labels, in order.
    pub fn groups(&self) -> impl Iterator<Item = (Group, &[String])> {
        [
            (Group::Added, &self.added),
            (Group::Changed, &self.changed),
            (Group::Removed, &self.removed),
        ]
        .into_iter()
        .filter(|(_, paths)| !paths.is_empty())
        .map(|(g, paths)| (g, paths.as_slice()))
    }
}

/// A group of files in the note and in History.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Added,
    Changed,
    Removed,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Added => "New",
            Group::Changed => "Changed",
            Group::Removed => "No longer changed",
        }
    }
}

/// One live update, kept so the viewer can look back at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub news: News,
    /// Seconds since 1970, like commit times.
    pub time: i64,
    /// Counts up, one per update in the tab.
    pub n: u64,
}

/// What a file's diff is, in a number: equal when the diff is the same.
pub fn signature(file: &FileNode) -> u64 {
    let mut h = DefaultHasher::new();
    file.status.hash(&mut h);
    file.old_path.hash(&mut h);
    for line in file.hunks.iter().flat_map(|hunk| &hunk.lines) {
        match line.kind {
            LineKind::Context => 'c',
            LineKind::Added => 'a',
            LineKind::Removed => 'r',
        }
        .hash(&mut h);
        line.content.hash(&mut h);
    }
    h.finish()
}

/// Paths whose diff differs between two loads, new files too, in the
/// order of `after`.
pub fn changed_paths(before: &[Arc<FileNode>], after: &[Arc<FileNode>]) -> Vec<String> {
    let old: HashMap<&str, u64> = before.iter().map(|f| (f.path(), signature(f))).collect();
    after
        .iter()
        .filter(|f| old.get(f.path()) != Some(&signature(f)))
        .map(|f| f.path().to_string())
        .collect()
}

/// Which files a live update added, changed or took out of the diff.
pub fn live_news(before: &[Arc<FileNode>], after: &[Arc<FileNode>]) -> News {
    let old: HashSet<&str> = before.iter().map(|f| f.path()).collect();
    let now: HashSet<&str> = after.iter().map(|f| f.path()).collect();
    let (changed, added) = changed_paths(before, after)
        .into_iter()
        .partition(|p| old.contains(p.as_str()));
    let removed = before
        .iter()
        .map(|f| f.path())
        .filter(|p| !now.contains(p))
        .map(str::to_string)
        .collect();
    News {
        added,
        changed,
        removed,
    }
}

/// `a` then `b`, each path once.
fn union(a: &[String], b: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(a.len() + b.len());
    for p in a.iter().chain(b) {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// Adds `next` to a note still showing, so a burst of edits reads as one.
pub fn merge_news(shown: Option<&News>, next: News) -> News {
    let Some(shown) = shown else { return next };
    let added: Vec<String> = union(&shown.added, &next.added)
        .into_iter()
        .filter(|p| !next.removed.contains(p))
        .collect();
    let removed: Vec<String> = union(&shown.removed, &next.removed)
        .into_iter()
        .filter(|p| !next.added.contains(p))
        .collect();
    let changed = union(&shown.changed, &next.changed)
        .into_iter()
        .filter(|p| !added.contains(p) && !removed.contains(p))
        .collect();
    News {
        added,
        changed,
        removed,
    }
}

/// Whether a repo change can change what `range` shows.
pub fn affects(range: &DiffRange, before: &Print, after: &Print) -> bool {
    if before.head != after.head || before.refs != after.refs {
        return true;
    }
    *range == DiffRange::Uncommitted && before.worktree != after.worktree
}

/// Whether the Live switch shows for `range`: only where changes show as
/// they happen. Uncommitted changes, and pull requests, which live mode
/// downloads again when new commits are pushed (`github::review`).
pub fn can_follow(range: &DiffRange) -> bool {
    *range == DiffRange::Uncommitted || range.change_number().is_some()
}

/// The key a repo and range's History is kept under, so going back to a
/// range shows its History again.
pub fn history_key(repo: &str, range: &DiffRange) -> String {
    let fields: Vec<String> = range
        .fields()
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    format!("{repo}\n{}", fields.join("&"))
}

/// What a live update means, from the print the canvas last followed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// Load the changes again, quietly.
    pub load: bool,
    /// Uncommitted changes were committed: their History is done.
    pub committed: bool,
}

/// What to do when the repo's state goes from `last` to `next`, with
/// `range` showing. Nothing for the first print, which only says where
/// the repo is.
pub fn step(range: &DiffRange, last: Option<&Print>, next: &Print) -> Step {
    let Some(last) = last else {
        return Step::default();
    };
    Step {
        load: affects(range, last, next),
        committed: last.head != next.head && *range == DiffRange::Uncommitted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Hunk, Line};

    fn file(path: &str) -> Arc<FileNode> {
        Arc::new(FileNode {
            status: "modified".into(),
            old_path: Some(path.into()),
            new_path: Some(path.into()),
            ..FileNode::default()
        })
    }

    fn with_line(path: &str, text: &str) -> Arc<FileNode> {
        let mut f = (*file(path)).clone();
        f.hunks = vec![Hunk {
            old_start: 1,
            old_lines: 0,
            new_start: 1,
            new_lines: 1,
            lines: vec![Line {
                kind: LineKind::Added,
                old_no: None,
                new_no: Some(1),
                content: text.into(),
            }],
        }];
        Arc::new(f)
    }

    fn news(added: &[&str], changed: &[&str], removed: &[&str]) -> News {
        let v = |s: &[&str]| s.iter().map(|p| p.to_string()).collect();
        News {
            added: v(added),
            changed: v(changed),
            removed: v(removed),
        }
    }

    #[test]
    fn says_which_files_were_added_changed_and_taken_out() {
        let before = [file("a.ts"), file("b.ts"), file("c.ts")];
        let after = [file("a.ts"), with_line("b.ts", "other"), file("d.ts")];
        assert_eq!(
            live_news(&before, &after),
            news(&["d.ts"], &["b.ts"], &["c.ts"])
        );
        assert_eq!(changed_paths(&before, &after), vec!["b.ts", "d.ts"]);
    }

    #[test]
    fn says_nothing_when_nothing_changed() {
        let news = live_news(&[file("a.ts")], &[file("a.ts")]);
        assert!(news.is_empty());
    }

    #[test]
    fn adds_a_burst_of_edits_into_one_note() {
        let first = news(&["a.ts"], &["b.ts"], &[]);
        let next = news(&[], &["c.ts"], &[]);
        assert_eq!(
            merge_news(Some(&first), next.clone()),
            news(&["a.ts"], &["b.ts", "c.ts"], &[])
        );
        assert_eq!(merge_news(None, next.clone()), next);
    }

    #[test]
    fn drops_a_file_that_was_added_and_then_taken_out_again() {
        let first = news(&["a.ts"], &[], &[]);
        let next = news(&[], &[], &["a.ts"]);
        assert_eq!(merge_news(Some(&first), next), news(&[], &[], &["a.ts"]));
    }

    #[test]
    fn does_not_list_a_file_as_changed_when_it_is_also_added() {
        let first = news(&[], &[], &["a.ts"]);
        let next = news(&["a.ts"], &["a.ts"], &[]);
        assert_eq!(merge_news(Some(&first), next), news(&["a.ts"], &[], &[]));
    }

    fn print(head: &str, refs: &str, worktree: &str) -> Print {
        Print {
            head: Some(head.into()),
            refs: refs.into(),
            worktree: worktree.into(),
        }
    }

    #[test]
    fn an_edit_loads_only_uncommitted_changes() {
        let (a, b) = (print("h", "r", "1"), print("h", "r", "2"));
        let last = DiffRange::LastCommits { n: 1 };
        assert!(affects(&DiffRange::Uncommitted, &a, &b));
        assert!(!affects(&last, &a, &b));
        assert!(affects(&last, &a, &print("h2", "r", "1")));
        assert!(affects(&last, &a, &print("h", "r2", "1")));
    }

    #[test]
    fn the_first_print_only_says_where_the_repo_is() {
        let range = DiffRange::Uncommitted;
        let a = print("h", "r", "1");
        assert_eq!(step(&range, None, &a), Step::default());
        assert_eq!(step(&range, Some(&a), &a), Step::default());
        let edit = step(&range, Some(&a), &print("h", "r", "2"));
        assert!(edit.load && !edit.committed);
        let commit = step(&range, Some(&a), &print("h2", "r", "3"));
        assert!(commit.load && commit.committed);
        let other = step(
            &DiffRange::LastCommits { n: 2 },
            Some(&a),
            &print("h2", "r", "3"),
        );
        assert!(other.load && !other.committed);
    }

    #[test]
    fn each_range_keeps_its_own_history() {
        let a = history_key("/r", &DiffRange::Uncommitted);
        let b = history_key("/r", &DiffRange::LastCommits { n: 2 });
        assert_ne!(a, b);
        assert_eq!(a, history_key("/r", &DiffRange::Uncommitted));
    }

    #[test]
    fn filtered_out_counts_new_and_changed_files_only() {
        let news = News {
            added: vec!["a".into()],
            changed: vec!["b".into(), "c".into()],
            removed: vec!["d".into()],
        };
        assert_eq!(news.filtered_out(|p| p == "b"), 2);
        assert_eq!(news.filtered_out(|_| true), 0);
    }

    #[test]
    fn groups_list_only_what_has_files() {
        let n = news(&[], &["b.ts"], &["c.ts"]);
        let labels: Vec<&str> = n.groups().map(|(g, _)| g.label()).collect();
        assert_eq!(labels, ["Changed", "No longer changed"]);
    }
}
