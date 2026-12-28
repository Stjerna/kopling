//! What the home screen lists from GitLab, on each server `glab` is
//! logged in to: the user's projects, the merge requests waiting for
//! their review and the ones they opened, and cloning a project.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use kopling_git::actions::run;
use kopling_hosts::HostKind;
use kopling_hosts::home::{HomePullRequest, HomeRepo, MyPullRequests, Narrow, count_authors};
use kopling_hosts::login::check_host;
use serde::Deserialize;

use crate::merge_requests::{Gql, MR_FIELDS, Nodes};
use crate::project::{glab, graphql};

/// The most projects listed per server.
pub const MAX_REPOS: usize = 100;
/// The most merge requests listed per group and server.
pub const MAX_MERGE_REQUESTS: usize = 100;
/// A big project takes a while to clone.
const CLONE_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
struct ApiProject {
    path_with_namespace: String,
    description: Option<String>,
    /// `private`, `internal` or `public`.
    #[serde(default)]
    visibility: String,
    /// Only on a fork.
    #[serde(default)]
    forked_from_project: Option<serde_json::Value>,
    last_activity_at: Option<String>,
    web_url: String,
}

/// The projects the user is a member of, last active first.
pub fn my_repos(host: &str) -> Result<Vec<HomeRepo>> {
    check_host(host)?;
    let endpoint = format!(
        "projects?membership=true&archived=false&order_by=last_activity_at&per_page={MAX_REPOS}"
    );
    let out = run(
        glab(),
        &std::env::temp_dir(),
        &["api", "--hostname", host, &endpoint],
        kopling_git::actions::NETWORK_TIMEOUT,
    )?;
    parse_repos(host, &out)
}

fn parse_repos(host: &str, json: &str) -> Result<Vec<HomeRepo>> {
    let list: Vec<ApiProject> =
        serde_json::from_str(json).context("could not read the project list from glab")?;
    Ok(list
        .into_iter()
        .map(|p| HomeRepo {
            kind: HostKind::GitLab,
            host: host.to_string(),
            repo: p.path_with_namespace,
            description: p.description.filter(|d| !d.trim().is_empty()),
            private: p.visibility != "public",
            fork: p.forked_from_project.is_some_and(|f| !f.is_null()),
            pushed_at: p.last_activity_at,
            url: p.web_url,
            local: None,
        })
        .collect())
}

/// The open merge requests waiting for the user's review, narrowed by
/// `narrow`, and the ones they opened, newest first, with approvals and
/// pipelines. The authors to pick from come from all of them.
pub fn my_merge_requests(host: &str, narrow: &Narrow) -> Result<MyPullRequests> {
    let (waiting, authored) = both(host)?;
    let mut authors = Vec::new();
    let unnarrowed: Vec<HomePullRequest> = waiting
        .iter()
        .filter(|pr| narrow.without_authors().keeps(pr))
        .cloned()
        .collect();
    count_authors(&mut authors, &unnarrowed);
    Ok(MyPullRequests {
        review_requested: waiting.into_iter().filter(|pr| narrow.keeps(pr)).collect(),
        authored,
        authors,
    })
}

/// Only the open merge requests waiting for the user's review, narrowed
/// by `narrow`.
pub fn review_requested(host: &str, narrow: &Narrow) -> Result<Vec<HomePullRequest>> {
    let (waiting, _) = both(host)?;
    Ok(waiting.into_iter().filter(|pr| narrow.keeps(pr)).collect())
}

/// Only the open merge requests the user opened, with who approved them
/// or asked for changes. The lists elsewhere don't ask GitLab for the
/// second.
pub fn authored(host: &str) -> Result<Vec<HomePullRequest>> {
    let query = format!(
        "query {{ currentUser {{ \
         authoredMergeRequests(state: opened, first: {MAX_MERGE_REQUESTS}, sort: UPDATED_DESC) {{ nodes {{ {MR_FIELDS} \
         reviewers {{ nodes {{ username mergeRequestInteraction {{ reviewState }} }} }} }} }} }} }}"
    );
    parse_authored(host, graphql(host, &query, &[])?)
}

fn parse_authored(host: &str, mut data: serde_json::Value) -> Result<Vec<HomePullRequest>> {
    let mut user = data["currentUser"].take();
    if user.is_null() {
        bail!("not logged in to GitLab on {host}");
    }
    let list: Nodes<Gql> = serde_json::from_value(user["authoredMergeRequests"].take())
        .context("could not read the merge requests from glab")?;
    Ok(list
        .nodes
        .into_iter()
        .map(|mr| home_item(host, mr))
        .collect())
}

/// The merge requests waiting for the user's review, and theirs: one
/// GraphQL call.
fn both(host: &str) -> Result<(Vec<HomePullRequest>, Vec<HomePullRequest>)> {
    let query = format!(
        "query {{ currentUser {{ \
         reviewRequestedMergeRequests(state: opened, first: {MAX_MERGE_REQUESTS}, sort: UPDATED_DESC) {{ nodes {{ {MR_FIELDS} }} }} \
         authoredMergeRequests(state: opened, first: {MAX_MERGE_REQUESTS}, sort: UPDATED_DESC) {{ nodes {{ {MR_FIELDS} }} }} }} }}"
    );
    parse_both(host, graphql(host, &query, &[])?)
}

fn parse_both(
    host: &str,
    mut data: serde_json::Value,
) -> Result<(Vec<HomePullRequest>, Vec<HomePullRequest>)> {
    let mut user = data["currentUser"].take();
    if user.is_null() {
        bail!("not logged in to GitLab on {host}");
    }
    let mut group = |name: &str| -> Result<Vec<HomePullRequest>> {
        let list: Nodes<Gql> = serde_json::from_value(user[name].take())
            .context("could not read the merge requests from glab")?;
        Ok(list
            .nodes
            .into_iter()
            .map(|mr| home_item(host, mr))
            .collect())
    };
    Ok((
        group("reviewRequestedMergeRequests")?,
        group("authoredMergeRequests")?,
    ))
}

fn home_item(host: &str, mr: Gql) -> HomePullRequest {
    HomePullRequest {
        kind: HostKind::GitLab,
        host: host.to_string(),
        number: mr.number(),
        reviews: mr.reviews(),
        checks: mr.checks(),
        repo: mr.project.map(|p| p.full_path).unwrap_or_default(),
        title: mr.title,
        bot: mr.author.as_ref().is_some_and(|a| a.bot),
        author: mr.author.map(|a| a.username).unwrap_or_default(),
        draft: mr.draft,
        head: mr.source_branch,
        url: mr.web_url,
        created_at: mr.created_at,
        updated_at: mr.updated_at,
        local: None,
    }
}

/// Clones `repo` (like `group/app`) from `host` into a new folder named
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
    let source = format!("https://{host}/{repo}");
    let target_arg = target.to_string_lossy();
    run(
        glab(),
        into,
        &["repo", "clone", &source, &target_arg],
        CLONE_TIMEOUT,
    )?;
    Ok(target)
}

/// Checks `repo` is `group/name`, or deeper groups, with nothing `glab`
/// or a path could misread, and returns `name`.
fn check_repo(repo: &str) -> Result<&str> {
    let ok_part = |part: &str| {
        !part.is_empty()
            && part.len() <= 255
            && !part.starts_with(['-', '.'])
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match repo.rsplit_once('/') {
        Some((group, name)) if group.split('/').all(ok_part) && ok_part(name) => Ok(name),
        _ => bail!("not a project path: {repo}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kopling_hosts::Checks;

    fn mr(iid: &str, author: &str, bot: bool, draft: bool) -> serde_json::Value {
        serde_json::json!({
            "iid": iid, "title": "T", "draft": draft, "webUrl": format!("https://gitlab.com/g/app/-/merge_requests/{iid}"),
            "sourceBranch": "fix", "targetBranch": "main", "createdAt": "c", "updatedAt": "u",
            "author": {"username": author, "bot": bot}, "headPipeline": {"status": "SUCCESS"},
            "approvedBy": {"nodes": []}, "project": {"fullPath": "g/sub/app"}
        })
    }

    #[test]
    fn your_merge_requests_say_who_approved_and_who_asked_for_changes() {
        let data = serde_json::json!({"currentUser": {"authoredMergeRequests": {"nodes": [{
            "iid": "3", "title": "Mine", "webUrl": "u", "author": {"username": "me"},
            "headPipeline": null, "project": {"fullPath": "group/app"},
            "approvedBy": {"nodes": [{"username": "ann"}]},
            "reviewers": {"nodes": [
                {"username": "ann", "mergeRequestInteraction": {"reviewState": "APPROVED"}},
                {"username": "bob", "mergeRequestInteraction": {"reviewState": "REQUESTED_CHANGES"}},
                {"username": "cy", "mergeRequestInteraction": null}
            ]}
        }]}}});
        let all = parse_authored("gitlab.com", data).unwrap();
        let reviews: Vec<_> = all[0]
            .reviews
            .iter()
            .map(|r| (r.author.as_str(), r.state))
            .collect();
        use kopling_hosts::ReviewState::{Approved, ChangesRequested};
        assert_eq!(reviews, [("ann", Approved), ("bob", ChangesRequested)]);
        let none = serde_json::json!({ "currentUser": null });
        assert!(parse_authored("gitlab.com", none).is_err());
    }

    #[test]
    fn reads_both_groups() {
        let data = serde_json::json!({"currentUser": {
            "reviewRequestedMergeRequests": {"nodes": [mr("7", "ann", false, false), mr("8", "renovate", true, true)]},
            "authoredMergeRequests": {"nodes": [mr("9", "me", false, false)]}
        }});
        let (waiting, mine) = parse_both("gitlab.com", data).unwrap();
        assert_eq!(waiting.len(), 2);
        assert_eq!(waiting[0].repo, "g/sub/app");
        assert_eq!(waiting[0].kind, HostKind::GitLab);
        assert_eq!(waiting[0].checks, Checks::Passing);
        assert!(waiting[1].bot && waiting[1].draft);
        assert_eq!(mine[0].number, 9);
    }

    #[test]
    fn logged_out_fails() {
        let err = parse_both("gitlab.com", serde_json::json!({"currentUser": null})).unwrap_err();
        assert_eq!(err.to_string(), "not logged in to GitLab on gitlab.com");
    }

    #[test]
    fn reads_projects() {
        let json = r#"[{"path_with_namespace":"g/sub/app","description":" ","visibility":"public","last_activity_at":"2026-12-01T10:00:00Z","web_url":"https://gitlab.com/g/sub/app"},
            {"path_with_namespace":"me/fork","description":"Mine","visibility":"private","forked_from_project":{"id":1},"last_activity_at":null,"web_url":"u"}]"#;
        let repos = parse_repos("gitlab.com", json).unwrap();
        assert_eq!(
            (repos[0].repo.as_str(), repos[0].private, repos[0].fork),
            ("g/sub/app", false, false)
        );
        assert_eq!(repos[0].description, None);
        assert_eq!((repos[1].private, repos[1].fork), (true, true));
    }

    #[test]
    fn project_paths() {
        assert_eq!(check_repo("g/sub/app").unwrap(), "app");
        assert!(check_repo("app").is_err());
        assert!(check_repo("g/../app").is_err());
        assert!(check_repo("-g/app").is_err());
    }
}
