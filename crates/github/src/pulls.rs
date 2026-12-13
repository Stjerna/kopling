//! A repo's pull requests on GitHub. They come from the GitHub CLI (`gh`),
//! so they use the user's own login, and so do the reviews sent back.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, bail};
use git2::Repository;
use kopling_git::actions::{NETWORK_TIMEOUT, Outcome, git, run, run_with_input};
use kopling_git::remote::main_remote;
use kopling_git::{DiffRange, repo_root};
use serde::{Deserialize, Serialize};

use crate::reviews::{Checks, Data, GqlReviews, Login, Nodes, REVIEW_FIELDS, Review, graphql_args};

/// The most pull requests [`pull_requests`] lists.
pub const MAX_PULL_REQUESTS: usize = 100;

/// Where a pull request's commits are kept, so a range can name them.
/// Outside `refs/remotes`, so `git fetch --prune` leaves them alone.
pub(crate) const PR_REFS: &str = "refs/kopling/pr";

/// An open pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequest {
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlRepo<T> {
    repository: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlPullRequests {
    pull_requests: Nodes<GqlPullRequest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlPullRequest {
    number: u64,
    title: String,
    author: Option<Login>,
    head_ref_name: String,
    base_ref_name: String,
    is_draft: bool,
    url: String,
    updated_at: String,
    #[serde(flatten)]
    reviews: GqlReviews,
}

/// The main remote's open pull requests, newest first, with their
/// reviews. Asks GitHub through the `gh` command.
pub fn pull_requests(repo: &Repository) -> Result<Vec<PullRequest>> {
    let site = GitHubRepo::of(repo)?;
    let (owner, name) = site.owner_and_name()?;
    let query = format!(
        "query($owner: String!, $name: String!, $limit: Int!) {{ repository(owner: $owner, name: $name) {{ \
         pullRequests(states: OPEN, first: $limit, orderBy: {{field: CREATED_AT, direction: DESC}}) {{ nodes {{ \
         number title author {{ login }} headRefName baseRefName isDraft url updatedAt {REVIEW_FIELDS} }} }} }} }}"
    );
    let args = graphql_args(
        &site.host,
        &query,
        &[("owner", owner), ("name", name)],
        &[("limit", MAX_PULL_REQUESTS as u64)],
    );
    let out = site.gh(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
    let answer: Data<GqlRepo<GqlPullRequests>> =
        serde_json::from_str(&out).context("could not read the list from gh")?;
    Ok(answer
        .data
        .repository
        .pull_requests
        .nodes
        .into_iter()
        .map(|pr| PullRequest {
            number: pr.number,
            title: pr.title,
            author: pr.author.map(|a| a.login).unwrap_or_default(),
            head: pr.head_ref_name,
            base: pr.base_ref_name,
            draft: pr.is_draft,
            url: pr.url,
            updated_at: pr.updated_at,
            reviews: pr.reviews.reviews(),
            checks: pr.reviews.checks(),
        })
        .collect())
}

/// A pull request as a review needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequestReviewInfo {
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
    /// Who `gh` is logged in as.
    pub viewer: String,
    /// True when the downloaded commits are still the pull request's
    /// newest, so a review covers all of it.
    pub up_to_date: bool,
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    pub checks: Checks,
    /// Its description, in markdown, as [`description`] cleans it.
    /// Empty when it has none.
    pub body: String,
}

/// A pull request's description as a reader wants it: with `\n` line
/// ends, without the `<!-- -->` notes templates leave, no runs of blank
/// lines, and trimmed. Empty when nothing else was written.
pub fn description(body: &str) -> String {
    let mut rest = body.replace("\r\n", "\n");
    let mut out = String::new();
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = match rest[start..].find("-->") {
            Some(end) => rest[start + end + 3..].to_string(),
            // Never closed: GitHub hides the rest too.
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

#[derive(Deserialize)]
struct GqlViewed {
    viewer: Login,
    repository: GqlOne,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlOne {
    pull_request: GqlPullRequestView,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GqlPullRequestView {
    number: u64,
    title: String,
    url: String,
    author: Option<Login>,
    state: String,
    is_draft: bool,
    head_ref_name: String,
    base_ref_name: String,
    #[serde(default)]
    body: String,
    #[serde(flatten)]
    reviews: GqlReviews,
}

/// What a review says. GitHub has no "reject": asking for changes is the
/// closest, and it blocks merging where reviews are required.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewVerdict {
    Approve,
    RequestChanges,
    Comment,
}

/// Pull request `number` from GitHub, with who is logged in, its reviews,
/// and whether the downloaded commits are still its newest. Open it first
/// with [`open_pull_request`].
pub fn pull_request_review_info(repo: &Repository, number: u64) -> Result<PullRequestReviewInfo> {
    let site = GitHubRepo::of(repo)?;
    let (owner, name) = site.owner_and_name()?;
    let query = format!(
        "query($owner: String!, $name: String!, $number: Int!) {{ viewer {{ login }} \
         repository(owner: $owner, name: $name) {{ pullRequest(number: $number) {{ \
         number title url body author {{ login }} state isDraft headRefName baseRefName {REVIEW_FIELDS} }} }} }}"
    );
    let args = graphql_args(
        &site.host,
        &query,
        &[("owner", owner), ("name", name)],
        &[("number", number)],
    );
    let out = site.gh(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
    let answer: Data<GqlViewed> =
        serde_json::from_str(&out).context("could not read the pull request from gh")?;
    let pr = answer.data.repository.pull_request;
    let downloaded = downloaded_head(repo, number)?;
    Ok(PullRequestReviewInfo {
        number: pr.number,
        title: pr.title,
        url: pr.url,
        author: pr.author.map(|a| a.login).unwrap_or_default(),
        head: pr.head_ref_name,
        base: pr.base_ref_name,
        state: pr.state,
        draft: pr.is_draft,
        viewer: answer.data.viewer.login,
        up_to_date: downloaded == pr.reviews.head_ref_oid,
        reviews: pr.reviews.reviews(),
        checks: pr.reviews.checks(),
        body: description(&pr.body),
    })
}

/// Sends a review of pull request `number` to GitHub as the user `gh` is
/// logged in as. It covers the commits that were downloaded, not any
/// pushed since, so an approval never covers code the user has not seen.
/// GitHub needs a comment for anything but an approval.
pub fn review_pull_request(
    repo: &Repository,
    number: u64,
    verdict: ReviewVerdict,
    body: &str,
) -> Result<Outcome> {
    let body = body.trim();
    if body.is_empty() {
        match verdict {
            ReviewVerdict::Approve => {}
            ReviewVerdict::RequestChanges => bail!("say what should change"),
            ReviewVerdict::Comment => bail!("write a comment first"),
        }
    }
    let site = GitHubRepo::of(repo)?;
    let commit = downloaded_head(repo, number)?;
    let (event, done) = match verdict {
        ReviewVerdict::Approve => ("APPROVE", "Approved"),
        ReviewVerdict::RequestChanges => ("REQUEST_CHANGES", "Requested changes on"),
        ReviewVerdict::Comment => ("COMMENT", "Commented on"),
    };
    let endpoint = format!("repos/{}/pulls/{number}/reviews", site.path);
    let event = format!("event={event}");
    let commit = format!("commit_id={commit}");
    // `-f` sends each value as a plain string: no `@file` or `-` tricks.
    let field = format!("body={body}");
    let mut args = vec![
        "api",
        "--hostname",
        &site.host,
        "--method",
        "POST",
        &endpoint,
        "-f",
        &event,
        "-f",
        &commit,
    ];
    if !body.is_empty() {
        args.extend(["-f", &field]);
    }
    site.gh(&args)?;
    Ok(Outcome {
        message: format!("{done} #{number}."),
    })
}

/// The commit pull request `number` was at when it was downloaded.
pub(crate) fn downloaded_head(repo: &Repository, number: u64) -> Result<String> {
    let pr_ref = format!("{PR_REFS}/{number}");
    let id = repo
        .refname_to_id(&pr_ref)
        .with_context(|| format!("#{number} is not downloaded. Open it from the list first."))?;
    Ok(id.to_string())
}

/// The main remote, as `gh` names it.
pub(crate) struct GitHubRepo {
    pub(crate) root: PathBuf,
    /// Like `github.com`.
    pub(crate) host: String,
    /// Like `owner/repo`.
    pub(crate) path: String,
}

impl GitHubRepo {
    pub(crate) fn of(repo: &Repository) -> Result<GitHubRepo> {
        let root = repo_root(repo)?;
        let Some(remote) = main_remote(repo)? else {
            bail!("this repo has no remotes");
        };
        let Some(url) = remote.web_url else {
            bail!("{} is not on a website", remote.name);
        };
        let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
        let Some((host, path)) = rest.split_once('/') else {
            bail!("{url} names no repo");
        };
        Ok(GitHubRepo {
            root,
            host: host.to_string(),
            path: path.to_string(),
        })
    }

    /// The owner and the repo's name, as GraphQL takes them.
    fn owner_and_name(&self) -> Result<(&str, &str)> {
        match self.path.split_once('/') {
            Some((owner, name)) if !owner.is_empty() && !name.is_empty() && !name.contains('/') => {
                Ok((owner, name))
            }
            _ => bail!("{} names no repo on {}", self.path, self.host),
        }
    }

    /// `host/owner/repo`, as `gh --repo` takes it.
    fn slug(&self) -> String {
        format!("{}/{}", self.host, self.path)
    }

    /// Runs `gh` with `args` in the repo and returns what it printed.
    pub(crate) fn gh(&self, args: &[&str]) -> Result<String> {
        let mut command = Command::new("gh");
        command.env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1");
        logged(args, run(command, &self.root, args, NETWORK_TIMEOUT))
    }

    /// Like [`GitHubRepo::gh`], with `input` on stdin.
    pub(crate) fn gh_with_input(&self, args: &[&str], input: &str) -> Result<String> {
        let mut command = Command::new("gh");
        command.env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1");
        logged(
            args,
            run_with_input(command, &self.root, args, Some(input), NETWORK_TIMEOUT),
        )
    }
}

/// Logs a `gh` call that failed: what it was, like `gh pr view`, and why.
/// Not the rest of its arguments: they can hold a comment's text.
pub(crate) fn logged(args: &[&str], result: Result<String>) -> Result<String> {
    if let Err(e) = &result {
        let what = args.iter().take(2).copied().collect::<Vec<_>>().join(" ");
        kopling_log::warn!("gh {what} failed: {e:#}");
    }
    result
}

/// Downloads pull request `number` and its `base` branch from the main
/// remote, and returns the range with its changes: from where it split off
/// `base` to its last commit. Works for pull requests from forks too.
pub fn open_pull_request(repo: &Repository, number: u64, base: &str) -> Result<DiffRange> {
    let root = repo_root(repo)?;
    let Some(remote) = main_remote(repo)? else {
        bail!("this repo has no remotes");
    };
    if base.starts_with('-') || !git2::Reference::is_valid_name(&format!("refs/heads/{base}")) {
        bail!("not a branch name: {base}");
    }
    let pr_ref = format!("{PR_REFS}/{number}");
    let base_ref = format!("refs/remotes/{}/{base}", remote.name);
    git(
        &root,
        &[
            "fetch",
            "--no-tags",
            &remote.name,
            &format!("+refs/pull/{number}/head:{pr_ref}"),
            &format!("+refs/heads/{base}:{base_ref}"),
        ],
        NETWORK_TIMEOUT,
    )?;
    let repo = Repository::open(&root)?;
    let head = repo.refname_to_id(&pr_ref)?;
    let fork = repo
        .merge_base(repo.refname_to_id(&base_ref)?, head)
        .with_context(|| format!("#{number} and {base} share no history"))?;
    let short = repo.find_object(fork, None)?.short_id()?;
    Ok(DiffRange::Refs {
        from: short.as_str().unwrap_or_default().to_string(),
        to: pr_ref,
    })
}

/// True when pull request `number` has commits on the main remote that
/// were not downloaded yet. Asks the remote, without downloading anything.
pub fn pull_request_moved(repo: &Repository, number: u64) -> Result<bool> {
    let root = repo_root(repo)?;
    let Some(remote) = main_remote(repo)? else {
        bail!("this repo has no remotes");
    };
    let out = git(
        &root,
        &[
            "ls-remote",
            &remote.name,
            &format!("refs/pull/{number}/head"),
        ],
        NETWORK_TIMEOUT,
    )?;
    let Some(newest) = out.split_whitespace().next() else {
        return Ok(false);
    };
    Ok(newest != downloaded_head(repo, number)?)
}

/// Downloads pull request `number` again when new commits were pushed to
/// it, and returns its range then. `None` when nothing changed. The range
/// starts where it splits off its base, which moves after a rebase.
pub fn refresh_pull_request(repo: &Repository, number: u64) -> Result<Option<DiffRange>> {
    if !pull_request_moved(repo, number)? {
        return Ok(None);
    }
    let base = pull_request_base(repo, number)?;
    open_pull_request(repo, number, &base).map(Some)
}

/// The branch pull request `number` would merge into, from GitHub.
pub fn pull_request_base(repo: &Repository, number: u64) -> Result<String> {
    let site = GitHubRepo::of(repo)?;
    let base = site.gh(&[
        "pr",
        "view",
        &number.to_string(),
        "--repo",
        &site.slug(),
        "--json",
        "baseRefName",
        "--jq",
        ".baseRefName",
    ])?;
    Ok(base.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::description;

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
