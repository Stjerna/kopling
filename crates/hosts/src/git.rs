//! The git side of a change request, the same on every host: where the
//! main remote is, downloading the change request's commits, and
//! whether new ones were pushed.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use git2::Repository;
use kopling_git::actions::{NETWORK_TIMEOUT, git};
use kopling_git::remote::main_remote;
use kopling_git::{DiffRange, repo_root};

/// The main remote's site: its server and the repo's path on it.
pub struct Site {
    pub root: PathBuf,
    /// Like `github.com`.
    pub host: String,
    /// Like `owner/repo`, or `group/subgroup/project` on GitLab.
    pub path: String,
}

impl Site {
    pub fn of(repo: &Repository) -> Result<Site> {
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
        Ok(Site {
            root,
            host: host.to_string(),
            path: path.to_string(),
        })
    }
}

/// Downloads `remote_ref` (like `refs/pull/7/head`) from the main remote
/// into `local_ref`, with branch `base`, and returns the range with its
/// changes: from where it split off `base` to its last commit. `name`
/// says which change request it is in errors, like `#7`.
pub fn download(
    repo: &Repository,
    remote_ref: &str,
    local_ref: &str,
    base: &str,
    name: &str,
) -> Result<DiffRange> {
    let root = repo_root(repo)?;
    let Some(remote) = main_remote(repo)? else {
        bail!("this repo has no remotes");
    };
    if base.starts_with('-') || !git2::Reference::is_valid_name(&format!("refs/heads/{base}")) {
        bail!("not a branch name: {base}");
    }
    let base_ref = format!("refs/remotes/{}/{base}", remote.name);
    git(
        &root,
        &[
            "fetch",
            "--no-tags",
            &remote.name,
            &format!("+{remote_ref}:{local_ref}"),
            &format!("+refs/heads/{base}:{base_ref}"),
        ],
        NETWORK_TIMEOUT,
    )?;
    let repo = Repository::open(&root)?;
    let head = repo.refname_to_id(local_ref)?;
    let fork = repo
        .merge_base(repo.refname_to_id(&base_ref)?, head)
        .with_context(|| format!("{name} and {base} share no history"))?;
    let short = repo.find_object(fork, None)?.short_id()?;
    Ok(DiffRange::Refs {
        from: short.as_str().unwrap_or_default().to_string(),
        to: local_ref.to_string(),
    })
}

/// True when `remote_ref` on the main remote is not at the commit
/// downloaded to `local_ref`. Asks the remote, without downloading.
pub fn moved(repo: &Repository, remote_ref: &str, local_ref: &str, name: &str) -> Result<bool> {
    let root = repo_root(repo)?;
    let Some(remote) = main_remote(repo)? else {
        bail!("this repo has no remotes");
    };
    let out = git(
        &root,
        &["ls-remote", &remote.name, remote_ref],
        NETWORK_TIMEOUT,
    )?;
    let Some(newest) = out.split_whitespace().next() else {
        return Ok(false);
    };
    Ok(newest != downloaded_head(repo, local_ref, name)?)
}

/// The commit `local_ref` is at: where the change request was when it
/// was downloaded.
pub fn downloaded_head(repo: &Repository, local_ref: &str, name: &str) -> Result<String> {
    let id = repo
        .refname_to_id(local_ref)
        .with_context(|| format!("{name} is not downloaded. Open it from the list first."))?;
    Ok(id.to_string())
}
