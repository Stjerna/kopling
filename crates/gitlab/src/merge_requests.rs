//! A repo's merge requests on GitLab: listing, downloading, what a
//! review needs, and approving.

use anyhow::{Context, Result, bail};
use git2::Repository;
use kopling_git::DiffRange;
use kopling_git::actions::Outcome;
use kopling_hosts::{
    ChangeRequest, Checks, HostKind, Review, ReviewInfo, ReviewState, ReviewVerdict, description,
};
use serde::Deserialize;

use crate::project::{Project, graphql};

/// The most merge requests [`merge_requests`] lists.
pub const MAX_MERGE_REQUESTS: usize = 100;

/// Where merge request `iid`'s commits are kept: `refs/kopling/mr/7`.
pub(crate) fn local_ref(iid: u64) -> String {
    format!("{}/{iid}", HostKind::GitLab.refs())
}

/// Where GitLab keeps merge request `iid`'s commits.
fn remote_ref(iid: u64) -> String {
    format!("refs/merge-requests/{iid}/head")
}

/// `!7`, as GitLab names merge request 7.
pub(crate) fn name(iid: u64) -> String {
    format!("!{iid}")
}

#[derive(Deserialize)]
pub(crate) struct User {
    pub username: String,
}

/// A merge request's fields in a GraphQL query, for [`Gql`].
pub(crate) const MR_FIELDS: &str = "iid title draft webUrl sourceBranch targetBranch \
    createdAt updatedAt author { username bot } headPipeline { status } \
    approvedBy { nodes { username } } project { fullPath }";

/// A merge request as GraphQL sends [`MR_FIELDS`].
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Gql {
    /// A number, as text; a plain number is taken too.
    pub iid: Iid,
    pub title: String,
    #[serde(default)]
    pub draft: bool,
    pub web_url: String,
    #[serde(default)]
    pub source_branch: String,
    #[serde(default)]
    pub target_branch: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    pub author: Option<GqlUser>,
    pub head_pipeline: Option<Pipeline>,
    #[serde(default)]
    pub approved_by: Option<Nodes<GqlUser>>,
    /// Only asked for the user's own merge requests, for notifications.
    #[serde(default)]
    pub reviewers: Option<Nodes<GqlReviewer>>,
    pub project: Option<GqlProject>,
}

#[derive(Deserialize)]
pub(crate) struct GqlUser {
    pub username: String,
    #[serde(default)]
    pub bot: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GqlReviewer {
    username: String,
    merge_request_interaction: Option<Interaction>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interaction {
    review_state: Option<String>,
}

impl GqlReviewer {
    fn asked_for_changes(&self) -> bool {
        self.merge_request_interaction
            .as_ref()
            .and_then(|i| i.review_state.as_deref())
            == Some("REQUESTED_CHANGES")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GqlProject {
    pub full_path: String,
}

#[derive(Deserialize)]
pub(crate) struct Nodes<T> {
    pub nodes: Vec<T>,
}

/// A merge request's number in a project.
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Iid {
    Text(String),
    Number(u64),
}

impl Gql {
    pub(crate) fn number(&self) -> u64 {
        match &self.iid {
            Iid::Text(t) => t.parse().unwrap_or_default(),
            Iid::Number(n) => *n,
        }
    }

    /// Who approved it, and who asked for changes when the query asks
    /// for that. GitLab takes approvals back on new commits where
    /// the project says so; those left still count.
    pub(crate) fn reviews(&self) -> Vec<Review> {
        self.approved_by
            .iter()
            .flat_map(|a| &a.nodes)
            .map(|u| Review {
                author: u.username.clone(),
                state: ReviewState::Approved,
                outdated: false,
            })
            .chain(
                self.reviewers
                    .iter()
                    .flat_map(|r| &r.nodes)
                    .filter(|r| r.asked_for_changes())
                    .map(|r| Review {
                        author: r.username.clone(),
                        state: ReviewState::ChangesRequested,
                        outdated: false,
                    }),
            )
            .collect()
    }

    pub(crate) fn checks(&self) -> Checks {
        checks(self.head_pipeline.as_ref())
    }

    fn change_request(self) -> ChangeRequest {
        ChangeRequest {
            number: self.number(),
            reviews: self.reviews(),
            checks: self.checks(),
            title: self.title,
            author: self.author.map(|a| a.username).unwrap_or_default(),
            head: self.source_branch,
            base: self.target_branch,
            draft: self.draft,
            url: self.web_url,
            updated_at: self.updated_at,
        }
    }
}

/// The project's open merge requests, newest first, with who approved
/// them and how their pipelines stand.
pub fn merge_requests(repo: &Repository) -> Result<Vec<ChangeRequest>> {
    let project = Project::of(repo)?;
    let query = format!(
        "query($path: ID!) {{ project(fullPath: $path) {{ mergeRequests(state: opened, \
         first: {MAX_MERGE_REQUESTS}, sort: CREATED_DESC) {{ nodes {{ {MR_FIELDS} }} }} }} }}"
    );
    let data = graphql(&project.host, &query, &[("path", &project.path)])?;
    parse_list(data)
}

fn parse_list(mut data: serde_json::Value) -> Result<Vec<ChangeRequest>> {
    let project = data["project"].take();
    if project.is_null() {
        bail!("GitLab has no such project, or you can't see it");
    }
    let list: Nodes<Gql> = serde_json::from_value(project["mergeRequests"].clone())
        .context("could not read the list from glab")?;
    Ok(list.nodes.into_iter().map(Gql::change_request).collect())
}

/// One merge request, as GitLab's API sends it.
#[derive(Deserialize)]
pub(crate) struct One {
    pub iid: u64,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub web_url: String,
    pub author: Option<User>,
    /// `opened`, `closed`, `locked` or `merged`.
    pub state: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub work_in_progress: bool,
    pub source_branch: String,
    pub target_branch: String,
    /// Its newest commit.
    pub sha: String,
    #[serde(default)]
    pub head_pipeline: Option<Pipeline>,
}

#[derive(Deserialize)]
pub(crate) struct Pipeline {
    pub status: String,
}

fn one(project: &Project, iid: u64) -> Result<One> {
    let out = project.api(&[&project.mr_path(iid)])?;
    serde_json::from_str(&out).context("could not read the merge request from glab")
}

/// The branch merge request `iid` would merge into.
pub fn target_branch(repo: &Repository, iid: u64) -> Result<String> {
    Ok(one(&Project::of(repo)?, iid)?.target_branch)
}

/// Downloads merge request `iid` and its `base` branch from the main
/// remote, and returns the range with its changes: from where it split
/// off `base` to its last commit. Works for merge requests from forks
/// too: GitLab keeps their commits in the project.
pub fn open(repo: &Repository, iid: u64, base: &str) -> Result<DiffRange> {
    kopling_hosts::git::download(repo, &remote_ref(iid), &local_ref(iid), base, &name(iid))
}

/// Downloads merge request `iid` again when new commits were pushed to
/// it, and returns its range then. `None` when nothing changed.
pub fn refresh(repo: &Repository, iid: u64) -> Result<Option<DiffRange>> {
    if !kopling_hosts::git::moved(repo, &remote_ref(iid), &local_ref(iid), &name(iid))? {
        return Ok(None);
    }
    let base = target_branch(repo, iid)?;
    open(repo, iid, &base).map(Some)
}

/// The commit merge request `iid` was at when it was downloaded.
pub(crate) fn downloaded_head(repo: &Repository, iid: u64) -> Result<String> {
    kopling_hosts::git::downloaded_head(repo, &local_ref(iid), &name(iid))
}

#[derive(Deserialize)]
struct Approvals {
    #[serde(default)]
    approved_by: Vec<Approver>,
}

#[derive(Deserialize)]
struct Approver {
    user: User,
}

/// Merge request `iid` from GitLab, with who is logged in, who approved
/// it, and whether the downloaded commits are still its newest. Open it
/// first with [`open`].
pub fn review_info(repo: &Repository, iid: u64) -> Result<ReviewInfo> {
    let project = Project::of(repo)?;
    let mr = one(&project, iid)?;
    let viewer: User = serde_json::from_str(&project.api(&["user"])?)
        .context("could not read who is logged in from glab")?;
    // Servers that leave approvals out still show the rest.
    let approvals = project
        .api(&[&format!("{}/approvals", project.mr_path(iid))])
        .ok()
        .and_then(|out| serde_json::from_str::<Approvals>(&out).ok())
        .map(|a| a.approved_by)
        .unwrap_or_default();
    let downloaded = downloaded_head(repo, iid)?;
    Ok(info(mr, viewer.username, approvals, &downloaded))
}

fn info(mr: One, viewer: String, approvals: Vec<Approver>, downloaded: &str) -> ReviewInfo {
    ReviewInfo {
        number: mr.iid,
        title: mr.title,
        url: mr.web_url,
        author: mr.author.map(|a| a.username).unwrap_or_default(),
        head: mr.source_branch,
        base: mr.target_branch,
        state: match mr.state.as_str() {
            "opened" => "OPEN",
            "merged" => "MERGED",
            _ => "CLOSED",
        }
        .into(),
        draft: mr.draft || mr.work_in_progress,
        viewer,
        up_to_date: downloaded == mr.sha,
        // GitLab takes approvals back on new commits where the project
        // says so; those left still count.
        reviews: approvals
            .into_iter()
            .map(|a| Review {
                author: a.user.username,
                state: ReviewState::Approved,
                outdated: false,
            })
            .collect(),
        checks: checks(mr.head_pipeline.as_ref()),
        body: description(mr.description.as_deref().unwrap_or_default()),
    }
}

/// How a merge request's newest pipeline stands.
fn checks(pipeline: Option<&Pipeline>) -> Checks {
    let status = pipeline.map(|p| p.status.to_ascii_lowercase());
    match status.as_deref() {
        Some("success") => Checks::Passing,
        Some("failed") => Checks::Failing,
        Some(
            "running"
            | "pending"
            | "created"
            | "preparing"
            | "waiting_for_resource"
            | "waiting_for_callback"
            | "scheduled",
        ) => Checks::Running,
        _ => Checks::None,
    }
}

/// Approves merge request `iid`, or comments on it, as the user `glab`
/// is logged in as. An approval names the downloaded commit, so GitLab
/// refuses it when newer ones were pushed: it never covers code the user
/// has not seen. GitLab has no "request changes" for everyone, so that
/// is refused here.
pub fn review(repo: &Repository, iid: u64, verdict: ReviewVerdict, body: &str) -> Result<Outcome> {
    let body = body.trim();
    let project = Project::of(repo)?;
    let done = match verdict {
        ReviewVerdict::RequestChanges => {
            bail!("GitLab has no \"request changes\" here. Write a comment instead.")
        }
        ReviewVerdict::Comment => {
            if body.is_empty() {
                bail!("write a comment first");
            }
            "Commented on"
        }
        ReviewVerdict::Approve => {
            let sha = downloaded_head(repo, iid)?;
            project
                .api_with_body(
                    "POST",
                    &format!("{}/approve", project.mr_path(iid)),
                    &serde_json::json!({ "sha": sha }),
                )
                .context("GitLab did not take the approval. If new commits came, open the merge request again")?;
            "Approved"
        }
    };
    if !body.is_empty() {
        project.api_with_body(
            "POST",
            &format!("{}/notes", project.mr_path(iid)),
            &serde_json::json!({ "body": body }),
        )?;
    }
    Ok(Outcome {
        message: format!("{done} {}.", name(iid)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let data = serde_json::json!({"project": {"mergeRequests": {"nodes": [
            {"iid": "7", "title": "Fix it", "draft": true, "webUrl": "https://gitlab.com/g/app/-/merge_requests/7",
             "sourceBranch": "fix", "targetBranch": "main", "createdAt": "c", "updatedAt": "2026-12-01T10:00:00Z",
             "author": {"username": "ann", "bot": false}, "headPipeline": {"status": "FAILED"},
             "approvedBy": {"nodes": [{"username": "bo"}]}, "project": {"fullPath": "g/app"}},
            {"iid": "6", "title": "Old", "webUrl": "u", "author": null, "headPipeline": null,
             "approvedBy": {"nodes": []}}
        ]}}});
        let list = parse_list(data).unwrap();
        assert_eq!(
            (list[0].number, list[0].author.as_str(), list[0].draft),
            (7, "ann", true)
        );
        assert_eq!(
            (list[0].head.as_str(), list[0].base.as_str()),
            ("fix", "main")
        );
        assert_eq!(list[0].checks, Checks::Failing);
        assert_eq!(list[0].reviews[0].author, "bo");
        assert_eq!(
            (list[1].author.as_str(), list[1].checks),
            ("", Checks::None)
        );
    }

    #[test]
    fn a_project_gitlab_does_not_show_fails() {
        assert!(parse_list(serde_json::json!({"project": null})).is_err());
    }

    #[test]
    fn a_review_says_who_approved_and_if_it_is_up_to_date() {
        let mr: One = serde_json::from_str(
            r#"{"iid":7,"title":"Fix it","description":"<!-- Why -->\r\nFixes it.","web_url":"u","author":{"username":"ann"},"state":"opened","draft":false,"source_branch":"fix","target_branch":"main","sha":"abc","head_pipeline":{"status":"running"}}"#,
        )
        .unwrap();
        let approvals = vec![Approver {
            user: User {
                username: "bo".into(),
            },
        }];
        let got = info(mr, "me".into(), approvals, "abc");
        assert_eq!((got.state.as_str(), got.up_to_date), ("OPEN", true));
        assert_eq!(got.body, "Fixes it.");
        assert_eq!(got.checks, Checks::Running);
        assert_eq!(got.reviews[0].author, "bo");
        assert_eq!(got.reviews[0].state, ReviewState::Approved);
    }

    #[test]
    fn pipelines_become_checks() {
        let p = |s: &str| Pipeline { status: s.into() };
        assert_eq!(checks(Some(&p("success"))), Checks::Passing);
        assert_eq!(checks(Some(&p("failed"))), Checks::Failing);
        assert_eq!(checks(Some(&p("pending"))), Checks::Running);
        assert_eq!(checks(Some(&p("SUCCESS"))), Checks::Passing);
        assert_eq!(checks(Some(&p("canceled"))), Checks::None);
        assert_eq!(checks(None), Checks::None);
    }

    #[test]
    fn names_and_refs() {
        assert_eq!(name(7), "!7");
        assert_eq!(local_ref(7), "refs/kopling/mr/7");
        assert_eq!(remote_ref(7), "refs/merge-requests/7/head");
    }
}
