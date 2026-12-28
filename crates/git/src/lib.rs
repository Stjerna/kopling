//! Reads git diffs for a chosen range and turns them into plain data.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use git2::{Delta, Diff, DiffFindOptions, DiffOptions, Oid, Patch, Repository, Tree};
use serde::{Deserialize, Serialize};

pub mod actions;
pub mod blame;
pub mod comments;
pub mod remote;
pub mod worktree;

/// Which changes to look at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffRange {
    /// Working tree and index compared to HEAD, including untracked files.
    Uncommitted,
    /// The last `n` commits on HEAD, bundled together.
    LastCommits { n: usize },
    /// Everything on HEAD since it split off from `base`.
    Branch { base: String },
    /// Any two refs or commits.
    Refs { from: String, to: String },
}

impl DiffRange {
    pub fn label(&self) -> String {
        match self {
            Self::Uncommitted => "uncommitted changes".into(),
            Self::LastCommits { n: 1 } => "last commit".into(),
            Self::LastCommits { n } => format!("last {n} commits"),
            Self::Branch { base } => format!("HEAD vs {base}"),
            Self::Refs { from, to } => format!("{from}..{to}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
}

/// A block of changed lines with some context around it. Line numbers start at 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: LineKind,
    /// Line number in the old file. `None` for added lines.
    pub old_no: Option<u32>,
    /// Line number in the new file. `None` for removed lines.
    pub new_no: Option<u32>,
    /// The line's text, without the line ending.
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileChange {
    pub status: ChangeStatus,
    /// Path before the change. `None` for added files.
    pub old_path: Option<PathBuf>,
    /// Path after the change. `None` for deleted files.
    pub new_path: Option<PathBuf>,
    pub binary: bool,
    /// Its lines changed, but only in their whitespace, and the diff was
    /// asked to leave that out: it has no hunks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whitespace_only: bool,
    pub additions: usize,
    pub deletions: usize,
    pub hunks: Vec<Hunk>,
}

impl FileChange {
    /// The path to show the user: the new path, or the old one if deleted.
    pub fn path(&self) -> &Path {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .expect("a change always has at least one path")
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChangeSet {
    pub repo_root: PathBuf,
    pub range: DiffRange,
    pub files: Vec<FileChange>,
}

/// Finds the git repository that contains `path`.
pub fn open_repo(path: &Path) -> Result<Repository> {
    Repository::discover(path).with_context(|| format!("no git repository at {}", path.display()))
}

/// The working directory of the repo. Fails for bare repos.
pub fn repo_root(repo: &Repository) -> Result<PathBuf> {
    match repo.workdir() {
        Some(dir) => Ok(dir.to_path_buf()),
        None => bail!("bare repositories are not supported"),
    }
}

/// Local branch names, sorted.
pub fn local_branches(repo: &Repository) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for branch in repo.branches(Some(git2::BranchType::Local))? {
        if let Some(name) = branch?.0.name()? {
            names.push(name.to_string());
        }
    }
    names.sort();
    Ok(names)
}

/// The name of the checked-out branch, or `None` for a detached HEAD.
pub fn head_branch(repo: &Repository) -> Option<String> {
    let head = repo.head().ok()?;
    head.is_branch()
        .then(|| String::from_utf8_lossy(head.shorthand_bytes()).into_owned())
}

/// True when the working tree or index differ from HEAD, untracked files included.
pub fn is_dirty(repo: &Repository) -> Result<bool> {
    let root = repo_root(repo)?;
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    Ok(repo
        .statuses(Some(&mut opts))?
        .iter()
        .any(|entry| !is_nested_repo(&root, entry.path_bytes())))
}

/// True for an untracked folder that holds its own repo, like a worktree
/// kept inside the main checkout. Git lists it as one entry ending in `/`.
fn is_nested_repo(root: &Path, path: &[u8]) -> bool {
    path.ends_with(b"/")
        && std::str::from_utf8(path).is_ok_and(|p| root.join(p).join(".git").exists())
}

/// A cheap summary of the repo's state, for noticing changes. Equal
/// fingerprints mean nothing a diff could show has changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fingerprint {
    /// HEAD's commit id. `None` before the first commit.
    pub head: Option<String>,
    /// Changes when any branch or tag moves.
    pub refs: String,
    /// Changes when an uncommitted file is edited, added, removed or staged.
    pub worktree: String,
}

/// Reads the repo's [`Fingerprint`]. Costs about as much as `git status`.
pub fn fingerprint(repo: &Repository) -> Result<Fingerprint> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut refs = DefaultHasher::new();
    for reference in repo.references()? {
        let reference = reference?;
        reference.name_bytes().hash(&mut refs);
        reference.target().hash(&mut refs);
    }

    // Status alone misses a second edit to an already modified file, so
    // add each file's size and modified time.
    let root = repo_root(repo)?;
    let mut worktree = DefaultHasher::new();
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(true);
    for entry in repo.statuses(Some(&mut opts))?.iter() {
        if is_nested_repo(&root, entry.path_bytes()) {
            continue;
        }
        entry.path_bytes().hash(&mut worktree);
        entry.status().bits().hash(&mut worktree);
        if let Ok(path) = std::str::from_utf8(entry.path_bytes())
            && let Ok(meta) = std::fs::metadata(root.join(path))
        {
            meta.len().hash(&mut worktree);
            meta.modified().ok().hash(&mut worktree);
        }
    }

    Ok(Fingerprint {
        head: head_commit_id(repo)?.map(|id| id.to_string()),
        refs: format!("{:016x}", refs.finish()),
        worktree: format!("{:016x}", worktree.finish()),
    })
}

/// A commit on HEAD's first-parent line.
#[derive(Debug, Clone, Serialize)]
pub struct CommitInfo {
    pub id: String,
    pub short: String,
    pub summary: String,
    pub author: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
    /// False for the first commit in the repository.
    pub has_parent: bool,
}

/// The most commits [`range_commits`] lists, so a huge range stays quick.
pub const MAX_RANGE_COMMITS: usize = 200;

/// The commits a range bundles, oldest first, along first parents. Empty
/// for uncommitted changes. Each one is a step in [`step_sides`].
pub fn range_commits(repo: &Repository, range: &DiffRange) -> Result<Vec<CommitInfo>> {
    let tip = match range {
        DiffRange::Uncommitted => return Ok(Vec::new()),
        DiffRange::Refs { to, .. } => resolve_commit(repo, to)?,
        DiffRange::LastCommits { .. } | DiffRange::Branch { .. } => {
            let Some(head) = head_commit_id(repo)? else {
                return Ok(Vec::new());
            };
            head
        }
    };
    let stop = resolve(repo, range)?.old;
    // Walk first parents back from the tip until the commit whose tree is
    // the range's start.
    let mut commits = Vec::new();
    let mut commit = Some(repo.find_commit(tip)?);
    while let Some(c) = commit.take() {
        if Some(c.tree_id()) == stop || commits.len() == MAX_RANGE_COMMITS {
            break;
        }
        commits.push(commit_info(&c));
        commit = c.parent(0).ok();
    }
    commits.reverse();
    Ok(commits)
}

/// The sides for one step through a range: from the range's start to the
/// end of commit `id`. With `alone`, only commit `id`'s own changes: from
/// its first parent (or an empty tree) to its end.
pub fn step_sides(repo: &Repository, range: &DiffRange, id: &str, alone: bool) -> Result<Sides> {
    let commit = repo
        .find_commit(Oid::from_str(id)?)
        .with_context(|| format!("unknown commit: {id}"))?;
    let old = if alone {
        commit.parent(0).ok().map(|p| p.tree_id())
    } else {
        resolve(repo, range)?.old
    };
    Ok(Sides {
        old,
        new: NewSide::Tree(commit.tree_id()),
    })
}

fn commit_info(c: &git2::Commit) -> CommitInfo {
    let id = c.id().to_string();
    CommitInfo {
        short: id[..7].to_string(),
        id,
        summary: String::from_utf8_lossy(c.summary_bytes().unwrap_or_default()).into_owned(),
        author: String::from_utf8_lossy(c.author().name_bytes()).into_owned(),
        time: c.time().seconds(),
        has_parent: c.parent_count() > 0,
    }
}

/// Up to `limit` commits walking first parents back from HEAD, newest
/// first. Commit `i` in the list is the oldest one in `LastCommits { n: i + 1 }`.
pub fn recent_commits(repo: &Repository, limit: usize) -> Result<Vec<CommitInfo>> {
    let Some(head) = head_commit_id(repo)? else {
        return Ok(Vec::new());
    };
    let mut commits = Vec::new();
    let mut commit = Some(repo.find_commit(head)?);
    while let Some(c) = commit.take() {
        if commits.len() == limit {
            break;
        }
        commits.push(commit_info(&c));
        commit = c.parent(0).ok();
    }
    Ok(commits)
}

/// A commit in the [`history`] graph.
#[derive(Debug, Clone, Serialize)]
pub struct GraphCommit {
    #[serde(flatten)]
    pub info: CommitInfo,
    /// Full ids, first parent first. Merges have more than one.
    pub parents: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Branch,
    Remote,
    Tag,
}

/// A branch or tag, drawn as a label on the commit it points at.
#[derive(Debug, Clone, Serialize)]
pub struct RefLabel {
    /// Short name, like `main`, `origin/main` or `v1.0`.
    pub name: String,
    pub kind: RefKind,
    /// The commit it points at.
    pub target: String,
    /// For branches: where it split from the default base, if it did.
    /// `None` for the base itself and for branches fully merged into it.
    pub fork: Option<String>,
    /// For branches: everything on it is in the default base already, so
    /// it holds no work of its own. Never the base itself, or a remote's
    /// copy of it.
    pub merged: bool,
    /// For local branches: how many commits it has that the default base
    /// doesn't.
    pub ahead: Option<u32>,
    /// For local branches: how many commits the default base has that
    /// it doesn't.
    pub behind: Option<u32>,
    /// When the commit it points at was made, in seconds since the epoch.
    pub time: i64,
    /// For local branches: the remote branch it tracks, like
    /// `origin/main`, if that is loaded too.
    pub upstream: Option<String>,
}

/// Commits across branches, for drawing a branch graph.
#[derive(Debug, Clone, Serialize)]
pub struct History {
    /// Newest first, parents always after their children.
    pub commits: Vec<GraphCommit>,
    pub refs: Vec<RefLabel>,
    /// HEAD's commit. `None` before the first commit.
    pub head: Option<String>,
    /// True when older commits were left out because of the limit.
    pub more: bool,
}

/// Up to `limit` commits reachable from HEAD and the local branches, and
/// from remote branches too if `remotes` is set.
pub fn history(repo: &Repository, limit: usize, remotes: bool) -> Result<History> {
    walk_history(repo, limit, remotes, &[])
}

/// The commits of [`history`] that match `query`, in the same order, up
/// to `limit` of them. Every word of the query must match: see
/// [`commit_matches`]. `refs` keeps all labels, so matches show theirs.
pub fn search_history(
    repo: &Repository,
    query: &str,
    limit: usize,
    remotes: bool,
) -> Result<History> {
    let words = query_words(query);
    if words.is_empty() {
        return history(repo, limit, remotes);
    }
    walk_history(repo, limit, remotes, &words)
}

/// A search's words, lower case.
pub fn query_words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// What a search looks at in one commit.
pub struct Searched<'a> {
    pub message: &'a str,
    pub author: &'a str,
    pub email: &'a str,
    /// The full hash.
    pub id: &'a str,
    /// The branches and tags on it.
    pub refs: &'a [&'a str],
}

/// Whether every word (lower case, from [`query_words`]) is in the
/// message, the author's name or email, a branch or tag name, or starts
/// the hash. Case doesn't count.
pub fn commit_matches(words: &[String], c: &Searched) -> bool {
    let text = format!("{}\n{}\n{}", c.message, c.author, c.email).to_lowercase();
    let refs: Vec<String> = c.refs.iter().map(|r| r.to_lowercase()).collect();
    words.iter().all(|w| {
        text.contains(w.as_str())
            || c.id.starts_with(w.as_str())
            || refs.iter().any(|r| r.contains(w.as_str()))
    })
}

/// [`history`], keeping only the commits that match `words` when there
/// are any.
fn walk_history(
    repo: &Repository,
    limit: usize,
    remotes: bool,
    words: &[String],
) -> Result<History> {
    let head = head_commit_id(repo)?;
    let base_name = default_base(repo);
    let base = base_name
        .as_deref()
        .and_then(|b| resolve_commit(repo, b).ok());

    let mut refs = Vec::new();
    for reference in repo.references()? {
        let reference = reference?;
        let kind = if reference.is_branch() {
            RefKind::Branch
        } else if reference.is_remote() {
            RefKind::Remote
        } else if reference.is_tag() {
            RefKind::Tag
        } else {
            continue;
        };
        // `origin/HEAD` only repeats another remote branch.
        if kind == RefKind::Remote && (!remotes || reference.symbolic_target_bytes().is_some()) {
            continue;
        }
        let Ok(commit) = reference.peel_to_commit() else {
            continue;
        };
        let target = commit.id();
        let name = String::from_utf8_lossy(reference.shorthand_bytes()).into_owned();
        let split = match (kind, base) {
            (RefKind::Branch | RefKind::Remote, Some(base)) => repo.merge_base(base, target).ok(),
            _ => None,
        };
        let fork = split.filter(|fork| *fork != target);
        let merged = split == Some(target) && !is_base_name(&name, kind, base_name.as_deref());
        let (ahead, behind) = match (kind, base) {
            (RefKind::Branch, Some(base)) => repo
                .graph_ahead_behind(target, base)
                .ok()
                .map(|(ahead, behind)| (ahead as u32, behind as u32))
                .unzip(),
            _ => (None, None),
        };
        let upstream = (kind == RefKind::Branch)
            .then(|| git2::Branch::wrap(reference).upstream().ok())
            .flatten()
            .and_then(|up| up.name().ok().flatten().map(String::from));
        refs.push(RefLabel {
            name,
            kind,
            target: target.to_string(),
            fork: fork.map(|f| f.to_string()),
            merged,
            ahead,
            behind,
            time: commit.time().seconds(),
            upstream,
        });
    }
    // Only upstreams that are drawn too.
    let remote_names: HashSet<String> = refs
        .iter()
        .filter(|r| r.kind == RefKind::Remote)
        .map(|r| r.name.clone())
        .collect();
    for r in &mut refs {
        if r.upstream
            .as_ref()
            .is_some_and(|u| !remote_names.contains(u))
        {
            r.upstream = None;
        }
    }
    refs.sort_by(|a, b| (a.kind as u8, &a.name).cmp(&(b.kind as u8, &b.name)));

    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)?;
    if let Some(head) = head {
        walk.push(head)?;
    }
    for label in refs.iter().filter(|r| r.kind != RefKind::Tag) {
        walk.push(Oid::from_str(&label.target)?)?;
    }
    let mut names: HashMap<&str, Vec<&str>> = HashMap::new();
    for r in &refs {
        names.entry(r.target.as_str()).or_default().push(&r.name);
    }
    let mut commits = Vec::new();
    let mut more = false;
    for id in walk {
        let c = repo.find_commit(id?)?;
        if !words.is_empty() {
            let id = c.id().to_string();
            let author = c.author();
            let searched = Searched {
                message: &String::from_utf8_lossy(c.message_bytes()),
                author: &String::from_utf8_lossy(author.name_bytes()),
                email: &String::from_utf8_lossy(author.email_bytes()),
                id: &id,
                refs: names.get(id.as_str()).map_or(&[], Vec::as_slice),
            };
            if !commit_matches(words, &searched) {
                continue;
            }
        }
        if commits.len() == limit {
            more = true;
            break;
        }
        commits.push(GraphCommit {
            info: commit_info(&c),
            parents: c.parent_ids().map(|p| p.to_string()).collect(),
        });
    }
    Ok(History {
        commits,
        refs,
        head: head.map(|h| h.to_string()),
        more,
    })
}

/// The range most likely wanted: uncommitted changes if there are any,
/// else the current branch's work since it left the base branch, else
/// the last commit.
pub fn suggested_range(repo: &Repository) -> Result<DiffRange> {
    if is_dirty(repo)? {
        return Ok(DiffRange::Uncommitted);
    }
    if let (Some(base), Some(head)) = (default_base(repo), head_commit_id(repo)?)
        && let Ok(base_id) = resolve_commit(repo, &base)
        && let Ok(fork) = repo.merge_base(base_id, head)
        && fork != head
    {
        return Ok(DiffRange::Branch { base });
    }
    Ok(DiffRange::LastCommits { n: 1 })
}

/// A sensible base branch to compare against, if one exists.
/// Whether a branch is the default base, or a remote's copy of it: like
/// `main` and `origin/main` when the base is `main`.
fn is_base_name(name: &str, kind: RefKind, base: Option<&str>) -> bool {
    let Some(base) = base else {
        return false;
    };
    // The base is `main`, `master`, or one of those on `origin`.
    let base_branch = base.rsplit('/').next().unwrap_or(base);
    match kind {
        RefKind::Branch => name == base,
        RefKind::Remote => name.split_once('/').map(|(_, b)| b) == Some(base_branch),
        RefKind::Tag => false,
    }
}

pub fn default_base(repo: &Repository) -> Option<String> {
    ["main", "master", "origin/main", "origin/master"]
        .into_iter()
        .find(|name| repo.revparse_single(name).is_ok())
        .map(String::from)
}

/// The two snapshots a range compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sides {
    /// Tree before the change. `None` means an empty tree.
    pub old: Option<Oid>,
    pub new: NewSide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewSide {
    /// Files as they are on disk right now.
    WorkingTree,
    Tree(Oid),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// Works out which two snapshots `range` compares.
pub fn resolve(repo: &Repository, range: &DiffRange) -> Result<Sides> {
    let tree_of = |commit: Oid| -> Result<Oid> { Ok(repo.find_commit(commit)?.tree_id()) };
    Ok(match range {
        DiffRange::Uncommitted => Sides {
            old: head_commit_id(repo)?.map(tree_of).transpose()?,
            new: NewSide::WorkingTree,
        },
        DiffRange::LastCommits { n } => {
            if *n == 0 {
                bail!("number of commits must be at least 1");
            }
            let Some(head) = head_commit_id(repo)? else {
                bail!("the repository has no commits yet");
            };
            Sides {
                old: nth_first_parent(repo, head, *n)?.map(tree_of).transpose()?,
                new: NewSide::Tree(tree_of(head)?),
            }
        }
        DiffRange::Branch { base } => {
            let Some(head) = head_commit_id(repo)? else {
                bail!("the repository has no commits yet");
            };
            let base_id = resolve_commit(repo, base)?;
            let fork = repo
                .merge_base(base_id, head)
                .with_context(|| format!("HEAD and {base} share no history"))?;
            Sides {
                old: Some(tree_of(fork)?),
                new: NewSide::Tree(tree_of(head)?),
            }
        }
        DiffRange::Refs { from, to } => Sides {
            old: Some(resolve_tree(repo, from)?.id()),
            new: NewSide::Tree(resolve_tree(repo, to)?.id()),
        },
    })
}

/// Builds the list of changed files and hunks for `range`.
pub fn changes(repo: &Repository, range: &DiffRange) -> Result<ChangeSet> {
    changes_between(repo, range, &resolve(repo, range)?)
}

/// Like [`changes`], for sides that were already resolved.
pub fn changes_between(repo: &Repository, range: &DiffRange, sides: &Sides) -> Result<ChangeSet> {
    changes_with(repo, range, sides, false)
}

/// Like [`changes_between`]. With `ignore_whitespace`, lines that differ
/// only in whitespace count as the same, as with `git diff -w`. A file
/// with no other change stays, marked `whitespace_only`.
pub fn changes_with(
    repo: &Repository,
    range: &DiffRange,
    sides: &Sides,
    ignore_whitespace: bool,
) -> Result<ChangeSet> {
    let mut opts = DiffOptions::new();
    opts.context_lines(3).ignore_whitespace(ignore_whitespace);

    let old_tree = sides.old.map(|id| repo.find_tree(id)).transpose()?;
    let mut diff = match sides.new {
        NewSide::WorkingTree => {
            opts.include_untracked(true)
                .recurse_untracked_dirs(true)
                .show_untracked_content(true);
            repo.diff_tree_to_workdir_with_index(old_tree.as_ref(), Some(&mut opts))?
        }
        NewSide::Tree(id) => {
            let new_tree = repo.find_tree(id)?;
            repo.diff_tree_to_tree(old_tree.as_ref(), Some(&new_tree), Some(&mut opts))?
        }
    };

    diff.find_similar(Some(
        DiffFindOptions::new().renames(true).for_untracked(true),
    ))?;

    let root = repo_root(repo)?;
    Ok(ChangeSet {
        files: file_changes(&diff, &root, ignore_whitespace)?,
        repo_root: root,
        range: range.clone(),
    })
}

/// Reads a file's contents on one side of the range.
/// Returns `None` if the file does not exist there.
pub fn read_file(
    repo: &Repository,
    sides: &Sides,
    side: Side,
    path: &Path,
) -> Result<Option<Vec<u8>>> {
    let tree = match (side, sides.new) {
        (Side::New, NewSide::WorkingTree) => {
            return match std::fs::read(repo_root(repo)?.join(path)) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.into()),
            };
        }
        (Side::New, NewSide::Tree(id)) => id,
        (Side::Old, _) => match sides.old {
            Some(id) => id,
            None => return Ok(None),
        },
    };
    let tree = repo.find_tree(tree)?;
    let entry = match tree.get_path(path) {
        Ok(entry) => entry,
        Err(e) if e.code() == git2::ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    match entry.to_object(repo)?.into_blob() {
        Ok(blob) => Ok(Some(blob.content().to_vec())),
        // A submodule or folder, not a file.
        Err(_) => Ok(None),
    }
}

fn file_changes(diff: &Diff, root: &Path, ignore_whitespace: bool) -> Result<Vec<FileChange>> {
    let mut files = Vec::new();
    for idx in 0..diff.deltas().len() {
        let delta = diff.get_delta(idx).expect("index is in range");
        // Its files belong to the other repo, and the folder can't be read
        // as a file.
        if delta.status() == Delta::Untracked
            && is_nested_repo(root, delta.new_file().path_bytes().unwrap_or_default())
        {
            continue;
        }
        let status = match delta.status() {
            Delta::Added | Delta::Untracked => ChangeStatus::Added,
            Delta::Modified => ChangeStatus::Modified,
            Delta::Deleted => ChangeStatus::Deleted,
            Delta::Renamed => ChangeStatus::Renamed,
            Delta::Copied => ChangeStatus::Copied,
            Delta::Typechange => ChangeStatus::TypeChanged,
            Delta::Unmodified | Delta::Ignored | Delta::Unreadable | Delta::Conflicted => continue,
        };

        let mut change = FileChange {
            status,
            old_path: (status != ChangeStatus::Added)
                .then(|| delta.old_file().path().map(Path::to_path_buf))
                .flatten(),
            new_path: (status != ChangeStatus::Deleted)
                .then(|| delta.new_file().path().map(Path::to_path_buf))
                .flatten(),
            binary: false,
            whitespace_only: false,
            additions: 0,
            deletions: 0,
            hunks: Vec::new(),
        };

        // Building the patch loads the file contents, which also sets the binary flag.
        let patch = Patch::from_diff(diff, idx)?;
        change.binary = diff.get_delta(idx).is_some_and(|d| d.flags().is_binary());
        if let Some(patch) = patch.filter(|_| !change.binary) {
            let (_, additions, deletions) = patch.line_stats()?;
            change.additions = additions;
            change.deletions = deletions;
            for h in 0..patch.num_hunks() {
                let (hunk, line_count) = patch.hunk(h)?;
                let mut lines = Vec::with_capacity(line_count);
                for l in 0..line_count {
                    let line = patch.line_in_hunk(h, l)?;
                    let kind = match line.origin() {
                        ' ' => LineKind::Context,
                        '+' => LineKind::Added,
                        '-' => LineKind::Removed,
                        // "\ No newline at end of file" markers and the like.
                        _ => continue,
                    };
                    let text = String::from_utf8_lossy(line.content());
                    lines.push(DiffLine {
                        kind,
                        old_no: line.old_lineno(),
                        new_no: line.new_lineno(),
                        content: text.trim_end_matches(['\n', '\r']).to_string(),
                    });
                }
                change.hunks.push(Hunk {
                    old_start: hunk.old_start(),
                    old_lines: hunk.old_lines(),
                    new_start: hunk.new_start(),
                    new_lines: hunk.new_lines(),
                    lines,
                });
            }
        }
        // With the same mode on both sides, its lines are what changed.
        change.whitespace_only = ignore_whitespace
            && status == ChangeStatus::Modified
            && !change.binary
            && change.hunks.is_empty()
            && delta.old_file().mode() == delta.new_file().mode();
        files.push(change);
    }
    Ok(files)
}

/// HEAD's commit id, or `None` when the branch has no commits yet.
pub fn head_id(repo: &Repository) -> Result<Option<String>> {
    Ok(head_commit_id(repo)?.map(|id| id.to_string()))
}

/// HEAD's commit, or `None` when the branch has no commits yet.
pub(crate) fn head_commit_id(repo: &Repository) -> Result<Option<Oid>> {
    match repo.head() {
        Ok(head) => Ok(Some(head.peel_to_commit()?.id())),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Walks `n` first parents back from `start`. `None` means the walk ran
/// past the first commit, so the diff should start from an empty tree.
fn nth_first_parent(repo: &Repository, start: Oid, n: usize) -> Result<Option<Oid>> {
    let mut commit = repo.find_commit(start)?;
    for _ in 0..n {
        match commit.parent(0) {
            Ok(parent) => commit = parent,
            Err(_) => return Ok(None),
        }
    }
    Ok(Some(commit.id()))
}

pub(crate) fn resolve_commit(repo: &Repository, spec: &str) -> Result<Oid> {
    let obj = repo
        .revparse_single(spec)
        .with_context(|| format!("unknown ref or commit: {spec}"))?;
    Ok(obj.peel_to_commit()?.id())
}

fn resolve_tree<'r>(repo: &'r Repository, spec: &str) -> Result<Tree<'r>> {
    let obj = repo
        .revparse_single(spec)
        .with_context(|| format!("unknown ref or commit: {spec}"))?;
    Ok(obj.peel_to_tree()?)
}
