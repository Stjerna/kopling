//! Kopling's own comments as a place comments live, and the threads the
//! Comments panel lists.
//!
//! A place is where line comments go: kopling's store here, and later a
//! pull request on GitHub (`github-review`). The panel lists threads from
//! every place; the diff shows each place's threads under their lines.
//!
//! No GPUI.

use super::data::{Comment, CommentSide, LineAt, Scope, Thread};
use crate::diff::data::{Code, LineKind};

/// Where kopling comments live, for the thread label when a file has
/// several places.
pub const PLACE: &str = "kopling";

/// Who the user is in the store: comments from the canvas are by `you`.
pub const YOU: &str = "you";

/// The threads on `path` that were written on the range named `label`.
pub fn threads_on<'a>(threads: &'a [Thread], path: &str, label: &str) -> Vec<&'a Thread> {
    threads
        .iter()
        .filter(|t| t.root().path == path && t.root().range == label)
        .collect()
}

/// Where a diff line takes a comment: removed lines on the old side, the
/// rest on the new. `None` for a line without a number there.
pub fn line_at(code: &Code) -> Option<LineAt> {
    let removed = code.kind == LineKind::Removed;
    let (no, side) = if removed {
        (code.old_no, CommentSide::Old)
    } else {
        (code.new_no, CommentSide::New)
    };
    no.map(|line| LineAt { line, side })
}

/// Whether `c` was written on the line `at`.
pub fn on_line(c: &Comment, at: LineAt) -> bool {
    c.line == at.line && c.side == at.side
}

/// A thread for the panel, from any place. Its first comment comes
/// first.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelThread {
    pub place: &'static str,
    /// The repo it is in, as the tab opened it.
    pub repo: String,
    pub comments: Vec<Comment>,
    pub resolved: bool,
    /// The range it was written on, by name. `None` when it belongs to
    /// the range shown, like a pull request's.
    pub range: Option<String>,
}

impl PanelThread {
    pub fn root(&self) -> &Comment {
        &self.comments[0]
    }
}

/// Kopling's threads in the tab's repos, for the panel.
pub fn kopling_threads(by_repo: &[(String, Vec<Thread>)]) -> Vec<PanelThread> {
    by_repo
        .iter()
        .flat_map(|(repo, threads)| {
            threads.iter().map(move |t| PanelThread {
                place: PLACE,
                repo: repo.clone(),
                comments: t.comments.clone(),
                resolved: t.resolved(),
                range: Some(t.root().range.clone()),
            })
        })
        .collect()
}

/// How many threads are not resolved.
pub fn open_count(threads: &[PanelThread]) -> usize {
    threads.iter().filter(|t| !t.resolved).count()
}

/// A repo on the canvas: the folder its files sit in (`key`, empty with
/// one repo), and its range's name.
pub struct Part<'a> {
    pub repo: &'a str,
    pub key: &'a str,
    pub label: &'a str,
}

/// A thread in the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub thread: PanelThread,
    /// The canvas path to open, or `None` when its file isn't on the
    /// canvas.
    pub canvas_path: Option<String>,
    /// True when it was written on the range the repo shows now.
    pub on_range: bool,
}

/// The threads for the panel: open ones first, those on the whole
/// change first among them, then newest first.
pub fn list_threads(
    threads: Vec<PanelThread>,
    parts: &[Part],
    in_diff: impl Fn(&str) -> bool,
) -> Vec<Listed> {
    let mut listed: Vec<Listed> = threads
        .into_iter()
        .map(|t| {
            let part = parts.iter().find(|p| p.repo == t.repo);
            let path = part.map(|p| match p.key {
                "" => t.root().path.clone(),
                key => format!("{key}/{}", t.root().path),
            });
            let on_range = match &t.range {
                None => true,
                Some(range) => part.is_some_and(|p| p.label == range),
            };
            Listed {
                canvas_path: path.filter(|p| in_diff(p)),
                on_range,
                thread: t,
            }
        })
        .collect();
    listed.sort_by(|a, b| {
        let (a, b) = (&a.thread, &b.thread);
        let on_lines = |t: &PanelThread| t.root().scope == Scope::Line;
        a.resolved
            .cmp(&b.resolved)
            .then_with(|| on_lines(a).cmp(&on_lines(b)))
            .then_with(|| b.root().created_at.cmp(&a.root().created_at))
            .then_with(|| b.root().id.cmp(&a.root().id))
    });
    listed
}

/// The threads among `posted`, each its first comment and then its
/// answers. A reply whose first comment isn't there starts its own.
pub fn threads(posted: &[Comment]) -> Vec<Vec<&Comment>> {
    let has = |id: u64| posted.iter().any(|c| c.id == id);
    posted
        .iter()
        .filter(|c| c.reply_to.is_none_or(|to| !has(to)))
        .map(|root| {
            std::iter::once(root)
                .chain(posted.iter().filter(|c| c.reply_to == Some(root.id)))
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: u64) -> Comment {
        Comment {
            id,
            reply_to: None,
            range: "Uncommitted changes".into(),
            path: "src/a.ts".into(),
            line: 3,
            side: CommentSide::New,
            body: format!("comment {id}"),
            author: "you".into(),
            created_at: "2026-11-01T12:00:00Z".into(),
            resolved: false,
            url: String::new(),
            reactions: Vec::new(),
            scope: Default::default(),
            sent_to: None,
            place: Default::default(),
        }
    }

    fn with(id: u64, f: impl FnOnce(&mut Comment)) -> Comment {
        let mut c = comment(id);
        f(&mut c);
        c
    }

    fn thread(comments: Vec<Comment>) -> Thread {
        Thread { comments }
    }

    fn ids(listed: &[Listed]) -> Vec<u64> {
        listed.iter().map(|t| t.thread.root().id).collect()
    }

    #[test]
    fn threads_on_keeps_the_threads_on_the_file_and_range() {
        let all = [
            thread(vec![comment(1)]),
            thread(vec![with(2, |c| c.path = "src/b.ts".into())]),
            thread(vec![with(3, |c| c.range = "PR #7".into())]),
        ];
        let on: Vec<u64> = threads_on(&all, "src/a.ts", "Uncommitted changes")
            .iter()
            .map(|t| t.root().id)
            .collect();
        assert_eq!(on, [1]);
    }

    #[test]
    fn open_count_counts_threads_not_resolved() {
        let by_repo = [(
            "/r".to_string(),
            vec![
                thread(vec![comment(1)]),
                thread(vec![with(2, |c| c.resolved = true)]),
            ],
        )];
        assert_eq!(open_count(&kopling_threads(&by_repo)), 1);
    }

    fn two_repos() -> [(String, Vec<Thread>); 2] {
        [
            (
                "/r".into(),
                vec![
                    thread(vec![comment(1)]),
                    thread(vec![with(2, |c| c.resolved = true)]),
                    thread(vec![with(3, |c| c.range = "PR #7".into())]),
                ],
            ),
            (
                "/other".into(),
                vec![thread(vec![with(4, |c| c.path = "x.ts".into())])],
            ),
        ]
    }

    const PARTS: [Part; 2] = [
        Part {
            repo: "/r",
            key: "r",
            label: "Uncommitted changes",
        },
        Part {
            repo: "/other",
            key: "other",
            label: "Uncommitted changes",
        },
    ];

    #[test]
    fn list_threads_puts_open_threads_first_newest_first() {
        let listed = list_threads(kopling_threads(&two_repos()), &PARTS, |_| true);
        assert_eq!(ids(&listed), [4, 3, 1, 2]);
    }

    #[test]
    fn open_threads_on_the_whole_change_come_first() {
        let mut repos = two_repos();
        // The oldest open one, on the whole change.
        for c in &mut repos[0].1[0].comments {
            c.scope = Scope::Change;
        }
        let listed = list_threads(kopling_threads(&repos), &PARTS, |_| true);
        // Then the others, newest first; resolved ones still last.
        assert_eq!(ids(&listed), [1, 4, 3, 2]);
    }

    #[test]
    fn list_threads_names_the_canvas_path_when_the_file_is_on_the_canvas() {
        let listed = list_threads(kopling_threads(&two_repos()), &PARTS, |p| p == "r/src/a.ts");
        let by_id = |id| listed.iter().find(|t| t.thread.root().id == id).unwrap();
        assert_eq!(by_id(1).canvas_path.as_deref(), Some("r/src/a.ts"));
        assert_eq!(by_id(4).canvas_path, None);
    }

    #[test]
    fn list_threads_says_when_a_thread_was_written_on_another_range() {
        let listed = list_threads(kopling_threads(&two_repos()), &PARTS, |_| true);
        let by_id = |id| listed.iter().find(|t| t.thread.root().id == id).unwrap();
        assert!(by_id(1).on_range);
        assert!(!by_id(3).on_range);
    }

    #[test]
    fn list_threads_uses_the_path_as_it_is_with_one_repo() {
        let by_repo = [("/r".to_string(), vec![thread(vec![comment(1)])])];
        let parts = [Part {
            repo: "/r",
            key: "",
            label: "x",
        }];
        let listed = list_threads(kopling_threads(&by_repo), &parts, |_| true);
        assert_eq!(listed[0].canvas_path.as_deref(), Some("src/a.ts"));
    }

    fn github(id: u64, created_at: &str) -> PanelThread {
        PanelThread {
            place: "GitHub",
            repo: "/r".into(),
            comments: vec![with(id, |c| c.created_at = created_at.into())],
            resolved: false,
            range: None,
        }
    }

    #[test]
    fn threads_from_another_place_belong_to_the_range_shown() {
        let parts = [Part {
            repo: "/r",
            key: "",
            label: "PR #7",
        }];
        let listed = list_threads(vec![github(9, "2026-11-01T12:00:00Z")], &parts, |_| true);
        assert!(listed[0].on_range);
        assert_eq!(listed[0].canvas_path.as_deref(), Some("src/a.ts"));
    }

    #[test]
    fn threads_from_another_place_sort_with_koplings_by_time() {
        let parts = [Part {
            repo: "/r",
            key: "",
            label: "PR #7",
        }];
        let by_repo = [(
            "/r".to_string(),
            vec![thread(vec![with(1, |c| {
                c.created_at = "2026-11-01T11:00:00Z".into()
            })])],
        )];
        let mut all = kopling_threads(&by_repo);
        all.push(github(50, "2026-11-01T10:00:00Z"));
        all.push(github(51, "2026-11-01T12:00:00Z"));
        let listed = list_threads(all, &parts, |_| true);
        let named: Vec<String> = listed
            .iter()
            .map(|t| format!("{} {}", t.thread.place, t.thread.root().id))
            .collect();
        assert_eq!(named, ["GitHub 51", "kopling 1", "GitHub 50"]);
    }

    #[test]
    fn threads_group_answers_under_their_first_comment() {
        let posted = [
            comment(1),
            with(2, |c| c.reply_to = Some(1)),
            comment(3),
            // Its first comment is gone: it starts its own.
            with(4, |c| c.reply_to = Some(99)),
        ];
        let got: Vec<Vec<u64>> = threads(&posted)
            .iter()
            .map(|t| t.iter().map(|c| c.id).collect())
            .collect();
        assert_eq!(got, [vec![1, 2], vec![3], vec![4]]);
    }

    #[test]
    fn a_removed_line_takes_comments_on_the_old_side() {
        let code = |kind, old_no, new_no| Code {
            kind,
            old_no,
            new_no,
            text: String::new(),
            source: String::new(),
            colors: Vec::new(),
            changed: Vec::new(),
            quiet: false,
            hunk: 0,
        };
        assert_eq!(
            line_at(&code(LineKind::Removed, Some(5), None)),
            Some(LineAt {
                line: 5,
                side: CommentSide::Old
            })
        );
        assert_eq!(
            line_at(&code(LineKind::Context, Some(5), Some(7))),
            Some(LineAt {
                line: 7,
                side: CommentSide::New
            })
        );
        assert_eq!(line_at(&code(LineKind::Added, None, None)), None);
    }
}
