//! Line comments on a pull request, their answers, and emoji reactions.

use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use git2::Repository;
use kopling_git::comments::{CommentSide, LineComment, PostedComment, Reaction, ReactionKind};
use serde::Deserialize;

use crate::pulls::{GitHubRepo, downloaded_head};
use crate::reviews::Login;

/// The name in GitHub's REST API, like `+1`.
fn rest(kind: ReactionKind) -> &'static str {
    match kind {
        ReactionKind::ThumbsUp => "+1",
        ReactionKind::ThumbsDown => "-1",
        ReactionKind::Laugh => "laugh",
        ReactionKind::Hooray => "hooray",
        ReactionKind::Confused => "confused",
        ReactionKind::Heart => "heart",
        ReactionKind::Rocket => "rocket",
        ReactionKind::Eyes => "eyes",
    }
}

/// The name in GitHub's GraphQL API, like `THUMBS_UP`.
fn graphql(kind: ReactionKind) -> &'static str {
    match kind {
        ReactionKind::ThumbsUp => "THUMBS_UP",
        ReactionKind::ThumbsDown => "THUMBS_DOWN",
        ReactionKind::Laugh => "LAUGH",
        ReactionKind::Hooray => "HOORAY",
        ReactionKind::Confused => "CONFUSED",
        ReactionKind::Heart => "HEART",
        ReactionKind::Rocket => "ROCKET",
        ReactionKind::Eyes => "EYES",
    }
}

#[derive(Deserialize)]
struct GhComment {
    id: u64,
    in_reply_to_id: Option<u64>,
    path: String,
    /// `None` once the code it was on changed.
    line: Option<u32>,
    side: Option<String>,
    body: String,
    user: Option<Login>,
    created_at: String,
    html_url: String,
    /// Counts by emoji, like `{"+1": 2, "heart": 0, "total_count": 2}`.
    #[serde(default)]
    reactions: std::collections::BTreeMap<String, serde_json::Value>,
}

impl GhComment {
    /// `None` for a comment on code that has changed since: it has no line now.
    fn posted(self) -> Option<PostedComment> {
        Some(PostedComment {
            id: self.id,
            reply_to: self.in_reply_to_id,
            path: self.path,
            line: self.line?,
            side: match self.side.as_deref() {
                Some("LEFT") => CommentSide::Old,
                _ => CommentSide::New,
            },
            body: self.body,
            author: self.user.map(|u| u.login).unwrap_or_default(),
            created_at: self.created_at,
            url: self.html_url,
            reactions: ReactionKind::ALL
                .into_iter()
                .filter_map(|kind| {
                    let count = self.reactions.get(rest(kind))?.as_u64()?;
                    (count > 0).then_some(Reaction {
                        kind,
                        count: count as u32,
                        mine: false,
                    })
                })
                .collect(),
            // Filled in from the threads: see `thread_states`.
            resolved: false,
        })
    }
}

/// The line comments on pull request `number`, oldest first. Comments on
/// code that has changed since are left out.
pub fn pull_request_comments(repo: &Repository, number: u64) -> Result<Vec<PostedComment>> {
    let site = GitHubRepo::of(repo)?;
    let endpoint = format!("repos/{}/pulls/{number}/comments?per_page=100", site.path);
    // One comment a line, across all pages.
    let out = site.gh(&[
        "api",
        "--hostname",
        &site.host,
        "--paginate",
        &endpoint,
        "--jq",
        ".[]",
    ])?;
    let mut comments = parse_comments(&out)?;
    if !comments.is_empty() {
        // Which threads are resolved, and which reactions are the user's
        // own. Without it all threads show as open, and reactions still
        // show, just not as the user's.
        if let Ok(states) = thread_states(&site, number) {
            mark_states(&mut comments, &states);
        }
    }
    Ok(comments)
}

/// For each comment, by id: the emoji the user `gh` is logged in as
/// answered it with, and whether its thread is resolved. The REST API
/// says neither, so this asks GraphQL, for the first 100 threads of 100
/// comments.
fn thread_states(site: &GitHubRepo, number: u64) -> Result<HashMap<u64, GhState>> {
    let Some((owner, name)) = site.path.split_once('/') else {
        bail!("{} names no repo", site.path);
    };
    const QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { \
        repository(owner: $owner, name: $name) { pullRequest(number: $number) { \
        reviewThreads(first: 100) { nodes { isResolved comments(first: 100) { nodes { \
        databaseId reactionGroups { content viewerHasReacted } } } } } } } }";
    let out = site.gh(&[
        "api",
        "--hostname",
        &site.host,
        "graphql",
        "-f",
        &format!("query={QUERY}"),
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={name}"),
        "-F",
        &format!("number={number}"),
        "--jq",
        ".data.repository.pullRequest.reviewThreads.nodes[] | .isResolved as $resolved \
            | .comments.nodes[] | {id: .databaseId, resolved: $resolved, \
            mine: [.reactionGroups[] | select(.viewerHasReacted) | .content]}",
    ])?;
    parse_thread_states(&out)
}

/// One comment's line from [`thread_states`].
#[derive(Deserialize)]
struct GhState {
    id: u64,
    /// The user's own reactions, as GraphQL names them, like `HEART`.
    mine: Vec<String>,
    /// Whether the comment's thread is resolved.
    #[serde(default)]
    resolved: bool,
}

fn parse_thread_states(out: &str) -> Result<HashMap<u64, GhState>> {
    let mut all = HashMap::new();
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        let one: GhState =
            serde_json::from_str(line).context("could not read the threads from gh")?;
        all.insert(one.id, one);
    }
    Ok(all)
}

/// The node id of the thread whose first comment is `comment`, from
/// the lines `resolve_thread` first gets: `{"id":"PRRT_x","first":123}`.
fn thread_id_of(out: &str, comment: u64) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct GhThread {
        id: String,
        /// `None` when the thread's first comment is gone.
        first: Option<u64>,
    }
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        let thread: GhThread =
            serde_json::from_str(line).context("could not read the threads from gh")?;
        if thread.first == Some(comment) {
            return Ok(Some(thread.id));
        }
    }
    Ok(None)
}

/// Marks the user's own reactions, and resolved threads on their first comment.
fn mark_states(comments: &mut [PostedComment], states: &HashMap<u64, GhState>) {
    for comment in comments {
        let Some(state) = states.get(&comment.id) else {
            continue;
        };
        for reaction in &mut comment.reactions {
            reaction.mine = state.mine.iter().any(|k| k == graphql(reaction.kind));
        }
        comment.resolved = comment.reply_to.is_none() && state.resolved;
    }
}

/// Adds the user's `kind` reaction to line comment `comment`, or takes it
/// back when `on` is false.
pub fn react_to_comment(
    repo: &Repository,
    comment: u64,
    kind: ReactionKind,
    on: bool,
) -> Result<()> {
    let site = GitHubRepo::of(repo)?;
    let endpoint = format!("repos/{}/pulls/comments/{comment}/reactions", site.path);
    let out = site.gh_with_input(
        &[
            "api",
            "--hostname",
            &site.host,
            "--method",
            "POST",
            &endpoint,
            "--input",
            "-",
        ],
        &serde_json::json!({ "content": rest(kind) }).to_string(),
    )?;
    if on {
        return Ok(());
    }
    // Adding one that is there already answers with it, so this finds its id.
    #[derive(Deserialize)]
    struct GhReaction {
        id: u64,
    }
    let reaction: GhReaction =
        serde_json::from_str(&out).context("could not read the reaction from gh")?;
    site.gh(&[
        "api",
        "--hostname",
        &site.host,
        "--method",
        "DELETE",
        &format!("{endpoint}/{}", reaction.id),
    ])?;
    Ok(())
}

/// Marks the thread that starts with line comment `comment`, on pull
/// request `number`, resolved, or opens it again when `on` is false.
pub fn resolve_thread(repo: &Repository, number: u64, comment: u64, on: bool) -> Result<()> {
    let site = GitHubRepo::of(repo)?;
    let Some((owner, name)) = site.path.split_once('/') else {
        bail!("{} names no repo", site.path);
    };
    const QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { \
        repository(owner: $owner, name: $name) { pullRequest(number: $number) { \
        reviewThreads(first: 100) { nodes { id comments(first: 1) { nodes { \
        databaseId } } } } } } }";
    let out = site.gh(&[
        "api",
        "--hostname",
        &site.host,
        "graphql",
        "-f",
        &format!("query={QUERY}"),
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={name}"),
        "-F",
        &format!("number={number}"),
        "--jq",
        ".data.repository.pullRequest.reviewThreads.nodes[] | {id: .id, \
            first: .comments.nodes[0].databaseId}",
    ])?;
    let Some(id) = thread_id_of(&out, comment)? else {
        bail!("this thread is not on GitHub any more");
    };
    const RESOLVE: &str =
        "mutation($id: ID!) { resolveReviewThread(input: {threadId: $id}) { thread { id } } }";
    const UNRESOLVE: &str =
        "mutation($id: ID!) { unresolveReviewThread(input: {threadId: $id}) { thread { id } } }";
    site.gh(&[
        "api",
        "--hostname",
        &site.host,
        "graphql",
        "-f",
        &format!("query={}", if on { RESOLVE } else { UNRESOLVE }),
        "-f",
        &format!("id={id}"),
    ])?;
    Ok(())
}

fn parse_comments(out: &str) -> Result<Vec<PostedComment>> {
    let mut comments = Vec::new();
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        let comment: GhComment =
            serde_json::from_str(line).context("could not read the comments from gh")?;
        comments.extend(comment.posted());
    }
    comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(comments)
}

/// Posts a line comment on pull request `number`, outside a review, on the
/// commit that was downloaded.
pub fn comment_on_line(
    repo: &Repository,
    number: u64,
    comment: &LineComment,
) -> Result<PostedComment> {
    let site = GitHubRepo::of(repo)?;
    let commit = downloaded_head(repo, number)?;
    let mut request = line_comment(comment)?;
    request["commit_id"] = commit.into();
    let endpoint = format!("repos/{}/pulls/{number}/comments", site.path);
    let out = site.gh_with_input(
        &[
            "api",
            "--hostname",
            &site.host,
            "--method",
            "POST",
            &endpoint,
            "--input",
            "-",
        ],
        &request.to_string(),
    )?;
    let posted: GhComment =
        serde_json::from_str(&out).context("could not read the comment from gh")?;
    posted.posted().context("GitHub put the comment on no line")
}

/// Answers line comment `to` on pull request `number`. GitHub threads have
/// one level, so an answer to an answer goes to the thread's first comment.
pub fn reply_to_comment(
    repo: &Repository,
    number: u64,
    to: u64,
    body: &str,
) -> Result<PostedComment> {
    let body = body.trim();
    if body.is_empty() {
        bail!("write an answer first");
    }
    let site = GitHubRepo::of(repo)?;
    let endpoint = format!("repos/{}/pulls/{number}/comments/{to}/replies", site.path);
    let out = site.gh_with_input(
        &[
            "api",
            "--hostname",
            &site.host,
            "--method",
            "POST",
            &endpoint,
            "--input",
            "-",
        ],
        &serde_json::json!({ "body": body }).to_string(),
    )?;
    let posted: GhComment =
        serde_json::from_str(&out).context("could not read the answer from gh")?;
    posted.posted().context("GitHub put the answer on no line")
}

/// A line comment as GitHub takes it. Refuses an empty one.
fn line_comment(c: &LineComment) -> Result<serde_json::Value> {
    let text = c.body.trim();
    if text.is_empty() {
        bail!("write a comment first");
    }
    if c.line == 0 || c.path.is_empty() {
        bail!("the comment has no line to go on");
    }
    Ok(serde_json::json!({
        "path": c.path,
        "line": c.line,
        "side": match c.side {
            CommentSide::Old => "LEFT",
            CommentSide::New => "RIGHT",
        },
        "body": text,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(path: &str, line: u32, side: CommentSide, body: &str) -> LineComment {
        LineComment {
            path: path.into(),
            line,
            side,
            body: body.into(),
        }
    }

    #[test]
    fn a_line_comment_goes_on_its_side() {
        assert_eq!(
            line_comment(&comment(
                "src/b.rs",
                9,
                CommentSide::Old,
                " Keep this line. "
            ))
            .unwrap(),
            serde_json::json!({ "path": "src/b.rs", "line": 9, "side": "LEFT", "body": "Keep this line." })
        );
        assert_eq!(
            line_comment(&comment("a.rs", 1, CommentSide::New, "Why?")).unwrap()["side"],
            "RIGHT"
        );
    }

    #[test]
    fn empty_line_comments_are_refused() {
        assert!(line_comment(&comment("a.rs", 1, CommentSide::New, "  ")).is_err());
        assert!(line_comment(&comment("a.rs", 0, CommentSide::New, "Why?")).is_err());
    }

    #[test]
    fn reads_the_reactions_and_which_are_mine() {
        let out = r#"{"id":1,"path":"a.rs","line":4,"side":"RIGHT","body":"Why?","user":{"login":"them"},"created_at":"t","html_url":"u","reactions":{"url":"x","total_count":3,"+1":2,"-1":0,"laugh":0,"hooray":0,"confused":0,"heart":1,"rocket":0,"eyes":0}}
"#;
        let mut comments = parse_comments(out).unwrap();
        let states = parse_thread_states(
            r#"{"id":1,"mine":["HEART"]}
{"id":2,"mine":[]}
"#,
        )
        .unwrap();
        mark_states(&mut comments, &states);
        assert!(!comments[0].resolved);
        assert_eq!(
            comments[0].reactions,
            [
                Reaction {
                    kind: ReactionKind::ThumbsUp,
                    count: 2,
                    mine: false
                },
                Reaction {
                    kind: ReactionKind::Heart,
                    count: 1,
                    mine: true
                },
            ]
        );
    }

    #[test]
    fn reads_the_comments_still_on_a_line() {
        let out = r#"{"id":2,"in_reply_to_id":1,"path":"a.rs","line":4,"side":"RIGHT","body":"Yes.","user":{"login":"me"},"created_at":"2026-10-27T10:05:00Z","html_url":"https://github.com/o/r/pull/7#discussion_r2"}
{"id":1,"in_reply_to_id":null,"path":"a.rs","line":4,"side":"RIGHT","body":"Why?","user":{"login":"them"},"created_at":"2026-10-27T10:00:00Z","html_url":"https://github.com/o/r/pull/7#discussion_r1"}
{"id":3,"path":"b.rs","line":null,"side":"LEFT","body":"Old.","user":null,"created_at":"2026-10-27T09:00:00Z","html_url":"u"}
"#;
        let comments = parse_comments(out).unwrap();
        assert_eq!(comments.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(comments[0].author, "them");
        assert_eq!(comments[1].reply_to, Some(1));
        assert_eq!(comments[1].side, CommentSide::New);
    }

    #[test]
    fn finds_the_thread_by_its_first_comment() {
        let out = r#"{"id":"PRRT_1","first":1}
{"id":"PRRT_2","first":2}
"#;
        assert_eq!(thread_id_of(out, 2).unwrap(), Some("PRRT_2".into()));
    }

    #[test]
    fn a_thread_not_listed_has_no_id() {
        let out = r#"{"id":"PRRT_1","first":1}
"#;
        assert_eq!(thread_id_of(out, 3).unwrap(), None);
        assert_eq!(thread_id_of("", 3).unwrap(), None);
    }

    #[test]
    fn a_thread_with_no_first_comment_is_skipped() {
        let out = r#"{"id":"PRRT_1","first":null}
{"id":"PRRT_2","first":4}
"#;
        assert_eq!(thread_id_of(out, 1).unwrap(), None);
        assert_eq!(thread_id_of(out, 4).unwrap(), Some("PRRT_2".into()));
    }

    #[test]
    fn marks_resolved_threads_on_their_first_comment() {
        let out = r#"{"id":1,"in_reply_to_id":null,"path":"a.rs","line":4,"side":"RIGHT","body":"Why?","user":{"login":"them"},"created_at":"2026-10-27T10:00:00Z","html_url":"u1"}
{"id":2,"in_reply_to_id":1,"path":"a.rs","line":4,"side":"RIGHT","body":"Yes.","user":{"login":"me"},"created_at":"2026-10-27T10:05:00Z","html_url":"u2"}
{"id":3,"in_reply_to_id":null,"path":"b.rs","line":2,"side":"RIGHT","body":"Hm.","user":{"login":"them"},"created_at":"2026-10-27T10:10:00Z","html_url":"u3"}
"#;
        let mut comments = parse_comments(out).unwrap();
        let states = parse_thread_states(
            r#"{"id":1,"mine":[],"resolved":true}
{"id":2,"mine":[],"resolved":true}
{"id":3,"mine":[],"resolved":false}
"#,
        )
        .unwrap();
        mark_states(&mut comments, &states);
        let resolved: Vec<_> = comments.iter().map(|c| (c.id, c.resolved)).collect();
        assert_eq!(resolved, [(1, true), (2, false), (3, false)]);
    }
}
