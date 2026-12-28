//! What `/api/comments` sends, typed: kopling's own line comments, in
//! threads.
//!
//! Only `serde` and `std`, so `crates/cli/tests/server.rs` can take this
//! file in as a module and read a real server's answer into it. The
//! server's types are in `crates/comments`.

use serde::{Deserialize, Serialize};

/// A first comment and its replies, oldest first.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Thread {
    pub comments: Vec<Comment>,
}

impl Thread {
    /// Its first comment. The server never sends a thread without one.
    pub fn root(&self) -> &Comment {
        &self.comments[0]
    }

    /// Resolved: kept on the first comment only.
    pub fn resolved(&self) -> bool {
        self.root().resolved
    }
}

/// Which side of the diff a comment's line counts in: removed lines on
/// the old side, the rest on the new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentSide {
    Old,
    New,
}

/// One comment. A thread is a first comment and the replies to it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Comment {
    /// Counts up from 1 over all repos.
    pub id: u64,
    /// The thread's first comment, for a reply.
    pub reply_to: Option<u64>,
    /// The range it was written on, by the page's name for it, like
    /// "Uncommitted changes" or "PR #7". GitHub's comments have none:
    /// they belong to the pull request that shows.
    #[serde(default)]
    pub range: String,
    /// Relative to the repo's root.
    pub path: String,
    /// From 1, on `side`, in the diff it was written on.
    pub line: u32,
    pub side: CommentSide,
    pub body: String,
    /// `you` from the canvas, or the name the CLI was given.
    pub author: String,
    /// Like `2026-11-01T12:00:00Z`.
    pub created_at: String,
    /// Kept on the first comment only.
    #[serde(default)]
    pub resolved: bool,
    /// Its page on the web, for a comment on GitHub. Empty for kopling's.
    #[serde(default)]
    pub url: String,
    /// The emoji people answered it with, on GitHub.
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    /// On a line, or on the whole change: a comment on the summary.
    #[serde(default)]
    pub scope: Scope,
    /// Your comment, sent to an agent: where it went, and what.
    #[serde(default)]
    pub sent_to: Option<SentTo>,
    /// Where it lives. The server doesn't say: the app knows by where it
    /// read it.
    #[serde(skip)]
    pub place: Place,
}

/// What a thread is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Line,
    /// The whole change: no file, no line.
    Change,
}

/// Where your comment was sent, as the server keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SentTo {
    /// Like `rex` or `tmux`.
    pub host: String,
    pub pane: String,
    /// Like `claude_code`.
    pub kind: String,
    #[serde(default)]
    pub session: Option<String>,
    /// The agent worked outside the repo.
    #[serde(default)]
    pub elsewhere: bool,
    pub at: String,
    /// The whole thread went with it.
    pub whole: bool,
    /// What the agent was sent.
    pub prompt: String,
}

impl SentTo {
    /// "Claude Code in Rex".
    pub fn label(&self) -> String {
        let kind = match self.kind.as_str() {
            "claude_code" => "Claude Code",
            "codex" => "Codex",
            "opencode" => "opencode",
            "pi" => "pi",
            other => other,
        };
        let host = match self.host.as_str() {
            "rex" => "Rex",
            "herdr" => "Herdr",
            "tmux" => "tmux",
            "kitty" => "kitty",
            "wezterm" => "WezTerm",
            other => other,
        };
        format!("{kind} in {host}")
    }
}

/// Where a comment lives: kopling's own store, or a change request on a
/// code host, like a pull request on GitHub.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Place {
    #[default]
    Kopling,
    Host(crate::hosts::HostKind),
}

impl Place {
    /// Its name, as the thread labels say it: "on GitHub".
    pub fn name(self) -> &'static str {
        match self {
            Place::Kopling => "kopling",
            Place::Host(host) => host.name(),
        }
    }
}

/// The emoji a comment can be answered with, as GitHub's REST API names
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum ReactionKind {
    #[serde(rename = "+1")]
    ThumbsUp,
    #[serde(rename = "-1")]
    ThumbsDown,
    #[serde(rename = "laugh")]
    Laugh,
    #[serde(rename = "hooray")]
    Hooray,
    #[serde(rename = "confused")]
    Confused,
    #[serde(rename = "heart")]
    Heart,
    #[serde(rename = "rocket")]
    Rocket,
    #[serde(rename = "eyes")]
    Eyes,
}

/// How many people answered a comment with one emoji.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Reaction {
    pub kind: ReactionKind,
    pub count: u32,
    /// The user is one of them.
    pub mine: bool,
}

/// Where a new comment goes, as `/api/comments/add` takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct LineAt {
    pub line: u32,
    pub side: CommentSide,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_thread_as_the_server_sends_it() {
        let json = r#"[{"comments":[
            {"id":1,"reply_to":null,"repo":"/r","remote":null,"range":"Uncommitted changes",
             "head":"abc","path":"src/a.rs","line":3,"side":"new","context":[],"body":"Why?",
             "author":"you","created_at":"2026-11-01T12:00:00Z","read":false,"resolved":true},
            {"id":2,"reply_to":1,"repo":"/r","remote":null,"range":"Uncommitted changes",
             "path":"src/a.rs","line":3,"side":"new","context":[],"body":"Because.",
             "author":"claude","created_at":"2026-11-01T12:01:00Z","read":false,"resolved":false}]}]"#;
        let threads: Vec<Thread> = serde_json::from_str(json).unwrap();
        let t = &threads[0];
        assert!(t.resolved());
        assert_eq!(t.root().side, CommentSide::New);
        assert_eq!(t.comments[1].reply_to, Some(1));
        assert_eq!(t.root().place, Place::Kopling);
    }

    #[test]
    fn reads_a_comment_on_github_as_the_server_sends_it() {
        let json = r#"{"id":8,"reply_to":null,"path":"a.txt","line":1,"side":"old",
            "body":"Why?","author":"me","created_at":"2026-10-27T10:00:00Z",
            "url":"https://github.com/o/r/pull/7#discussion_r8",
            "reactions":[{"kind":"+1","count":2,"mine":true}],"resolved":false}"#;
        let c: Comment = serde_json::from_str(json).unwrap();
        assert_eq!(c.range, "");
        assert_eq!(
            c.reactions,
            [Reaction {
                kind: ReactionKind::ThumbsUp,
                count: 2,
                mine: true
            }]
        );
        assert!(c.url.ends_with("discussion_r8"));
    }

    #[test]
    fn a_line_goes_out_as_the_server_takes_it() {
        let at = LineAt {
            line: 4,
            side: CommentSide::Old,
        };
        assert_eq!(
            serde_json::to_string(&at).unwrap(),
            r#"{"line":4,"side":"old"}"#
        );
    }
}
