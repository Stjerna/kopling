//! The repo's worktrees: the main checkout and every folder made with
//! `git worktree add`. Each one opens like any other repo.

use std::path::{Path, PathBuf};

use anyhow::Result;
use git2::Repository;
use serde::Serialize;

use crate::actions::{LOCAL_TIMEOUT, git};
use crate::{head_branch, head_commit_id, is_dirty, repo_root};

/// One checkout of the repo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Worktree {
    pub path: PathBuf,
    /// The checked-out branch. `None` for a detached HEAD.
    pub branch: Option<String>,
    /// The short id of the checked-out commit. `None` before the first commit.
    pub head: Option<String>,
    /// When the checked-out commit was made, in seconds since the Unix epoch.
    pub time: Option<i64>,
    /// True when it has uncommitted changes.
    pub dirty: bool,
    /// True when its folder is gone. `git worktree prune` forgets it.
    pub missing: bool,
    /// True for the checkout `repo` was opened from.
    pub current: bool,
}

/// Every worktree of the repo, the main checkout first. Bare repos have no
/// files to show, so they are left out.
pub fn worktrees(repo: &Repository) -> Result<Vec<Worktree>> {
    let root = repo_root(repo)?;
    let out = git(&root, &["worktree", "list", "--porcelain"], LOCAL_TIMEOUT)?;
    let here = canonical(&root);
    Ok(parse(&out)
        .into_iter()
        .filter(|entry| !entry.bare)
        .map(|entry| {
            let current = canonical(&entry.path) == here;
            match Repository::open(&entry.path) {
                Ok(wt) if !entry.prunable => read(&wt, entry.path, current),
                _ => Worktree {
                    path: entry.path,
                    branch: entry.branch,
                    head: None,
                    time: None,
                    dirty: false,
                    missing: true,
                    current,
                },
            }
        })
        .collect())
}

fn read(repo: &Repository, path: PathBuf, current: bool) -> Worktree {
    let commit = head_commit_id(repo)
        .ok()
        .flatten()
        .and_then(|id| repo.find_commit(id).ok());
    Worktree {
        path,
        branch: head_branch(repo),
        head: commit.as_ref().map(|c| c.id().to_string()[..7].to_string()),
        time: commit.as_ref().map(|c| c.time().seconds()),
        dirty: is_dirty(repo).unwrap_or(false),
        missing: false,
        current,
    }
}

/// Paths compare after following links, so `/tmp` and `/private/tmp` match.
fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[derive(Debug, Default)]
struct Entry {
    path: PathBuf,
    branch: Option<String>,
    bare: bool,
    prunable: bool,
}

/// Reads `git worktree list --porcelain`: a block of lines per worktree,
/// with a blank line between blocks.
fn parse(out: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut entry: Option<Entry> = None;
    for line in out.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "worktree" => {
                entries.extend(entry.take());
                entry = Some(Entry {
                    path: PathBuf::from(value),
                    ..Default::default()
                });
            }
            "branch" => {
                if let Some(e) = entry.as_mut() {
                    e.branch = Some(
                        value
                            .strip_prefix("refs/heads/")
                            .unwrap_or(value)
                            .to_string(),
                    );
                }
            }
            "bare" => entry.iter_mut().for_each(|e| e.bare = true),
            "prunable" => entry.iter_mut().for_each(|e| e.prunable = true),
            _ => {}
        }
    }
    entries.extend(entry);
    entries
}
