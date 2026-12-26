//! The threads under their lines in the diff panel, as rows that are all
//! one height:
//!
//! - each comment a card: a head row (who, when, its tools), then its
//!   text, a line a row, wrapped to the card, then its reactions on
//!   GitHub;
//! - answers indented under the first comment;
//! - then Reply and Resolve, or the form to reply;
//! - a resolved thread folded to one row, until **Show**;
//! - the form for a new comment after the line's threads.
//!
//! The form is taller than a row and grows: it takes as many rows as it
//! needs (`Ui::form_rows`), and the panel draws it over them.
//!
//! No GPUI.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use super::data::{LineAt, Place, Thread};
use super::place::line_at;
use crate::diff::data::{Code, Row};
use crate::text::{self, Line, Measure};

/// The comment being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writing {
    /// A new comment on a line.
    New(LineAt),
    /// An answer to the thread that starts with this comment.
    Reply(u64),
    /// New text for this comment.
    Edit(u64),
}

/// What the person is doing with the comments of the open file. It goes
/// with the file: another file starts with none.
#[derive(Debug, Default, Clone)]
pub struct Ui {
    pub writing: Option<Writing>,
    /// The comment whose Delete asks to be sure.
    pub deleting: Option<u64>,
    /// Resolved threads opened with Show, by their first comment.
    pub shown: HashSet<u64>,
    /// Why the last call on a thread failed, by its first comment.
    pub errors: HashMap<u64, String>,
    /// Threads with a call under way, by their first comment.
    pub busy: HashSet<u64>,
    /// Threads an agent is answering, by their first comment, and since
    /// when the app knows.
    pub asking: HashMap<u64, Instant>,
    /// The comment whose emoji to pick from show.
    pub reacting: Option<u64>,
    /// How many rows the form takes. The panel measures it.
    pub form_rows: usize,
}

/// What a comment row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A comment's first row: who wrote it, when, and its tools.
    Head,
    /// Line `n` of a comment's text.
    Text(usize),
    /// The emoji people answered a comment on GitHub with, and the
    /// button to add one.
    Reactions,
    /// "Delete this comment?", with Cancel and Delete.
    Confirm,
    /// The form, its row `k` of `n`.
    Form { k: usize, n: usize },
    /// Reply, Resolve.
    Actions,
    /// A resolved thread, folded to one row.
    Folded,
    /// While an agent answers: a card with a moving bar and a clock,
    /// its row `k` of `n`, drawn as the form is.
    Progress { k: usize, n: usize },
    /// Why the last call on the thread failed.
    Error,
}

/// How many rows the card takes while an agent answers.
pub const PROGRESS_ROWS: usize = 4;

/// One row of comments.
#[derive(Debug, Clone, PartialEq)]
pub struct CommentRow {
    pub part: Part,
    /// The line it is under.
    pub at: LineAt,
    /// Its thread, by index in [`Laid::threads`]. `None` for the form of
    /// a new comment.
    pub thread: Option<usize>,
    /// The comment in the thread, by index.
    pub comment: Option<usize>,
    /// Indented, as an answer.
    pub reply: bool,
    /// The first and last row of its card, where its border turns.
    pub top: bool,
    pub bottom: bool,
}

/// The comment rows of a file, and the panel's rows with them in.
#[derive(Debug, Default)]
pub struct Laid {
    /// The threads that show, on lines that show.
    pub threads: Vec<Thread>,
    /// Each comment's text, laid out, by its id.
    pub texts: HashMap<u64, Vec<Line>>,
    pub rows: Vec<CommentRow>,
}

/// How wide the cards are, for their text.
#[derive(Debug, Clone, Copy)]
pub struct Widths {
    /// The text of a first comment.
    pub text: f32,
    /// How much less an answer has.
    pub indent: f32,
}

/// The panel's rows with the comments in: `base` with `Row::Comment`
/// rows after each code row that has threads, or the form. `takes` says
/// whether a code row takes comments: lines outside the diff, in the
/// whole file, don't. `threads` are the file's, on the range shown.
/// `None` when no thread or form shows: then `base` is all.
pub fn lay_out(
    base: &[Row],
    takes: impl Fn(&Code) -> bool,
    threads: &[&Thread],
    ui: &Ui,
    widths: Widths,
    m: &dyn Measure,
) -> Option<(Vec<Row>, Laid)> {
    let new = match ui.writing {
        Some(Writing::New(at)) => Some(at),
        _ => None,
    };
    // The lines that have something under them, and that show.
    let mut lines: HashMap<LineAt, Vec<&Thread>> = HashMap::new();
    let mut shown: HashSet<LineAt> = HashSet::new();
    for row in base {
        if let Row::Code(code) = row
            && takes(code)
            && let Some(at) = line_at(code)
        {
            shown.insert(at);
        }
    }
    for t in threads {
        let at = LineAt {
            line: t.root().line,
            side: t.root().side,
        };
        if shown.contains(&at) {
            lines.entry(at).or_default().push(t);
        }
    }
    let new = new.filter(|at| shown.contains(at));
    if lines.is_empty() && new.is_none() {
        return None;
    }

    let mut laid = Laid::default();
    let mut out = Vec::with_capacity(base.len() + 16);
    for row in base {
        out.push(row.clone());
        let Row::Code(code) = row else { continue };
        let Some(at) = line_at(code).filter(|_| takes(code)) else {
            continue;
        };
        let here = lines.remove(&at).unwrap_or_default();
        if here.is_empty() && new != Some(at) {
            continue;
        }
        let start = laid.rows.len();
        for t in here {
            let i = laid.threads.len();
            laid.threads.push(t.clone());
            thread_rows(&mut laid, i, at, ui, widths, m);
        }
        if new == Some(at) {
            form_rows(&mut laid.rows, at, None, None, false, ui.form_rows);
        }
        out.extend((start..laid.rows.len()).map(Row::Comment));
    }
    Some((out, laid))
}

/// A thread's rows: folded, or its cards and what goes after them.
fn thread_rows(laid: &mut Laid, i: usize, at: LineAt, ui: &Ui, widths: Widths, m: &dyn Measure) {
    let thread = laid.threads[i].clone();
    let root = thread.root().id;
    let row = |part, comment: Option<usize>| CommentRow {
        part,
        at,
        thread: Some(i),
        comment,
        reply: false,
        top: false,
        bottom: false,
    };
    if thread.resolved() && !ui.shown.contains(&root) {
        laid.rows.push(row(Part::Folded, Some(0)));
        return;
    }
    for (j, c) in thread.comments.iter().enumerate() {
        let reply = j > 0;
        let width = widths.text - if reply { widths.indent } else { 0.0 };
        let card = laid.rows.len();
        laid.rows.push(CommentRow {
            reply,
            ..row(Part::Head, Some(j))
        });
        if ui.writing == Some(Writing::Edit(c.id)) {
            // The head is a card of its own, the form one under it.
            laid.rows[card].top = true;
            laid.rows[card].bottom = true;
            form_rows(&mut laid.rows, at, Some(i), Some(j), reply, ui.form_rows);
            continue;
        } else {
            let lines = text::wrap(&text::comment_text(&c.body), width, m);
            for n in 0..lines.len().max(1) {
                laid.rows.push(CommentRow {
                    reply,
                    ..row(Part::Text(n), Some(j))
                });
            }
            laid.texts.insert(c.id, lines);
            if matches!(c.place, Place::Host(_)) {
                laid.rows.push(CommentRow {
                    reply,
                    ..row(Part::Reactions, Some(j))
                });
            }
            if ui.deleting == Some(c.id) {
                laid.rows.push(CommentRow {
                    reply,
                    ..row(Part::Confirm, Some(j))
                });
            }
        }
        laid.rows[card].top = true;
        laid.rows.last_mut().expect("the card has rows").bottom = true;
    }
    if ui.writing == Some(Writing::Reply(root)) {
        form_rows(&mut laid.rows, at, Some(i), None, true, ui.form_rows);
    } else {
        laid.rows.push(row(Part::Actions, None));
    }
    if ui.asking.contains_key(&root) {
        let n = PROGRESS_ROWS;
        laid.rows
            .extend((0..n).map(|k| row(Part::Progress { k, n }, None)));
    }
    if ui.errors.contains_key(&root) {
        laid.rows.push(row(Part::Error, None));
    }
}

/// The rows the form takes. It is a card of its own, so a new comment's
/// form has its border on its first and last row.
fn form_rows(
    rows: &mut Vec<CommentRow>,
    at: LineAt,
    thread: Option<usize>,
    comment: Option<usize>,
    reply: bool,
    n: usize,
) {
    let n = n.max(1);
    rows.extend((0..n).map(|k| CommentRow {
        part: Part::Form { k, n },
        at,
        thread,
        comment,
        reply,
        top: k == 0,
        bottom: k + 1 == n,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::data::{Comment, CommentSide};
    use crate::diff::data::LineKind;
    use crate::text::Style;

    struct Chars;
    impl Measure for Chars {
        fn width(&self, text: &str, _: Style, _: bool) -> f32 {
            text.chars().count() as f32
        }
        fn code_pad(&self) -> f32 {
            0.0
        }
        fn hang(&self) -> f32 {
            0.0
        }
    }

    const WIDE: Widths = Widths {
        text: 100.0,
        indent: 10.0,
    };

    fn code(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>) -> Row {
        Row::Code(Code {
            kind,
            old_no,
            new_no,
            text: String::new(),
            source: String::new(),
            colors: Vec::new(),
            changed: Vec::new(),
            quiet: false,
            hunk: 0,
        })
    }

    /// A hunk: line 1, line 2 removed, line 2 added, line 3.
    fn base() -> Vec<Row> {
        vec![
            Row::Hunk {
                from: 1,
                to: 3,
                hunk: 0,
            },
            code(LineKind::Context, Some(1), Some(1)),
            code(LineKind::Removed, Some(2), None),
            code(LineKind::Added, None, Some(2)),
            code(LineKind::Context, Some(3), Some(3)),
        ]
    }

    fn comment(id: u64, line: u32, side: CommentSide, body: &str) -> Comment {
        Comment {
            id,
            reply_to: None,
            range: "Uncommitted changes".into(),
            path: "a.rs".into(),
            line,
            side,
            body: body.into(),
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

    fn new_at(line: u32) -> LineAt {
        LineAt {
            line,
            side: CommentSide::New,
        }
    }

    /// Each row as a short word: `code 2+`, `hunk`, `head 1` and so on.
    fn shown(rows: &[Row], laid: &Laid) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Code(c) => match c.kind {
                    LineKind::Removed => format!("code {}-", c.old_no.unwrap()),
                    _ => format!("code {}", c.new_no.unwrap()),
                },
                Row::Comment(i) => {
                    let r = &laid.rows[*i];
                    let id = r
                        .thread
                        .zip(r.comment)
                        .map(|(t, c)| laid.threads[t].comments[c].id);
                    let id = id.map(|id| format!(" {id}")).unwrap_or_default();
                    let indent = if r.reply { "  " } else { "" };
                    match r.part {
                        Part::Head => format!("{indent}head{id}"),
                        Part::Text(n) => format!("{indent}text{id}.{n}"),
                        Part::Reactions => format!("{indent}reactions{id}"),
                        Part::Confirm => format!("{indent}confirm{id}"),
                        Part::Form { k, n } => format!("{indent}form {k}/{n}"),
                        Part::Actions => "actions".into(),
                        Part::Folded => format!("folded{id}"),
                        Part::Progress { k, n } => format!("progress {k}/{n}"),
                        Part::Error => "error".into(),
                    }
                }
                _ => "hunk".into(),
            })
            .collect()
    }

    fn lay(threads: &[Thread], ui: &Ui) -> Option<Vec<String>> {
        let refs: Vec<&Thread> = threads.iter().collect();
        lay_out(&base(), |_| true, &refs, ui, WIDE, &Chars).map(|(rows, laid)| shown(&rows, &laid))
    }

    #[test]
    fn nothing_to_show_keeps_the_rows() {
        assert_eq!(lay(&[], &Ui::default()), None);
        // A thread on a line that doesn't show.
        let gone = Thread {
            comments: vec![comment(1, 9, CommentSide::New, "x")],
        };
        assert_eq!(lay(&[gone], &Ui::default()), None);
    }

    #[test]
    fn a_thread_shows_under_its_line_with_its_answers() {
        let mut answer = comment(2, 2, CommentSide::New, "b");
        answer.reply_to = Some(1);
        let t = Thread {
            comments: vec![comment(1, 2, CommentSide::New, "a"), answer],
        };
        assert_eq!(
            lay(&[t], &Ui::default()).unwrap(),
            [
                "hunk",
                "code 1",
                "code 2-",
                "code 2",
                "head 1",
                "text 1.0",
                "  head 2",
                "  text 2.0",
                "actions",
                "code 3"
            ]
        );
    }

    #[test]
    fn a_removed_lines_thread_goes_under_it() {
        let t = Thread {
            comments: vec![comment(1, 2, CommentSide::Old, "gone?")],
        };
        let rows = lay(&[t], &Ui::default()).unwrap();
        assert_eq!(rows[2..5], ["code 2-", "head 1", "text 1.0"]);
    }

    #[test]
    fn long_text_wraps_over_rows() {
        let body = "word ".repeat(60);
        let t = Thread {
            comments: vec![comment(1, 1, CommentSide::New, &body)],
        };
        let rows = lay(&[t], &Ui::default()).unwrap();
        // 300 letters in lines of 100: three rows.
        assert_eq!(
            rows[2..7],
            ["head 1", "text 1.0", "text 1.1", "text 1.2", "actions"]
        );
    }

    #[test]
    fn a_resolved_thread_folds_until_shown() {
        let mut root = comment(1, 1, CommentSide::New, "a");
        root.resolved = true;
        let t = Thread {
            comments: vec![root],
        };
        let rows = lay(std::slice::from_ref(&t), &Ui::default()).unwrap();
        assert_eq!(rows[1..3], ["code 1", "folded 1"]);
        let ui = Ui {
            shown: HashSet::from([1]),
            ..Ui::default()
        };
        let rows = lay(&[t], &ui).unwrap();
        assert_eq!(rows[2..5], ["head 1", "text 1.0", "actions"]);
    }

    #[test]
    fn the_form_takes_its_rows_where_it_writes() {
        let t = Thread {
            comments: vec![comment(1, 1, CommentSide::New, "a")],
        };
        let ui = |writing| Ui {
            writing: Some(writing),
            form_rows: 2,
            ..Ui::default()
        };
        // A new comment, after the line's threads.
        let rows = lay(std::slice::from_ref(&t), &ui(Writing::New(new_at(1)))).unwrap();
        assert_eq!(
            rows[2..7],
            ["head 1", "text 1.0", "actions", "form 0/2", "form 1/2"]
        );
        // On a line with none yet.
        let rows = lay(&[], &ui(Writing::New(new_at(3)))).unwrap();
        assert_eq!(rows[4..], ["code 3", "form 0/2", "form 1/2"]);
        // An answer, in place of the thread's buttons.
        let rows = lay(std::slice::from_ref(&t), &ui(Writing::Reply(1))).unwrap();
        assert_eq!(
            rows[2..6],
            ["head 1", "text 1.0", "  form 0/2", "  form 1/2"]
        );
        // New text, in place of the comment's.
        let rows = lay(std::slice::from_ref(&t), &ui(Writing::Edit(1))).unwrap();
        assert_eq!(rows[2..6], ["head 1", "form 0/2", "form 1/2", "actions"]);
    }

    #[test]
    fn while_the_agent_answers_a_card_shows_under_the_buttons() {
        let t = Thread {
            comments: vec![comment(1, 1, CommentSide::New, "a")],
        };
        let ui = Ui {
            asking: HashMap::from([(1, Instant::now())]),
            ..Ui::default()
        };
        let rows = lay(&[t], &ui).unwrap();
        assert_eq!(
            rows[2..9],
            [
                "head 1",
                "text 1.0",
                "actions",
                "progress 0/4",
                "progress 1/4",
                "progress 2/4",
                "progress 3/4"
            ]
        );
    }

    #[test]
    fn delete_asks_and_errors_show_under_the_thread() {
        let t = Thread {
            comments: vec![comment(1, 1, CommentSide::New, "a")],
        };
        let ui = Ui {
            deleting: Some(1),
            errors: HashMap::from([(1, "no".to_string())]),
            ..Ui::default()
        };
        let rows = lay(&[t], &ui).unwrap();
        assert_eq!(
            rows[2..7],
            ["head 1", "text 1.0", "confirm 1", "actions", "error"]
        );
    }

    #[test]
    fn lines_that_take_no_comments_show_none() {
        let t = Thread {
            comments: vec![comment(1, 1, CommentSide::New, "a")],
        };
        let none = lay_out(
            &base(),
            |c| c.new_no != Some(1),
            &[&t],
            &Ui::default(),
            WIDE,
            &Chars,
        );
        assert!(none.is_none());
    }

    #[test]
    fn cards_know_their_first_and_last_rows() {
        let t = Thread {
            comments: vec![comment(1, 1, CommentSide::New, "a\nb")],
        };
        let (_, laid) = lay_out(&base(), |_| true, &[&t], &Ui::default(), WIDE, &Chars).unwrap();
        let ends: Vec<(bool, bool)> = laid.rows.iter().map(|r| (r.top, r.bottom)).collect();
        assert_eq!(
            ends,
            [(true, false), (false, false), (false, true), (false, false)]
        );
    }

    #[test]
    fn comments_on_github_take_a_row_of_reactions() {
        let mut root = comment(1, 1, CommentSide::New, "a");
        root.place = Place::Host(crate::hosts::HostKind::GitHub);
        let mut answer = comment(2, 1, CommentSide::New, "b");
        answer.reply_to = Some(1);
        answer.place = Place::Host(crate::hosts::HostKind::GitHub);
        let t = Thread {
            comments: vec![root, answer],
        };
        let rows = lay(&[t], &Ui::default()).unwrap();
        assert_eq!(
            rows[2..9],
            [
                "head 1",
                "text 1.0",
                "reactions 1",
                "  head 2",
                "  text 2.0",
                "  reactions 2",
                "actions"
            ]
        );
    }
}
