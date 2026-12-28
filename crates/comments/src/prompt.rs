//! The prompt an agent gets for a comment you write: the whole thread
//! when its session doesn't have it yet, or only the new comment.

use std::path::Path;

use kopling_git::comments::CommentSide;
use kopling_git::{DiffLine, LineKind};

use crate::prompts::fill;
use crate::{Comment, Scope, Thread};

/// The most a prompt may be, so a long thread can't flood the agent.
pub const MAX: usize = 60_000;

/// What you're writing, to go in a prompt.
#[derive(Debug, Clone, Copy)]
pub struct Writing<'a> {
    pub repo: &'a Path,
    /// The range, as the page names it, like "Uncommitted changes".
    pub range: &'a str,
    pub scope: Scope,
    pub path: &'a str,
    pub line: u32,
    pub side: CommentSide,
    /// The code around the line.
    pub context: &'a [DiffLine],
    pub body: &'a str,
}

/// The pane the comment goes to, to tell whether the thread was sent
/// there before.
#[derive(Debug, Clone, Copy)]
pub struct To<'a> {
    pub host: &'a str,
    pub pane: &'a str,
}

/// Whether some of `thread` was sent to the pane at `to` before. Then
/// only the new comment goes; otherwise the whole thread does.
pub fn knows(thread: &Thread, to: To) -> bool {
    thread
        .comments
        .iter()
        .filter_map(|c| c.sent_to.as_ref())
        .any(|s| s.host == to.host && s.pane == to.pane)
}

/// A first comment, with `template` (a [`Kind::Comment`] one): the
/// thread is all it is.
///
/// [`Kind::Comment`]: crate::prompts::Kind::Comment
pub fn first(w: &Writing, template: &str) -> String {
    comment(
        template,
        w.repo,
        w.range,
        &place(w.scope, w.path, w.line, w.side, None),
        &code(w.context, w.line, w.side),
        "",
        w.body,
    )
}

/// A reply to a thread the session has, with `template` (a
/// [`Kind::Reply`] one): only the new comment.
///
/// [`Kind::Reply`]: crate::prompts::Kind::Reply
pub fn reply(thread: &Thread, body: &str, template: &str) -> String {
    let root = thread.root();
    let at = match root.scope {
        Scope::Line => format!("{}:{}", root.path, root.line),
        Scope::Change => "the whole change".to_string(),
    };
    let id = root.id.to_string();
    let mut out = fill(
        template.trim_end(),
        &[("thread_id", &id), ("place", &at), ("comment", body.trim())],
    );
    out.push('\n');
    out
}

/// A reply to a thread the session doesn't have, with `template` (a
/// [`Kind::Comment`] one): the thread, every comment and answer in
/// order, then the new one.
///
/// [`Kind::Comment`]: crate::prompts::Kind::Comment
pub fn whole(thread: &Thread, body: &str, template: &str) -> String {
    let root = thread.root();
    let said: String = thread.comments.iter().map(said).collect();
    comment(
        template,
        &root.repo,
        &root.range,
        &place(root.scope, &root.path, root.line, root.side, Some(root.id)),
        &code(&root.context, root.line, root.side),
        &said,
        body,
    )
}

/// Whether a prompt is small enough to send.
pub fn fits(prompt: &str) -> bool {
    prompt.len() <= MAX
}

/// A [`Kind::Comment`] template filled in.
///
/// [`Kind::Comment`]: crate::prompts::Kind::Comment
fn comment(
    template: &str,
    repo: &Path,
    range: &str,
    place: &str,
    code: &str,
    thread: &str,
    body: &str,
) -> String {
    let repo = repo.display().to_string();
    let range = range.to_lowercase();
    let mut out = fill(
        template.trim_end(),
        &[
            ("repo", repo.trim_end_matches('/')),
            ("range", &range),
            ("place", place),
            ("code", code),
            ("thread", thread),
            ("comment", body.trim()),
        ],
    );
    out.push('\n');
    out
}

/// Where the comment is, as one line without its line break.
fn place(scope: Scope, path: &str, line: u32, side: CommentSide, id: Option<u64>) -> String {
    let thread = id.map(|id| format!("Thread #{id}, ")).unwrap_or_default();
    match scope {
        Scope::Change => format!("{thread}on the whole change"),
        Scope::Line => {
            let side = match side {
                CommentSide::Old => "old",
                CommentSide::New => "new",
            };
            format!("{thread}{path}:{line} ({side})")
        }
    }
}

/// The code around the line, with `>` at it.
fn code(context: &[DiffLine], line: u32, side: CommentSide) -> String {
    let mut out = String::new();
    for l in context {
        let no = match side {
            CommentSide::Old => l.old_no,
            CommentSide::New => l.new_no,
        };
        let shown = no.or(l.new_no).or(l.old_no).unwrap_or_default();
        let mark = if no == Some(line) { '>' } else { ' ' };
        let sign = match l.kind {
            LineKind::Added => '+',
            LineKind::Removed => '-',
            _ => ' ',
        };
        out.push_str(&format!("{mark}{shown:>5} {sign} {}\n", l.content));
    }
    out
}

/// One comment in the thread, with who wrote it.
fn said(c: &Comment) -> String {
    let body = c.body.trim();
    if body.contains('\n') {
        format!("{}:\n{}\n", c.author, body)
    } else {
        format!("{}: {}\n", c.author, body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SentTo;
    use crate::prompts::Kind;

    const COMMENT: &str = Kind::Comment.builtin();
    const REPLY: &str = Kind::Reply.builtin();

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>, content: &str) -> DiffLine {
        DiffLine {
            kind,
            old_no,
            new_no,
            content: content.into(),
        }
    }

    fn context() -> Vec<DiffLine> {
        vec![
            line(
                LineKind::Context,
                Some(41),
                Some(41),
                "let path = config_dir();",
            ),
            line(
                LineKind::Removed,
                Some(42),
                None,
                "fs::write(&path, body).ok();",
            ),
            line(LineKind::Added, None, Some(42), "fs::write(&path, body)?;"),
        ]
    }

    fn comment(id: u64, author: &str, body: &str, sent_to: Option<SentTo>) -> Comment {
        Comment {
            id,
            reply_to: (id > 1).then_some(1),
            repo: "/r/app".into(),
            remote: None,
            range: "Uncommitted changes".into(),
            head: None,
            path: "src/settings.rs".into(),
            line: 42,
            side: CommentSide::New,
            context: if id == 1 { context() } else { Vec::new() },
            body: body.into(),
            author: author.into(),
            created_at: "2026-11-29T12:00:00Z".into(),
            read: false,
            resolved: false,
            scope: Scope::Line,
            sent_to,
        }
    }

    fn sent(pane: &str, session: Option<&str>) -> SentTo {
        SentTo {
            host: "rex".into(),
            pane: pane.into(),
            kind: "claude_code".into(),
            session: session.map(str::to_string),
            elsewhere: false,
            at: "2026-11-29T12:00:00Z".into(),
            whole: true,
            prompt: String::new(),
        }
    }

    fn thread() -> Thread {
        Thread {
            comments: vec![
                comment(
                    1,
                    "you",
                    "Don't write over a bad file.",
                    Some(sent("block:1", Some("s1"))),
                ),
                comment(2, "Claude Code", "Done: it parses it first.", None),
            ],
        }
    }

    #[test]
    fn a_first_comment_has_its_code() {
        let ctx = context();
        let w = Writing {
            repo: Path::new("/r/app"),
            range: "Uncommitted changes",
            scope: Scope::Line,
            path: "src/settings.rs",
            line: 42,
            side: CommentSide::New,
            context: &ctx,
            body: " Don't write over a bad file. ",
        };
        let want = [
            "Review comment from kopling on /r/app (uncommitted changes).",
            "Code and line numbers are from when it was written: check the files.",
            "Answer in plain English: short sentences, common words, active voice.",
            "",
            "src/settings.rs:42 (new)",
            "    41   let path = config_dir();",
            "    42 - fs::write(&path, body).ok();",
            ">   42 + fs::write(&path, body)?;",
            "",
            "you: Don't write over a bad file.",
            "",
        ];
        assert_eq!(first(&w, COMMENT), want.join("\n"));
    }

    #[test]
    fn a_comment_on_the_change_has_no_code() {
        let w = Writing {
            repo: Path::new("/r/app"),
            range: "main...feature",
            scope: Scope::Change,
            path: "",
            line: 0,
            side: CommentSide::New,
            context: &[],
            body: "Split this up.",
        };
        assert!(first(&w, COMMENT).ends_with("on the whole change\n\nyou: Split this up.\n"));
    }

    #[test]
    fn a_pane_it_went_to_gets_only_the_reply() {
        let t = thread();
        assert!(knows(
            &t,
            To {
                host: "rex",
                pane: "block:1"
            }
        ));
        assert_eq!(
            reply(&t, "And keep a backup.", REPLY),
            "On thread #1 (src/settings.rs:42): And keep a backup.\n"
        );
    }

    #[test]
    fn another_pane_gets_the_whole_thread() {
        let t = thread();
        // Even with the same session, resumed in a new pane.
        assert!(!knows(
            &t,
            To {
                host: "rex",
                pane: "block:9"
            }
        ));
        assert!(!knows(
            &t,
            To {
                host: "herdr",
                pane: "block:1"
            }
        ));
        let p = whole(&t, "And keep a backup.", COMMENT);
        assert!(p.contains("Thread #1, src/settings.rs:42 (new)\n"));
        assert!(p.contains(">   42 + fs::write(&path, body)?;\n"));
        assert!(p.ends_with(
            "you: Don't write over a bad file.\n\
             Claude Code: Done: it parses it first.\n\
             you: And keep a backup.\n"
        ));
    }

    #[test]
    fn any_comment_sent_there_counts() {
        let mut t = thread();
        t.comments.push(comment(
            3,
            "you",
            "Moved on.",
            Some(sent("block:2", Some("s2"))),
        ));
        assert!(knows(
            &t,
            To {
                host: "rex",
                pane: "block:1"
            }
        ));
        assert!(knows(
            &t,
            To {
                host: "rex",
                pane: "block:2"
            }
        ));
        // Never sent: no pane has it.
        for c in &mut t.comments {
            c.sent_to = None;
        }
        assert!(!knows(
            &t,
            To {
                host: "rex",
                pane: "block:1"
            }
        ));
    }

    #[test]
    fn your_templates_are_filled_in() {
        let t = thread();
        assert_eq!(
            whole(&t, "Backup?", "{place} [{range}]\n{thread}> {comment}\n\n"),
            "Thread #1, src/settings.rs:42 (new) [uncommitted changes]\n\
             you: Don't write over a bad file.\n\
             Claude Code: Done: it parses it first.\n\
             > Backup?\n"
        );
        assert_eq!(
            reply(&t, " Backup? ", "#{thread_id} {comment} {line}"),
            "#1 Backup? {line}\n"
        );
    }

    #[test]
    fn a_long_thread_doesnt_fit() {
        assert!(fits("short"));
        assert!(!fits(&"x".repeat(MAX + 1)));
    }
}
