//! Line comments on a merge request. GitLab keeps them in threads it
//! calls discussions, each with an id of its own. kopling names a thread
//! by its first comment's number, as for GitHub, and looks the thread up
//! when it answers or resolves one.

use anyhow::{Context, Result, bail};
use git2::Repository;
use kopling_git::comments::{CommentSide, LineComment, PostedComment, Reaction, ReactionKind};
use serde::Deserialize;
use serde_json::json;

use crate::lines::spot;
use crate::merge_requests::{User, downloaded_head, name};
use crate::project::{Project, gid_number, graphql};

#[derive(Deserialize)]
struct Discussion {
    id: String,
    notes: Vec<Note>,
}

#[derive(Deserialize)]
struct Note {
    id: u64,
    body: String,
    author: Option<User>,
    created_at: String,
    #[serde(default)]
    system: bool,
    #[serde(default)]
    resolved: bool,
    /// Where on the diff. `None` on comments on the merge request as a
    /// whole.
    #[serde(default)]
    position: Option<Position>,
}

#[derive(Deserialize)]
struct Position {
    #[serde(default)]
    old_path: Option<String>,
    #[serde(default)]
    new_path: Option<String>,
    #[serde(default)]
    old_line: Option<u32>,
    #[serde(default)]
    new_line: Option<u32>,
}

impl Position {
    /// The path, line and side kopling shows it on: the new side when it
    /// has a new line, as GitHub does for unchanged lines.
    fn spot(&self) -> Option<(String, u32, CommentSide)> {
        match (self.new_line, self.old_line) {
            (Some(line), _) => Some((self.new_path.clone()?, line, CommentSide::New)),
            (None, Some(line)) => Some((self.old_path.clone()?, line, CommentSide::Old)),
            (None, None) => None,
        }
    }
}

impl Discussion {
    /// Its comments as kopling shows them: `None` for threads on no line.
    fn posted(&self, mr_url: &str) -> Option<Vec<PostedComment>> {
        let first = self.notes.first().filter(|n| !n.system)?;
        let (path, line, side) = first.position.as_ref()?.spot()?;
        Some(
            self.notes
                .iter()
                .filter(|n| !n.system)
                .map(|n| PostedComment {
                    id: n.id,
                    reply_to: (n.id != first.id).then_some(first.id),
                    path: path.clone(),
                    line,
                    side,
                    body: n.body.clone(),
                    author: n
                        .author
                        .as_ref()
                        .map(|a| a.username.clone())
                        .unwrap_or_default(),
                    created_at: n.created_at.clone(),
                    url: format!("{mr_url}#note_{}", n.id),
                    reactions: Vec::new(),
                    resolved: n.id == first.id && first.resolved,
                })
                .collect(),
        )
    }

    fn has(&self, note: u64) -> bool {
        self.notes.iter().any(|n| n.id == note)
    }
}

/// The merge request's threads, one a line.
fn discussions(project: &Project, iid: u64) -> Result<Vec<Discussion>> {
    let endpoint = format!("{}/discussions?per_page=100", project.mr_path(iid));
    let out = project.api(&["--paginate", "--output", "ndjson", &endpoint])?;
    parse(&out)
}

fn parse(out: &str) -> Result<Vec<Discussion>> {
    out.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).context("could not read the comments from glab"))
        .collect()
}

/// The thread comment `note` is in.
fn thread_of(project: &Project, iid: u64, note: u64) -> Result<Discussion> {
    discussions(project, iid)?
        .into_iter()
        .find(|d| d.has(note))
        .with_context(|| format!("comment {note} is not on {} now", name(iid)))
}

/// The line comments on merge request `iid`, oldest first.
pub fn comments(repo: &Repository, iid: u64) -> Result<Vec<PostedComment>> {
    let project = Project::of(repo)?;
    let mr_url = project.mr_url(iid);
    let mut all: Vec<PostedComment> = discussions(&project, iid)?
        .iter()
        .filter_map(|d| d.posted(&mr_url))
        .flatten()
        .collect();
    all.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    if !all.is_empty() {
        // Without them the comments still show, with no emoji.
        if let Ok((viewer, awards)) = awards(&project, iid) {
            for c in &mut all {
                c.reactions = reactions(awards.get(&c.id).map_or(&[][..], |a| a), &viewer);
            }
        }
    }
    Ok(all)
}

/// GitLab's name for an emoji, like `thumbsup`.
fn emoji(kind: ReactionKind) -> &'static str {
    match kind {
        ReactionKind::ThumbsUp => "thumbsup",
        ReactionKind::ThumbsDown => "thumbsdown",
        ReactionKind::Laugh => "laughing",
        ReactionKind::Hooray => "tada",
        ReactionKind::Confused => "confused",
        ReactionKind::Heart => "heart",
        ReactionKind::Rocket => "rocket",
        ReactionKind::Eyes => "eyes",
    }
}

/// The kind of a GitLab emoji name, when kopling shows that one.
fn kind_of(name: &str) -> Option<ReactionKind> {
    match name {
        // GitLab's 👍 is `thumbsup`, and `+1` too on old servers.
        "+1" => Some(ReactionKind::ThumbsUp),
        "-1" => Some(ReactionKind::ThumbsDown),
        "smile" => Some(ReactionKind::Laugh),
        _ => ReactionKind::ALL.into_iter().find(|k| emoji(*k) == name),
    }
}

/// One emoji on a comment: its name, and who gave it.
type Award = (String, String);

/// Who is logged in, and each comment's emoji by its number: one GraphQL
/// call for the whole merge request.
fn awards(
    project: &Project,
    iid: u64,
) -> Result<(String, std::collections::HashMap<u64, Vec<Award>>)> {
    const QUERY: &str = "query($path: ID!, $iid: String!) { currentUser { username } \
        project(fullPath: $path) { mergeRequest(iid: $iid) { notes(first: 100) { nodes { \
        id awardEmoji { nodes { name user { username } } } } } } } }";
    let data = graphql(
        &project.host,
        QUERY,
        &[("path", &project.path), ("iid", &iid.to_string())],
    )?;
    Ok(parse_awards(&data))
}

fn parse_awards(data: &serde_json::Value) -> (String, std::collections::HashMap<u64, Vec<Award>>) {
    let viewer = data["currentUser"]["username"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mut by_note = std::collections::HashMap::new();
    let notes = data["project"]["mergeRequest"]["notes"]["nodes"].as_array();
    for note in notes.into_iter().flatten() {
        let Some(id) = note["id"].as_str().and_then(gid_number) else {
            continue;
        };
        let given: Vec<Award> = note["awardEmoji"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| {
                Some((
                    a["name"].as_str()?.to_string(),
                    a["user"]["username"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ))
            })
            .collect();
        by_note.insert(id, given);
    }
    (viewer, by_note)
}

/// The emoji kopling shows, counted, in [`ReactionKind::ALL`] order.
fn reactions(awards: &[Award], viewer: &str) -> Vec<Reaction> {
    ReactionKind::ALL
        .into_iter()
        .filter_map(|kind| {
            let given: Vec<&Award> = awards
                .iter()
                .filter(|(name, _)| kind_of(name) == Some(kind))
                .collect();
            (!given.is_empty()).then(|| Reaction {
                kind,
                count: given.len() as u32,
                mine: !viewer.is_empty() && given.iter().any(|(_, who)| who == viewer),
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct ApiAward {
    id: u64,
    name: String,
    user: User,
}

/// Gives comment `note` the user's `kind` emoji, or takes it back.
pub fn react(repo: &Repository, iid: u64, note: u64, kind: ReactionKind, on: bool) -> Result<()> {
    let project = Project::of(repo)?;
    let endpoint = format!("{}/notes/{note}/award_emoji", project.mr_path(iid));
    if on {
        project.api_with_body("POST", &endpoint, &json!({ "name": emoji(kind) }))?;
        return Ok(());
    }
    let viewer: User = serde_json::from_str(&project.api(&["user"])?)
        .context("could not read who is logged in from glab")?;
    let given: Vec<ApiAward> = serde_json::from_str(&project.api(&[&endpoint])?)
        .context("could not read the emoji from glab")?;
    let mine = given
        .iter()
        .find(|a| a.user.username == viewer.username && kind_of(&a.name) == Some(kind));
    if let Some(award) = mine {
        project.api(&["--method", "DELETE", &format!("{endpoint}/{}", award.id)])?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Version {
    head_commit_sha: String,
    base_commit_sha: String,
    start_commit_sha: String,
}

/// Posts a line comment on merge request `iid`, on the commits that were
/// downloaded: GitLab puts it on that version of the merge request.
pub fn comment_on_line(
    repo: &Repository,
    iid: u64,
    comment: &LineComment,
) -> Result<PostedComment> {
    let body = comment.body.trim();
    if body.is_empty() {
        bail!("write a comment first");
    }
    if comment.line == 0 || comment.path.is_empty() {
        bail!("the comment has no line to go on");
    }
    let project = Project::of(repo)?;
    let head = downloaded_head(repo, iid)?;
    let versions: Vec<Version> =
        serde_json::from_str(&project.api(&[&format!("{}/versions", project.mr_path(iid))])?)
            .context("could not read the merge request's versions from glab")?;
    let Some(version) = versions.into_iter().find(|v| v.head_commit_sha == head) else {
        bail!(
            "GitLab doesn't know the commits shown. Open {} again.",
            name(iid)
        );
    };
    let at = spot(
        repo,
        &version.base_commit_sha,
        &head,
        &comment.path,
        comment.side,
        comment.line,
    )?;
    let request = json!({
        "body": body,
        "position": {
            "position_type": "text",
            "base_sha": version.base_commit_sha,
            "start_sha": version.start_commit_sha,
            "head_sha": head,
            "old_path": at.old_path,
            "new_path": at.new_path,
            "old_line": at.old_line,
            "new_line": at.new_line,
        },
    });
    let endpoint = format!("{}/discussions", project.mr_path(iid));
    let out = project.api_with_body("POST", &endpoint, &request)?;
    let posted: Discussion =
        serde_json::from_str(&out).context("could not read the comment from glab")?;
    posted
        .posted(&project.mr_url(iid))
        .and_then(|c| c.into_iter().next())
        .context("GitLab put the comment on no line")
}

/// Answers the thread comment `to` is in.
pub fn reply(repo: &Repository, iid: u64, to: u64, body: &str) -> Result<PostedComment> {
    let body = body.trim();
    if body.is_empty() {
        bail!("write an answer first");
    }
    let project = Project::of(repo)?;
    let mut thread = thread_of(&project, iid, to)?;
    let endpoint = format!("{}/discussions/{}/notes", project.mr_path(iid), thread.id);
    let out = project.api_with_body("POST", &endpoint, &json!({ "body": body }))?;
    let note: Note = serde_json::from_str(&out).context("could not read the answer from glab")?;
    let id = note.id;
    thread.notes.push(note);
    thread
        .posted(&project.mr_url(iid))
        .and_then(|c| c.into_iter().find(|c| c.id == id))
        .context("GitLab put the answer on no line")
}

/// Marks the thread comment `comment` starts resolved, or opens it again.
pub fn resolve(repo: &Repository, iid: u64, comment: u64, on: bool) -> Result<()> {
    let project = Project::of(repo)?;
    let thread = thread_of(&project, iid, comment)?;
    let endpoint = format!("{}/discussions/{}", project.mr_path(iid), thread.id);
    project.api_with_body("PUT", &endpoint, &json!({ "resolved": on }))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREADS: &str = r#"{"id":"d1","notes":[{"id":10,"type":"DiffNote","body":"Why?","author":{"username":"ann"},"created_at":"2026-12-01T10:00:00Z","system":false,"resolved":true,"position":{"old_path":"a.rs","new_path":"a.rs","old_line":3,"new_line":4}},{"id":11,"type":"DiffNote","body":"Because.","author":{"username":"me"},"created_at":"2026-12-01T10:05:00Z","system":false,"resolved":true,"position":{"old_path":"a.rs","new_path":"a.rs","old_line":3,"new_line":4}}]}
{"id":"d2","notes":[{"id":12,"type":null,"body":"Looks good overall.","author":{"username":"bo"},"created_at":"2026-12-01T09:00:00Z","system":false}]}
{"id":"d3","notes":[{"id":13,"type":"DiffNote","body":"Gone?","author":{"username":"bo"},"created_at":"2026-12-01T09:30:00Z","position":{"old_path":"old.rs","new_path":"new.rs","old_line":7,"new_line":null}}]}
{"id":"d4","notes":[{"id":14,"type":null,"body":"added 1 commit","system":true,"created_at":"t","author":null}]}
"#;

    fn posted() -> Vec<PostedComment> {
        parse(THREADS)
            .unwrap()
            .iter()
            .filter_map(|d| d.posted("https://gitlab.com/g/app/-/merge_requests/7"))
            .flatten()
            .collect()
    }

    #[test]
    fn reads_threads_on_lines_only() {
        let ids: Vec<u64> = posted().iter().map(|c| c.id).collect();
        assert_eq!(ids, [10, 11, 13]);
    }

    #[test]
    fn answers_point_at_the_first_comment() {
        let all = posted();
        assert_eq!(all[0].reply_to, None);
        assert_eq!(all[1].reply_to, Some(10));
        assert_eq!(
            all[1].url,
            "https://gitlab.com/g/app/-/merge_requests/7#note_11"
        );
    }

    #[test]
    fn a_resolved_thread_shows_on_its_first_comment() {
        let all = posted();
        assert!(all[0].resolved);
        assert!(!all[1].resolved);
    }

    #[test]
    fn an_unchanged_line_shows_on_the_new_side_and_a_removed_one_on_the_old() {
        let all = posted();
        assert_eq!((all[0].line, all[0].side), (4, CommentSide::New));
        assert_eq!(
            (all[2].path.as_str(), all[2].line, all[2].side),
            ("old.rs", 7, CommentSide::Old)
        );
    }

    #[test]
    fn counts_emoji_and_marks_mine() {
        let data = serde_json::json!({
            "currentUser": {"username": "me"},
            "project": {"mergeRequest": {"notes": {"nodes": [
                {"id": "gid://gitlab/DiffNote/10", "awardEmoji": {"nodes": [
                    {"name": "thumbsup", "user": {"username": "ann"}},
                    {"name": "thumbsup", "user": {"username": "me"}},
                    {"name": "tada", "user": {"username": "bo"}},
                    {"name": "unicorn", "user": {"username": "bo"}}
                ]}},
                {"id": "gid://gitlab/DiffNote/11", "awardEmoji": {"nodes": []}}
            ]}}}
        });
        let (viewer, awards) = parse_awards(&data);
        assert_eq!(viewer, "me");
        let got = reactions(&awards[&10], &viewer);
        assert_eq!(
            got,
            [
                Reaction {
                    kind: ReactionKind::ThumbsUp,
                    count: 2,
                    mine: true
                },
                Reaction {
                    kind: ReactionKind::Hooray,
                    count: 1,
                    mine: false
                },
            ]
        );
        assert!(reactions(&awards[&11], &viewer).is_empty());
    }

    #[test]
    fn every_kind_has_a_gitlab_name() {
        for kind in ReactionKind::ALL {
            assert_eq!(kind_of(emoji(kind)), Some(kind));
        }
        assert_eq!(kind_of("+1"), Some(ReactionKind::ThumbsUp));
    }

    #[test]
    fn finds_the_thread_of_any_of_its_comments() {
        let threads = parse(THREADS).unwrap();
        let found = threads.iter().find(|d| d.has(11)).map(|d| d.id.as_str());
        assert_eq!(found, Some("d1"));
    }
}
