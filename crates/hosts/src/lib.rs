//! Code hosts, like GitHub and GitLab, as the rest of kopling sees them.
//!
//! A code host keeps a repo and its change requests: GitHub's pull
//! requests, GitLab's merge requests. Each host's crate implements
//! [`CodeHost`]. The server picks one for a repo by [`HostKind::of_host`]
//! and calls it, so its routes don't care which host it is.

use anyhow::Result;
use git2::Repository;
use kopling_git::DiffRange;
use kopling_git::actions::Outcome;
use kopling_git::comments::{LineComment, PostedComment, ReactionKind};
use serde::{Deserialize, Serialize};

pub mod git;
pub mod home;
pub mod login;
pub mod worktrees;

/// Which code host a repo is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostKind {
    #[serde(rename = "github")]
    GitHub,
    #[serde(rename = "gitlab")]
    GitLab,
}

impl HostKind {
    pub const ALL: [HostKind; 2] = [HostKind::GitHub, HostKind::GitLab];

    /// The host a server name like `gitlab.example.com` is, by its name.
    /// Self-hosted GitLab servers without `gitlab` in their name pass as
    /// GitHub here; the server checks `glab`'s logins first for those.
    pub fn of_host(host: &str) -> HostKind {
        let host = host.to_ascii_lowercase();
        if host.split(['.', '-']).any(|part| part == "gitlab") {
            HostKind::GitLab
        } else {
            HostKind::GitHub
        }
    }

    /// Its name, like "GitHub".
    pub fn name(self) -> &'static str {
        match self {
            HostKind::GitHub => "GitHub",
            HostKind::GitLab => "GitLab",
        }
    }

    /// Change request `number`'s mark: "#7" on GitHub, "!7" on GitLab.
    pub fn mark(self, number: u64) -> String {
        match self {
            HostKind::GitHub => format!("#{number}"),
            HostKind::GitLab => format!("!{number}"),
        }
    }

    /// Where a downloaded change request is kept, so a range can name
    /// it: `refs/kopling/pr/7` or `refs/kopling/mr/7`. Outside
    /// `refs/remotes`, so `git fetch --prune` leaves them alone.
    pub const fn refs(self) -> &'static str {
        match self {
            HostKind::GitHub => "refs/kopling/pr",
            HostKind::GitLab => "refs/kopling/mr",
        }
    }
}

/// An open change request: a pull request or a merge request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeRequest {
    pub number: u64,
    pub title: String,
    pub author: String,
    /// The branch with the changes.
    pub head: String,
    /// The branch it would merge into.
    pub base: String,
    pub draft: bool,
    pub url: String,
    /// When it last changed, like `2026-10-24T09:30:00Z`.
    pub updated_at: String,
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    pub checks: Checks,
}

/// A reviewer's latest approval or request for changes. Plain comments
/// and dismissed reviews are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Review {
    pub author: String,
    pub state: ReviewState,
    /// True when commits were pushed after it, so it was on older code.
    pub outdated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    Approved,
    ChangesRequested,
}

/// How the CI checks on a change request's newest commit stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Checks {
    /// It has no checks.
    #[default]
    None,
    Running,
    Passing,
    Failing,
}

/// A change request as a review needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewInfo {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub author: String,
    /// The branch with the changes.
    pub head: String,
    /// The branch it would merge into.
    pub base: String,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    pub draft: bool,
    /// Who the host's CLI is logged in as.
    pub viewer: String,
    /// True when the downloaded commits are still the change request's
    /// newest, so a review covers all of it.
    pub up_to_date: bool,
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    pub checks: Checks,
    /// Its description, in markdown, without template notes. Empty when
    /// it has none.
    pub body: String,
}

/// What a review says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewVerdict {
    Approve,
    RequestChanges,
    Comment,
}

/// A change request's description as a reader wants it: with `\n` line
/// ends, without the `<!-- -->` notes templates leave, no runs of blank
/// lines, and trimmed. Empty when nothing else was written.
pub fn description(body: &str) -> String {
    let mut rest = body.replace("\r\n", "\n");
    let mut out = String::new();
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = match rest[start..].find("-->") {
            Some(end) => rest[start + end + 3..].to_string(),
            // Never closed: the hosts hide the rest too.
            None => String::new(),
        };
    }
    out.push_str(&rest);
    let mut lines: Vec<&str> = Vec::new();
    for line in out.lines() {
        let blank = line.trim().is_empty();
        if blank && lines.last().is_none_or(|l| l.trim().is_empty()) {
            continue;
        }
        lines.push(if blank { "" } else { line.trim_end() });
    }
    lines.join("\n").trim().to_string()
}

/// What kopling does with a repo's change requests on its code host.
/// Calls take the repo and, mostly, the change request's number. A host
/// that can't do a call says so in its error.
pub trait CodeHost: Send + Sync {
    fn kind(&self) -> HostKind;

    /// The main remote's open change requests, newest first.
    fn change_requests(&self, repo: &Repository) -> Result<Vec<ChangeRequest>>;

    /// The branch change request `number` would merge into.
    fn base(&self, repo: &Repository, number: u64) -> Result<String>;

    /// Downloads change request `number` and its `base` branch, and
    /// returns the range with its changes.
    fn open(&self, repo: &Repository, number: u64, base: &str) -> Result<DiffRange>;

    /// Downloads change request `number` again when new commits were
    /// pushed to it, and returns its range then. `None` when nothing
    /// changed.
    fn refresh(&self, repo: &Repository, number: u64) -> Result<Option<DiffRange>>;

    /// A downloaded change request as the host has it now.
    fn review_info(&self, repo: &Repository, number: u64) -> Result<ReviewInfo>;

    /// Sends a review of the commits that were downloaded.
    fn review(
        &self,
        repo: &Repository,
        number: u64,
        verdict: ReviewVerdict,
        body: &str,
    ) -> Result<Outcome>;

    /// The line comments on change request `number`, oldest first.
    fn comments(&self, repo: &Repository, number: u64) -> Result<Vec<PostedComment>>;

    /// Posts a line comment now, on the commit that was downloaded.
    fn comment_on_line(
        &self,
        repo: &Repository,
        number: u64,
        comment: &LineComment,
    ) -> Result<PostedComment>;

    /// Answers the thread that line comment `to` starts.
    fn reply(&self, repo: &Repository, number: u64, to: u64, body: &str) -> Result<PostedComment>;

    /// Adds the user's `kind` reaction to a line comment, or takes it back.
    fn react(
        &self,
        repo: &Repository,
        number: u64,
        comment: u64,
        kind: ReactionKind,
        on: bool,
    ) -> Result<()>;

    /// Marks the thread that line comment `comment` starts resolved, or
    /// opens it again.
    fn resolve(&self, repo: &Repository, number: u64, comment: u64, on: bool) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_named_gitlab_is_gitlab() {
        assert_eq!(HostKind::of_host("gitlab.com"), HostKind::GitLab);
        assert_eq!(HostKind::of_host("gitlab.example.com"), HostKind::GitLab);
        assert_eq!(HostKind::of_host("code.gitlab-int.org"), HostKind::GitLab);
        assert_eq!(HostKind::of_host("GitLab.com"), HostKind::GitLab);
    }

    #[test]
    fn other_hosts_are_github() {
        assert_eq!(HostKind::of_host("github.com"), HostKind::GitHub);
        assert_eq!(HostKind::of_host("github.example.com"), HostKind::GitHub);
        assert_eq!(HostKind::of_host("mygitlabby.com"), HostKind::GitHub);
    }

    #[test]
    fn kinds_have_short_json_names() {
        assert_eq!(
            serde_json::to_string(&HostKind::GitHub).unwrap(),
            "\"github\""
        );
        assert_eq!(
            serde_json::to_string(&HostKind::GitLab).unwrap(),
            "\"gitlab\""
        );
    }

    #[test]
    fn a_description_loses_template_notes_and_extra_blank_lines() {
        let body = "<!-- Say what it does -->\r\n## What\r\n\r\n\r\nFixes the login.  \r\n<!-- Link the issue -->\r\n\r\nCloses #4";
        assert_eq!(
            description(body),
            "## What\n\nFixes the login.\n\nCloses #4"
        );
    }

    #[test]
    fn a_template_left_as_it_is_is_no_description() {
        assert_eq!(
            description("<!-- Say what it does -->\n\n<!-- Why -->\n"),
            ""
        );
        assert_eq!(description(""), "");
    }

    #[test]
    fn a_note_never_closed_hides_the_rest() {
        assert_eq!(
            description("Fixes it.\n<!-- never closed\nhidden"),
            "Fixes it."
        );
    }
}
