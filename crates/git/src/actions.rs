//! Changes the repo: fetch, pull, push, commit and discard. These run the
//! `git` command, so they use the user's own config, remotes and
//! credentials, just like a terminal would.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use git2::{Repository, Status};
use serde::Serialize;

use crate::{head_branch, head_commit_id, repo_root};

/// How long a network action may take before it is stopped.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a local action may take. Commit hooks can be slow.
pub const LOCAL_TIMEOUT: Duration = Duration::from_secs(60);
/// The most a discard keeps in memory for [`Backup::restore`].
pub const MAX_BACKUP_BYTES: u64 = 64 * 1024 * 1024;

/// The current branch and how it compares to the branch it tracks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SyncState {
    /// Like `origin/main`. `None` when the branch tracks nothing.
    pub upstream: Option<String>,
    /// Commits here that the upstream does not have.
    pub ahead: usize,
    /// Commits on the upstream that are not here.
    pub behind: usize,
    /// True when the repo has at least one remote.
    pub has_remote: bool,
}

/// Reads [`SyncState`] from what was last fetched. Does not touch the network.
pub fn sync_state(repo: &Repository) -> Result<SyncState> {
    let has_remote = !repo.remotes()?.is_empty();
    let Some(name) = head_branch(repo) else {
        return Ok(SyncState {
            has_remote,
            ..Default::default()
        });
    };
    let Ok(upstream) = repo
        .find_branch(&name, git2::BranchType::Local)
        .and_then(|b| b.upstream())
    else {
        return Ok(SyncState {
            has_remote,
            ..Default::default()
        });
    };
    let upstream_name = upstream.name()?.map(String::from);
    let (ahead, behind) = match (head_commit_id(repo)?, upstream.get().target()) {
        (Some(local), Some(remote)) => repo.graph_ahead_behind(local, remote)?,
        _ => (0, 0),
    };
    Ok(SyncState {
        upstream: upstream_name,
        ahead,
        behind,
        has_remote,
    })
}

/// What an action did, in words for the user.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub message: String,
}

/// Downloads new commits from all remotes. Leaves the working tree alone.
pub fn fetch(repo: &Repository) -> Result<Outcome> {
    let root = repo_root(repo)?;
    if repo.remotes()?.is_empty() {
        bail!("this repo has no remotes to fetch from");
    }
    git(&root, &["fetch", "--all", "--prune"], NETWORK_TIMEOUT)?;
    let repo = Repository::open(&root)?;
    let state = sync_state(&repo)?;
    let message = match (&state.upstream, state.behind) {
        (Some(up), 0) => format!("Fetched. Up to date with {up}."),
        (Some(up), n) => format!("Fetched. {up} has {n} new {}.", commits(n)),
        (None, _) => "Fetched.".into(),
    };
    Ok(Outcome { message })
}

/// Fetches and fast-forwards the current branch. Never merges or rebases:
/// if the branches have split, it stops and says so.
pub fn pull(repo: &Repository) -> Result<Outcome> {
    let root = repo_root(repo)?;
    let state = sync_state(repo)?;
    let Some(upstream) = state.upstream else {
        bail!("this branch does not track a remote branch, so there is nothing to pull");
    };
    let before = head_commit_id(repo)?;
    if let Err(e) = git(&root, &["pull", "--ff-only"], NETWORK_TIMEOUT) {
        let text = format!("{e:#}");
        if text.contains("Not possible to fast-forward") || text.contains("diverg") {
            bail!(
                "this branch and {upstream} have both moved on. Pull only fast-forwards, \
                 so merge or rebase in a terminal."
            );
        }
        return Err(e);
    }
    let repo = Repository::open(&root)?;
    let after = head_commit_id(&repo)?;
    let message = match (before, after) {
        (Some(b), Some(a)) if a != b => {
            let (n, _) = repo.graph_ahead_behind(a, b)?;
            format!("Pulled {n} {} from {upstream}.", commits(n))
        }
        (None, Some(_)) => format!("Pulled from {upstream}."),
        _ => format!("Already up to date with {upstream}."),
    };
    Ok(Outcome { message })
}

/// Pushes the current branch. A branch that tracks nothing yet is pushed
/// to the repo's only remote, or `origin`, and starts tracking it there.
pub fn push(repo: &Repository) -> Result<Outcome> {
    let root = repo_root(repo)?;
    let Some(branch) = head_branch(repo) else {
        bail!("HEAD is not on a branch, so there is nothing to push");
    };
    if head_commit_id(repo)?.is_none() {
        bail!("this branch has no commits yet");
    }
    let state = sync_state(repo)?;
    if let Some(upstream) = state.upstream {
        if state.ahead == 0 {
            return Ok(Outcome {
                message: format!("Nothing to push. {upstream} already has every commit."),
            });
        }
        git(&root, &["push"], NETWORK_TIMEOUT).map_err(explain_rejected)?;
        return Ok(Outcome {
            message: format!(
                "Pushed {} {} to {upstream}.",
                state.ahead,
                commits(state.ahead)
            ),
        });
    }
    let remotes: Vec<String> = repo
        .remotes()?
        .iter()
        .flatten()
        .flatten()
        .map(String::from)
        .collect();
    let remote = match remotes.as_slice() {
        [] => bail!("this repo has no remotes to push to"),
        [only] => only.clone(),
        _ if remotes.iter().any(|r| r == "origin") => "origin".into(),
        _ => bail!(
            "this branch tracks nothing, and there are several remotes. Push it once in a terminal."
        ),
    };
    git(
        &root,
        &["push", "--set-upstream", &remote, &branch],
        NETWORK_TIMEOUT,
    )
    .map_err(explain_rejected)?;
    Ok(Outcome {
        message: format!("Pushed {branch} to {remote}. It now tracks {remote}/{branch}."),
    })
}

fn explain_rejected(e: anyhow::Error) -> anyhow::Error {
    let text = format!("{e:#}");
    if text.contains("[rejected]")
        || text.contains("non-fast-forward")
        || text.contains("fetch first")
    {
        anyhow::anyhow!("the remote has commits this branch does not. Pull first, then push.")
    } else {
        e
    }
}

/// Commits `paths` as they are on disk, with `message`. Other staged
/// changes stay staged and out of the commit.
pub fn commit(repo: &Repository, paths: &[PathBuf], message: &str) -> Result<Outcome> {
    let root = repo_root(repo)?;
    if message.trim().is_empty() {
        bail!("write a commit message first");
    }
    let paths = changed_paths(repo, paths)?;
    if paths.is_empty() {
        bail!("none of these files have changes to commit");
    }
    // A path gone from both the disk and the index, like the old side of
    // a staged rename, has nothing to add, and `git add` would fail on it.
    // `commit --only` still takes it.
    let index = repo.index()?;
    let to_add: Vec<&str> = paths
        .iter()
        .filter(|p| root.join(p).symlink_metadata().is_ok() || index.get_path(p, 0).is_some())
        .map(|p| p.to_str().unwrap_or_default())
        .collect();
    if !to_add.is_empty() {
        let mut add = vec!["add", "--all", "--"];
        add.extend(to_add);
        git(&root, &add, LOCAL_TIMEOUT)?;
    }
    let mut args = vec!["commit", "--quiet", "--message", message, "--only", "--"];
    args.extend(paths.iter().map(|p| p.to_str().unwrap_or_default()));
    git(&root, &args, LOCAL_TIMEOUT)?;
    let repo = Repository::open(&root)?;
    let short = head_commit_id(&repo)?
        .map(|id| id.to_string()[..7].to_string())
        .unwrap_or_default();
    let n = paths.len();
    Ok(Outcome {
        message: format!(
            "Committed {n} {} as {short}.",
            if n == 1 { "file" } else { "files" }
        ),
    })
}

/// Files as they were before a discard, to put them back.
#[derive(Debug, Default)]
pub struct Backup {
    root: PathBuf,
    /// `None` for a file that did not exist.
    files: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl Backup {
    /// Puts every file back as it was on disk. What was staged stays as
    /// the discard left it, so restored changes show up as unstaged.
    pub fn restore(&self) -> Result<Outcome> {
        for (path, bytes) in &self.files {
            let full = self.root.join(path);
            match bytes {
                Some(bytes) => {
                    if let Some(dir) = full.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    std::fs::write(&full, bytes)
                        .with_context(|| format!("could not write {}", path.display()))?;
                }
                None => match std::fs::remove_file(&full) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(e)
                            .with_context(|| format!("could not remove {}", path.display()));
                    }
                    _ => {}
                },
            }
        }
        let n = self.files.len();
        Ok(Outcome {
            message: format!("Put back {n} {}.", if n == 1 { "file" } else { "files" }),
        })
    }
}

/// Throws away the uncommitted changes to `paths`, staged or not: files
/// in HEAD go back to how they are there, and new files are deleted.
/// Returns a [`Backup`] to undo it, unless the files were too big to keep.
pub fn discard(repo: &Repository, paths: &[PathBuf]) -> Result<(Outcome, Option<Backup>)> {
    let root = repo_root(repo)?;
    let paths = changed_paths(repo, paths)?;
    if paths.is_empty() {
        bail!("none of these files have changes to discard");
    }

    let mut backup = Some(Backup {
        root: root.clone(),
        files: Vec::new(),
    });
    let mut size = 0;
    for path in &paths {
        let full = root.join(path);
        let bytes = match std::fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_file() => {
                size += meta.len();
                (size <= MAX_BACKUP_BYTES)
                    .then(|| std::fs::read(&full))
                    .transpose()?
            }
            _ => None,
        };
        if size > MAX_BACKUP_BYTES {
            backup = None;
        }
        if let Some(b) = &mut backup {
            b.files.push((path.clone(), bytes));
        }
    }

    let head = match repo.head() {
        Ok(head) => Some(head.peel_to_tree()?),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let (in_head, new): (Vec<_>, Vec<_>) = paths
        .iter()
        .partition(|p| head.as_ref().is_some_and(|t| t.get_path(p).is_ok()));
    let as_args = |list: &[&PathBuf]| -> Vec<String> {
        list.iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    };

    if !in_head.is_empty() {
        let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
        let names = as_args(&in_head);
        args.extend(names.iter().map(String::as_str));
        git(&root, &args, LOCAL_TIMEOUT)?;
    }
    if !new.is_empty() {
        let mut args = vec![
            "rm",
            "--cached",
            "--force",
            "--quiet",
            "--ignore-unmatch",
            "--",
        ];
        let names = as_args(&new);
        args.extend(names.iter().map(String::as_str));
        git(&root, &args, LOCAL_TIMEOUT)?;
        for path in &new {
            match std::fs::remove_file(root.join(path)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(e).with_context(|| format!("could not delete {}", path.display()));
                }
                _ => {}
            }
        }
    }

    let n = paths.len();
    let message = format!(
        "Discarded changes to {n} {}.",
        if n == 1 { "file" } else { "files" }
    );
    Ok((Outcome { message }, backup))
}

/// Of `paths`, the ones with uncommitted changes, ignored files left out.
/// Checks each is a plain path inside the repo, so nothing else is touched.
fn changed_paths(repo: &Repository, paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for path in paths {
        let plain = !path.as_os_str().is_empty()
            && path.components().all(|c| matches!(c, Component::Normal(_)));
        if !plain || path.to_str().is_none() {
            bail!("not a path inside the repo: {}", path.display());
        }
        let status = match repo.status_file(path) {
            Ok(status) => status,
            // A folder, or a path git does not know. Neither has changes.
            Err(_) => continue,
        };
        if status.is_empty() || status.contains(Status::IGNORED) {
            continue;
        }
        if !out.contains(path) {
            out.push(path.clone());
        }
    }
    Ok(out)
}

fn commits(n: usize) -> &'static str {
    if n == 1 { "commit" } else { "commits" }
}

/// Runs `git` in `root` and returns what it printed. Never asks for input:
/// a remote that needs a password the user has not saved fails instead.
/// Paths are taken as they are, not as patterns.
pub fn git(root: &Path, args: &[&str], timeout: Duration) -> Result<String> {
    let mut command = Command::new("git");
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1");
    run(command, root, args, timeout)
}

/// Runs `command` with `args` in `root` and returns what it printed. Never
/// asks for input.
pub fn run(command: Command, root: &Path, args: &[&str], timeout: Duration) -> Result<String> {
    run_with_input(command, root, args, None, timeout)
}

/// Like [`run`], but writes `input` to the command first, when given.
pub fn run_with_input(
    mut command: Command,
    root: &Path,
    args: &[&str],
    input: Option<&str>,
    timeout: Duration,
) -> Result<String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .args(args)
        .current_dir(root)
        .env("LC_ALL", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("could not run {name}. Is it installed?"))?;
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        let input = input.to_string();
        // On its own thread, so a large input can't stall while the pipes fill.
        // Dropping the pipe at the end tells the command the input is over.
        std::thread::spawn(move || {
            let _ = pipe.write_all(input.as_bytes());
        });
    }
    // Read both pipes while waiting, so a chatty git can't fill one and stall.
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            kopling_log::warn!(
                "{name} {} took longer than {}s and was stopped",
                args[0],
                timeout.as_secs()
            );
            bail!(
                "{name} {} took longer than {}s and was stopped",
                args[0],
                timeout.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    if !status.success() {
        let text = stderr.trim();
        let text = if text.is_empty() { stdout.trim() } else { text };
        // Only debug: callers often expect a command to fail, and log it
        // themselves when it matters.
        kopling_log::debug!("{name} {} failed: {text}", args[0]);
        bail!("{name} {} failed: {}", args[0], text);
    }
    Ok(stdout)
}
