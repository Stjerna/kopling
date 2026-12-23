//! A change request in a worktree of its own: for showing two pull
//! requests (or merge requests) of one repo on one canvas. A canvas shows
//! one range per repo, so the second one opens from its own folder, which
//! git shares with the repo.
//!
//! The folders live in kopling's data folder, like
//! `pr-worktrees/github.com/owner/app-pr-7`, so the canvas names it
//! `app-pr-7`. A merge request's is `app-mr-7`. GitLab's nested groups
//! make one folder, joined with `~`: `gitlab.com/group~sub/app-mr-7`. Opening one again checks out its newest commits. Ones not
//! opened for [`KEEP_FOR`] go the next time any is made. Settings lists
//! them with [`list`], and removes them with [`remove`].

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use git2::Repository;
use kopling_git::actions::{NETWORK_TIMEOUT, git};
use kopling_git::{DiffRange, repo_root};
use serde::Serialize;

use crate::HostKind;
use crate::git::Site;

/// How long a pull request's worktree stays without being opened.
pub const KEEP_FOR: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// A change request checked out in a worktree of its own.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PullWorktree {
    /// The worktree's folder: open this, not the repo.
    pub path: PathBuf,
    /// The range with its changes, as its host's `open` gave it.
    pub range: DiffRange,
}

/// Checks out change request `number` on `kind`, downloaded already with
/// `range`, in a worktree under `under`. One made before for it is used
/// again, on its newest commits. Before the folder gets commits it didn't
/// have, `before_new` gets its path: language servers there must stop, as
/// they would run code nobody has looked at.
pub fn checkout(
    repo: &Repository,
    kind: HostKind,
    number: u64,
    range: DiffRange,
    under: &Path,
    before_new: impl FnOnce(&Path),
) -> Result<PullWorktree> {
    let site = Site::of(repo)?;
    let dir = folder(under, &site.host, &site.path, kind, number)?;
    let root = repo_root(repo)?;
    let pr_ref = format!("{}/{number}", kind.refs());
    if dir.exists() {
        let wt =
            Repository::open(&dir).with_context(|| format!("{} is in the way", dir.display()))?;
        if !same_repo(&wt, repo) {
            bail!(
                "{} is a worktree of another copy of {}",
                dir.display(),
                site.path
            );
        }
        let wt_root = repo_root(&wt)?;
        let commit = |r: &Repository, name: &str| {
            let commit = r.revparse_single(name).and_then(|o| o.peel_to_commit());
            commit.map(|c| c.id()).ok()
        };
        if commit(&wt, "HEAD") != commit(repo, &pr_ref) {
            before_new(&wt_root);
        }
        git(
            &wt_root,
            &["checkout", "-q", "--detach", &pr_ref],
            NETWORK_TIMEOUT,
        )
        .with_context(|| format!("couldn't update {}", dir.display()))?;
    } else {
        // A folder deleted by hand leaves its worktree behind in git,
        // which would refuse the same path again.
        let _ = git(&root, &["worktree", "prune"], NETWORK_TIMEOUT);
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent)?;
        }
        // It may be open still from before it was removed.
        before_new(&dir);
        let path = dir.to_string_lossy();
        git(
            &root,
            &["worktree", "add", "-q", "--detach", &path, &pr_ref],
            NETWORK_TIMEOUT,
        )?;
    }
    touch(&dir);
    remove_old(under, &dir, KEEP_FOR);
    Ok(PullWorktree { path: dir, range })
}

/// The end of a worktree's folder name: `-pr-` or `-mr-`, then the number.
fn tag(kind: HostKind) -> &'static str {
    match kind {
        HostKind::GitHub => "-pr-",
        HostKind::GitLab => "-mr-",
    }
}

/// Where change request `number` of `path` on `host` goes under `under`.
/// Refuses names that would step out of it.
fn folder(under: &Path, host: &str, path: &str, kind: HostKind, number: u64) -> Result<PathBuf> {
    let Some((owner, name)) = path.rsplit_once('/') else {
        bail!("{path} names no repo");
    };
    let name = name.strip_suffix(".git").unwrap_or(name);
    let plain = |part: &str| {
        !part.is_empty() && !part.starts_with('.') && !part.contains(['/', '\\', ':', '~'])
    };
    if !plain(host) || !plain(name) || !owner.split('/').all(plain) {
        bail!("{host}/{path} can't name a folder");
    }
    Ok(under
        .join(host)
        .join(owner.replace('/', "~"))
        .join(format!("{name}{}{number}", tag(kind))))
}

/// Whether `a` and `b` are checkouts of one repo: they share its `.git`.
fn same_repo(a: &Repository, b: &Repository) -> bool {
    let common = |r: &Repository| {
        let dir = r.commondir();
        dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
    };
    common(a) == common(b)
}

/// Marks `dir` as opened now, so it isn't removed as old.
fn touch(dir: &Path) {
    if let Ok(f) = fs::File::open(dir) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Removes the worktrees under `under` not opened for `keep`, but not
/// `except`. A worktree with changes made in it stays.
fn remove_old(under: &Path, except: &Path, keep: Duration) {
    for dir in worktree_dirs(under) {
        if dir == except {
            continue;
        }
        let old = fs::metadata(&dir)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > keep);
        if !old {
            continue;
        }
        let path = dir.display();
        match remove_dir(under, &dir, false) {
            Ok(()) => kopling_log::info!("removed old worktree {path}"),
            Err(e) => kopling_log::info!("kept old worktree {path}: {e:#}"),
        }
    }
}

/// A change request's worktree under kopling's folder, for Settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listed {
    pub path: PathBuf,
    /// The code host it is from.
    pub kind: HostKind,
    /// Like `github.com`.
    pub host: String,
    /// Like `owner/app`.
    pub repo: String,
    pub number: u64,
    /// It has changes made in it, which removing it would lose.
    pub dirty: bool,
    /// When it was last opened, in seconds since the Unix epoch.
    pub opened: Option<i64>,
}

/// Every pull request's worktree under `under`, by host, repo and number.
pub fn list(under: &Path) -> Vec<Listed> {
    let mut all: Vec<Listed> = worktree_dirs(under)
        .into_iter()
        .filter_map(|dir| {
            let rel = dir.strip_prefix(under).ok()?;
            let mut parts = rel.iter().map(|p| p.to_string_lossy().to_string());
            let (host, owner, folder) = (parts.next()?, parts.next()?, parts.next()?);
            let (kind, (name, number)) = HostKind::ALL
                .into_iter()
                .find_map(|k| Some((k, folder.rsplit_once(tag(k))?)))?;
            let number = number.parse().ok()?;
            let dirty = Repository::open(&dir)
                .ok()
                .and_then(|wt| kopling_git::is_dirty(&wt).ok())
                .unwrap_or(false);
            let opened = fs::metadata(&dir)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64);
            Some(Listed {
                kind,
                repo: format!("{}/{name}", owner.replace('~', "/")),
                host,
                number,
                dirty,
                opened,
                path: dir,
            })
        })
        .collect();
    all.sort_by(|a, b| (&a.host, &a.repo, a.number).cmp(&(&b.host, &b.repo, b.number)));
    all
}

/// Removes the pull request's worktree at `path`, which must be one under
/// `under`. One with changes made in it stays, unless `force`.
pub fn remove(under: &Path, path: &Path, force: bool) -> Result<()> {
    if !worktree_dirs(under).iter().any(|d| d == path) {
        bail!(
            "{} is not a pull or merge request's worktree",
            path.display()
        );
    }
    remove_dir(under, path, force)
}

/// Removes the worktree at `dir` through its repo, so git forgets it too.
/// When its repo is gone, only the folder goes.
fn remove_dir(under: &Path, dir: &Path, force: bool) -> Result<()> {
    let Ok(wt) = Repository::open(dir) else {
        fs::remove_dir_all(dir)?;
        return Ok(());
    };
    if !force && kopling_git::is_dirty(&wt).unwrap_or(true) {
        bail!("{} has changes in it", dir.display());
    }
    let common = wt.commondir().to_string_lossy().to_string();
    let path = dir.to_string_lossy().to_string();
    let mut args = vec!["--git-dir", &common, "worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&path);
    git(under, &args, NETWORK_TIMEOUT)?;
    Ok(())
}

/// The folders three deep under `under`: host, owner, then each pull
/// request's.
fn worktree_dirs(under: &Path) -> Vec<PathBuf> {
    let subdirs = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect()
    };
    subdirs(under)
        .iter()
        .flat_map(|host| subdirs(host))
        .flat_map(|owner| subdirs(&owner))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_folder_after_the_repo_and_number() {
        let under = Path::new("/data/pr-worktrees");
        let gh = HostKind::GitHub;
        assert_eq!(
            folder(under, "github.com", "owner/app", gh, 7).unwrap(),
            Path::new("/data/pr-worktrees/github.com/owner/app-pr-7")
        );
        assert_eq!(
            folder(under, "github.com", "owner/app.git", gh, 7).unwrap(),
            Path::new("/data/pr-worktrees/github.com/owner/app-pr-7")
        );
        assert_eq!(
            folder(under, "gitlab.com", "group/sub/app", HostKind::GitLab, 7).unwrap(),
            Path::new("/data/pr-worktrees/gitlab.com/group~sub/app-mr-7")
        );
    }

    #[test]
    fn refuses_names_that_step_out() {
        let under = Path::new("/data/pr-worktrees");
        let gh = HostKind::GitHub;
        assert!(folder(under, "github.com", "../app", gh, 7).is_err());
        assert!(folder(under, "github.com", "owner/..", gh, 7).is_err());
        assert!(folder(under, "..", "owner/app", gh, 7).is_err());
        assert!(folder(under, "github.com", "owner/../b", gh, 7).is_err());
        assert!(folder(under, "github.com", "a~b/app", gh, 7).is_err());
        assert!(folder(under, "github.com", "noslash", gh, 7).is_err());
    }

    #[test]
    fn lists_both_kinds() {
        let under = tempfile::tempdir().unwrap();
        for dir in ["github.com/owner/app-pr-7", "gitlab.com/group~sub/app-mr-3"] {
            fs::create_dir_all(under.path().join(dir)).unwrap();
        }
        let got: Vec<_> = list(under.path())
            .into_iter()
            .map(|l| (l.kind, l.repo, l.number))
            .collect();
        assert_eq!(
            got,
            [
                (HostKind::GitHub, "owner/app".to_string(), 7),
                (HostKind::GitLab, "group/sub/app".to_string(), 3),
            ]
        );
    }
}
