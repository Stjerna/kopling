//! Line comments on a diff, wherever they are sent: what the UI shows
//! and writes. Where they go, like a GitHub pull request, is up to the
//! module that sends them.

use serde::{Deserialize, Serialize};

/// Which side of the diff a line comment is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentSide {
    /// A removed line, numbered in the old file.
    Old,
    /// An added or unchanged line, numbered in the new file.
    New,
}

/// A comment to put on one line of a diff.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LineComment {
    /// Relative to the repo root. For a removed file, its old path.
    pub path: String,
    /// From 1, on `side`.
    pub line: u32,
    pub side: CommentSide,
    pub body: String,
}

/// A line comment already sent, as the place it went to has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PostedComment {
    pub id: u64,
    /// The comment this one answers, if any.
    pub reply_to: Option<u64>,
    pub path: String,
    /// From 1, on `side`, in the newest diff.
    pub line: u32,
    pub side: CommentSide,
    pub body: String,
    pub author: String,
    /// Like `2026-10-27T12:00:00Z`.
    pub created_at: String,
    /// Where to see the comment on the web.
    pub url: String,
    /// The emoji people answered with, the ones used at all, in [`ReactionKind::ALL`] order.
    pub reactions: Vec<Reaction>,
    /// On a thread's first comment: the thread is marked resolved. False
    /// on answers, and where threads can't be resolved.
    pub resolved: bool,
}

/// The emoji a comment can be answered with. Named as GitHub's REST API
/// names them, as GitHub was the first place comments went to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

impl ReactionKind {
    pub const ALL: [ReactionKind; 8] = [
        ReactionKind::ThumbsUp,
        ReactionKind::ThumbsDown,
        ReactionKind::Laugh,
        ReactionKind::Hooray,
        ReactionKind::Confused,
        ReactionKind::Heart,
        ReactionKind::Rocket,
        ReactionKind::Eyes,
    ];
}

/// How many people answered a comment with one emoji.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reaction {
    pub kind: ReactionKind,
    pub count: u32,
    /// True when the user is one of them.
    pub mine: bool,
}
