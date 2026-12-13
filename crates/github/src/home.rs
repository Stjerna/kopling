//! What the home screen lists: the user's repos and pull requests on each
//! GitHub host `gh` is logged in to, and cloning a repo to open it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use kopling_git::actions::{NETWORK_TIMEOUT, run};
use serde::{Deserialize, Serialize};

use crate::login::check_host;
use crate::reviews::{Checks, Data, GqlReviews, Nodes, REVIEW_FIELDS, Review, graphql_args};

/// The most repos listed per host.
pub const MAX_REPOS: usize = 100;
/// The most pull requests listed per group and host.
pub const MAX_PULL_REQUESTS: usize = 100;
/// A big repo takes a while to clone.
const CLONE_TIMEOUT: Duration = Duration::from_secs(600);

/// A repo the user owns, or works on with others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HomeRepo {
    /// Like `github.com`.
    pub host: String,
    /// Like `owner/repo`.
    pub repo: String,
    pub description: Option<String>,
    pub private: bool,
    pub fork: bool,
    /// When it was last pushed to, like `2026-10-24T09:30:00Z`.
    pub pushed_at: Option<String>,
    pub url: String,
    /// Its copy on this computer, if one is known.
    pub local: Option<PathBuf>,
}

/// An open pull request somewhere on a host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HomePullRequest {
    pub host: String,
    /// Like `owner/repo`.
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    /// The author is an app, like Dependabot. Search finds its pull
    /// requests as `author:app/dependabot`.
    pub bot: bool,
    pub draft: bool,
    /// The branch with the changes. Empty when GitHub didn't say.
    pub head: String,
    pub url: String,
    /// When it was opened, like `2026-10-24T09:30:00Z`. Empty when
    /// GitHub didn't say.
    pub created_at: String,
    /// When it last changed, like `2026-10-24T09:30:00Z`.
    pub updated_at: String,
    pub reviews: Vec<Review>,
    /// How the CI checks on its newest commit stand.
    pub checks: Checks,
    /// Its repo's copy on this computer, if one is known.
    pub local: Option<PathBuf>,
}

/// The user's open pull requests, in two groups.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MyPullRequests {
    /// Someone asked the user to review these.
    pub review_requested: Vec<HomePullRequest>,
    /// The user opened these.
    pub authored: Vec<HomePullRequest>,
    /// Everyone with pull requests waiting for the user's review, most
    /// first, whatever the author filters say: to pick from.
    pub authors: Vec<PullRequestAuthor>,
}

/// Someone with pull requests waiting for the user's review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequestAuthor {
    /// As the filters take it: `app/dependabot` for a bot.
    pub login: String,
    /// How many are waiting.
    pub count: usize,
}

/// Adds the authors of `prs` to `into`, one each (logins ignore case),
/// then puts the ones with most first.
pub fn count_authors(into: &mut Vec<PullRequestAuthor>, prs: &[HomePullRequest]) {
    for pr in prs.iter().filter(|pr| !pr.author.is_empty()) {
        let login = if pr.bot {
            format!("app/{}", pr.author)
        } else {
            pr.author.clone()
        };
        match into
            .iter_mut()
            .find(|a| a.login.eq_ignore_ascii_case(&login))
        {
            Some(a) => a.count += 1,
            None => into.push(PullRequestAuthor { login, count: 1 }),
        }
    }
    into.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.login.to_lowercase().cmp(&b.login.to_lowercase()))
    });
}

/// Adds `more` to `into`, as [`count_authors`] does: across hosts.
pub fn add_authors(into: &mut Vec<PullRequestAuthor>, more: Vec<PullRequestAuthor>) {
    for m in more {
        match into
            .iter_mut()
            .find(|a| a.login.eq_ignore_ascii_case(&m.login))
        {
            Some(a) => a.count += m.count,
            None => into.push(m),
        }
    }
    count_authors(into, &[]);
}

#[derive(Deserialize)]
struct ApiRepo {
    full_name: String,
    description: Option<String>,
    private: bool,
    fork: bool,
    pushed_at: Option<String>,
    html_url: String,
}

#[derive(Deserialize)]
struct Search {
    search: Nodes<SearchPullRequest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPullRequest {
    number: u64,
    title: String,
    author: Option<SearchAuthor>,
    repository: SearchRepository,
    is_draft: bool,
    #[serde(default)]
    head_ref_name: String,
    url: String,
    #[serde(default)]
    created_at: String,
    updated_at: String,
    #[serde(flatten)]
    reviews: GqlReviews,
}

#[derive(Deserialize)]
struct SearchAuthor {
    login: String,
    /// `Bot` for an app.
    #[serde(rename = "__typename", default)]
    kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchRepository {
    name_with_owner: String,
}

/// The repos the user owns, works on with others, or can reach through an
/// organization, last pushed first.
pub fn my_repos(host: &str) -> Result<Vec<HomeRepo>> {
    check_host(host)?;
    let endpoint = format!(
        "user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page={MAX_REPOS}"
    );
    let out = gh(host, &["api", "--hostname", host, &endpoint])?;
    parse_repos(host, &out)
}

fn parse_repos(host: &str, json: &str) -> Result<Vec<HomeRepo>> {
    let list: Vec<ApiRepo> =
        serde_json::from_str(json).context("could not read the repo list from gh")?;
    Ok(list
        .into_iter()
        .map(|r| HomeRepo {
            host: host.to_string(),
            repo: r.full_name,
            description: r.description.filter(|d| !d.trim().is_empty()),
            private: r.private,
            fork: r.fork,
            pushed_at: r.pushed_at,
            url: r.html_url,
            local: None,
        })
        .collect())
}

/// What narrows the pull requests waiting for the user's review. Kept in
/// the settings file, as `pull_request_filters`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PullRequestFilters {
    /// Only ones that asked the user, not a team they are on.
    pub direct_only: bool,
    pub hide_drafts: bool,
    /// Only ones opened by these logins, when there are any. A bot is
    /// `app/dependabot`.
    pub authors: Vec<String>,
    /// Not ones opened by these logins.
    pub hide_authors: Vec<String>,
}

impl PullRequestFilters {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Whether any author filter is on.
    pub fn by_author(&self) -> bool {
        !self.authors.is_empty() || !self.hide_authors.is_empty()
    }

    /// These, with no author filters.
    fn without_authors(&self) -> Self {
        PullRequestFilters {
            authors: Vec::new(),
            hide_authors: Vec::new(),
            ..self.clone()
        }
    }

    /// Fails, saying why, when a login is not one, so nothing typed can
    /// add words of its own to the search.
    pub fn check(&self) -> Result<()> {
        for login in self.authors.iter().chain(&self.hide_authors) {
            check_login(login)?;
        }
        Ok(())
    }

    /// What follows `is:pr is:open` in the search for review requests.
    /// Several authors are any of them: GitHub joins repeated `author:`
    /// with OR.
    fn review_qualifiers(&self) -> String {
        let mut q = vec![if self.direct_only {
            "user-review-requested:@me".to_string()
        } else {
            "review-requested:@me".to_string()
        }];
        if self.hide_drafts {
            q.push("draft:false".into());
        }
        // A bad login was refused when saved; one typed into the file by
        // hand is left out.
        let ok = |l: &&String| check_login(l).is_ok();
        q.extend(
            self.authors
                .iter()
                .filter(ok)
                .map(|a| format!("author:{a}")),
        );
        q.extend(
            self.hide_authors
                .iter()
                .filter(ok)
                .map(|a| format!("-author:{a}")),
        );
        q.join(" ")
    }
}

/// A GitHub login, like `ann` or `app/dependabot` for a bot.
fn check_login(login: &str) -> Result<()> {
    let name = login.strip_prefix("app/").unwrap_or(login);
    let name = name.strip_suffix("[bot]").unwrap_or(name);
    let ok = !name.is_empty()
        && name.len() <= 39
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !ok {
        bail!("not a GitHub login: {login}");
    }
    Ok(())
}

/// The open pull requests waiting for the user's review, narrowed by
/// `filters`, and the ones they opened, newest first, with their reviews.
/// With an author filter on, the authors come from one more search
/// without it, so all of them stay to pick from.
pub fn my_pull_requests(host: &str, filters: &PullRequestFilters) -> Result<MyPullRequests> {
    let waiting = review_requested(host, filters)?;
    let mut authors = Vec::new();
    if filters.by_author() {
        count_authors(
            &mut authors,
            &review_requested(host, &filters.without_authors())?,
        );
    } else {
        count_authors(&mut authors, &waiting);
    }
    Ok(MyPullRequests {
        review_requested: waiting,
        authored: search_pull_requests(host, "author:@me")?,
        authors,
    })
}

/// Only the open pull requests waiting for the user's review, narrowed
/// by `filters`.
pub fn review_requested(host: &str, filters: &PullRequestFilters) -> Result<Vec<HomePullRequest>> {
    search_pull_requests(host, &filters.review_qualifiers())
}

/// Open pull requests matching `who`, like `author:@me`, newest first.
fn search_pull_requests(host: &str, who: &str) -> Result<Vec<HomePullRequest>> {
    check_host(host)?;
    let query = format!(
        "query($q: String!, $limit: Int!) {{ search(query: $q, type: ISSUE, first: $limit) {{ nodes {{ \
         ... on PullRequest {{ number title author {{ login __typename }} repository {{ nameWithOwner }} \
         isDraft headRefName url createdAt updatedAt {REVIEW_FIELDS} }} }} }} }}"
    );
    let q = format!("is:pr is:open {who} sort:updated-desc");
    let args = graphql_args(
        host,
        &query,
        &[("q", &q)],
        &[("limit", MAX_PULL_REQUESTS as u64)],
    );
    let out = gh(host, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    parse_pull_requests(host, &out)
}

fn parse_pull_requests(host: &str, json: &str) -> Result<Vec<HomePullRequest>> {
    let answer: Data<Search> =
        serde_json::from_str(json).context("could not read the pull requests from gh")?;
    Ok(answer
        .data
        .search
        .nodes
        .into_iter()
        .map(|pr| HomePullRequest {
            host: host.to_string(),
            repo: pr.repository.name_with_owner,
            number: pr.number,
            title: pr.title,
            bot: pr.author.as_ref().is_some_and(|a| a.kind == "Bot"),
            author: pr.author.map(|a| a.login).unwrap_or_default(),
            draft: pr.is_draft,
            head: pr.head_ref_name,
            url: pr.url,
            created_at: pr.created_at,
            updated_at: pr.updated_at,
            reviews: pr.reviews.reviews(),
            checks: pr.reviews.checks(),
            local: None,
        })
        .collect())
}

/// Clones `repo` (like `owner/name`) from `host` into a new folder named
/// after it in `into`, and returns that folder.
pub fn clone(host: &str, repo: &str, into: &Path) -> Result<PathBuf> {
    check_host(host)?;
    let name = check_repo(repo)?;
    if !into.is_absolute() {
        bail!("use a full path, like /home/you/code");
    }
    let target = into.join(name);
    if target.exists() {
        bail!("{} is there already", target.display());
    }
    std::fs::create_dir_all(into).with_context(|| format!("could not make {}", into.display()))?;
    let source = format!("{host}/{repo}");
    let target_arg = target.to_string_lossy();
    let mut command = Command::new("gh");
    command.env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1");
    run(
        command,
        into,
        &["repo", "clone", &source, &target_arg],
        CLONE_TIMEOUT,
    )?;
    Ok(target)
}

/// Checks `repo` is `owner/name` with nothing `gh` or a path could misread,
/// and returns `name`.
fn check_repo(repo: &str) -> Result<&str> {
    let ok_part = |part: &str| {
        !part.is_empty()
            && part.len() <= 100
            && !part.starts_with(['-', '.'])
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((owner, name)) if ok_part(owner) && ok_part(name) => Ok(name),
        _ => bail!("not a repo name: {repo}"),
    }
}

/// Runs `gh` against `host`. `GH_HOST` points commands with no host flag,
/// like `gh search`, at it.
fn gh(host: &str, args: &[&str]) -> Result<String> {
    let mut command = Command::new("gh");
    command
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .env("GH_HOST", host);
    crate::pulls::logged(args, run(command, &std::env::temp_dir(), args, NETWORK_TIMEOUT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_repos() {
        let json = r#"[
            {"full_name":"me/app","description":"An app","private":true,"fork":false,
             "pushed_at":"2026-10-24T09:30:00Z","html_url":"https://github.com/me/app","extra":1},
            {"full_name":"org/lib","description":"  ","private":false,"fork":true,
             "pushed_at":null,"html_url":"https://github.com/org/lib"}
        ]"#;
        let repos = parse_repos("github.com", json).unwrap();
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].repo, "me/app");
        assert_eq!(repos[0].description.as_deref(), Some("An app"));
        assert!(repos[0].private);
        assert_eq!(repos[1].description, None);
        assert!(repos[1].fork);
        assert_eq!(repos[1].pushed_at, None);
        assert_eq!(repos[1].host, "github.com");
    }

    #[test]
    fn reads_pull_requests() {
        let json = r#"{"data":{"search":{"nodes":[
            {"number":7,"title":"Fix it","author":{"login":"ann","__typename":"User"},
             "repository":{"nameWithOwner":"me/app"},
             "isDraft":true,"url":"https://github.com/me/app/pull/7",
             "createdAt":"2026-10-20T08:00:00Z","updatedAt":"2026-10-24T09:30:00Z",
             "headRefOid":"abc","latestOpinionatedReviews":{"nodes":[
               {"state":"APPROVED","author":{"login":"bob"},"commit":{"oid":"abc"}}]}},
            {"number":8,"title":"Ghost","author":null,
             "repository":{"nameWithOwner":"org/lib"},
             "isDraft":false,"url":"https://github.com/org/lib/pull/8","updatedAt":"2026-10-23T09:30:00Z",
             "headRefOid":"def","latestOpinionatedReviews":{"nodes":[]}},
            {"number":9,"title":"Bump","author":{"login":"dependabot","__typename":"Bot"},
             "repository":{"nameWithOwner":"org/lib"},
             "isDraft":false,"url":"https://github.com/org/lib/pull/8","updatedAt":"2026-10-23T09:30:00Z",
             "headRefOid":"def","latestOpinionatedReviews":{"nodes":[]}}
        ]}}}"#;
        let prs = parse_pull_requests("github.com", json).unwrap();
        assert_eq!(prs.len(), 3);
        assert_eq!(prs[0].repo, "me/app");
        assert!(!prs[0].bot);
        assert!(prs[2].bot);
        assert_eq!(prs[0].author, "ann");
        assert!(prs[0].draft);
        assert_eq!(prs[0].reviews.len(), 1);
        assert_eq!(prs[0].reviews[0].author, "bob");
        assert!(!prs[0].reviews[0].outdated);
        assert_eq!(prs[0].created_at, "2026-10-20T08:00:00Z");
        assert_eq!(prs[1].created_at, "");
        assert_eq!(prs[1].author, "");
        assert!(prs[1].reviews.is_empty());
    }

    #[test]
    fn reads_the_head_branch() {
        let json = r#"{"data":{"search":{"nodes":[
            {"number":7,"title":"Fix it","author":{"login":"ann","__typename":"User"},
             "repository":{"nameWithOwner":"me/app"},
             "isDraft":false,"headRefName":"fix","url":"https://github.com/me/app/pull/7",
             "updatedAt":"2026-10-24T09:30:00Z",
             "headRefOid":"abc","latestOpinionatedReviews":{"nodes":[]}},
            {"number":8,"title":"Ghost","author":{"login":"ann","__typename":"User"},
             "repository":{"nameWithOwner":"org/lib"},
             "isDraft":false,"url":"https://github.com/org/lib/pull/8","updatedAt":"2026-10-23T09:30:00Z",
             "headRefOid":"def","latestOpinionatedReviews":{"nodes":[]}}
        ]}}}"#;
        let prs = parse_pull_requests("github.com", json).unwrap();
        assert_eq!(prs.len(), 2);
        assert_eq!(prs[0].head, "fix");
        assert_eq!(prs[1].head, "");
    }

    #[test]
    fn filters_narrow_the_review_search() {
        let none = PullRequestFilters::default();
        assert_eq!(none.review_qualifiers(), "review-requested:@me");
        let all = PullRequestFilters {
            direct_only: true,
            hide_drafts: true,
            authors: vec!["ann".into(), "bob".into()],
            hide_authors: vec!["app/dependabot".into()],
        };
        assert_eq!(
            all.review_qualifiers(),
            "user-review-requested:@me draft:false author:ann author:bob -author:app/dependabot"
        );
    }

    #[test]
    fn counts_authors_most_first() {
        let pr = |author: &str, bot: bool| HomePullRequest {
            host: "github.com".into(),
            repo: "me/app".into(),
            number: 1,
            title: String::new(),
            author: author.into(),
            bot,
            draft: false,
            head: String::new(),
            url: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            reviews: Vec::new(),
            checks: Checks::None,
            local: None,
        };
        let mut authors = Vec::new();
        count_authors(
            &mut authors,
            &[
                pr("bob", false),
                pr("dependabot", true),
                pr("Bob", false),
                pr("", false),
                pr("ann", false),
            ],
        );
        let got = |a: &[PullRequestAuthor]| -> Vec<(String, usize)> {
            a.iter().map(|a| (a.login.clone(), a.count)).collect()
        };
        assert_eq!(
            got(&authors),
            [
                ("bob".into(), 2),
                ("ann".into(), 1),
                ("app/dependabot".into(), 1)
            ]
        );
        // Another host's, added in.
        add_authors(
            &mut authors,
            vec![
                PullRequestAuthor {
                    login: "ANN".into(),
                    count: 2,
                },
                PullRequestAuthor {
                    login: "cy".into(),
                    count: 1,
                },
            ],
        );
        assert_eq!(
            got(&authors),
            [
                ("ann".into(), 3),
                ("bob".into(), 2),
                ("app/dependabot".into(), 1),
                ("cy".into(), 1)
            ]
        );
    }

    #[test]
    fn filters_take_logins_only() {
        let with = |login: &str| PullRequestFilters {
            hide_authors: vec![login.into()],
            ..Default::default()
        };
        for good in ["ann", "a-b-1", "app/dependabot", "renovate[bot]"] {
            assert!(with(good).check().is_ok(), "{good}");
        }
        for bad in [
            "",
            "ann is:closed",
            "repo:x/y",
            "-ann",
            "app/",
            "a/b",
            &"a".repeat(40),
        ] {
            assert!(with(bad).check().is_err(), "{bad}");
        }
        // One typed into the file by hand is left out of the search.
        assert_eq!(
            with("x is:closed").review_qualifiers(),
            "review-requested:@me"
        );
    }

    #[test]
    fn repo_names() {
        assert_eq!(check_repo("me/app").unwrap(), "app");
        assert_eq!(check_repo("my-org/app.rs").unwrap(), "app.rs");
        assert!(check_repo("me").is_err());
        assert!(check_repo("me/").is_err());
        assert!(check_repo("-x/app").is_err());
        assert!(check_repo("me/..").is_err());
        assert!(check_repo("me/a/b").is_err());
        assert!(check_repo("me/a b").is_err());
    }

    #[test]
    fn clone_wants_a_full_path() {
        assert!(clone("github.com", "me/app", Path::new("code")).is_err());
    }
}
