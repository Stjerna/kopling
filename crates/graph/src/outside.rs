//! Files the diff didn't touch, read to link changed code across repos:
//! contracts it calls or serves, and controllers it calls.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use git2::{Repository, TreeWalkMode, TreeWalkResult};
use kopling_git::{NewSide, Sides};

/// Folders that hold dependencies or build output, not a project's own code.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "vendor",
    "dist",
    "build",
    "target",
    "out",
    ".git",
];

/// What a file's contents are known by: a git blob, or a file on disk as it
/// was when last read. Results are cached by it, so a large repo stays
/// quick after the first load.
#[derive(PartialEq, Eq, Hash)]
pub(crate) enum CacheKey {
    Blob(git2::Oid),
    Disk(PathBuf, u64, Option<SystemTime>),
}

/// Files in the repo as the range leaves it, except the files in
/// `changed` and dependency folders, whose names `wanted` picks.
pub(crate) fn files(
    repo: &Repository,
    sides: &Sides,
    changed: &HashSet<&Path>,
    wanted: impl Fn(&str) -> bool,
) -> Vec<(PathBuf, CacheKey)> {
    let tree = match sides.new {
        NewSide::Tree(id) => repo.find_tree(id).ok(),
        // Files on disk, listed from HEAD: new files are in the diff anyway.
        NewSide::WorkingTree => repo.head().ok().and_then(|h| h.peel_to_tree().ok()),
    };
    let Some(tree) = tree else { return Vec::new() };
    let mut found: Vec<(PathBuf, git2::Oid)> = Vec::new();
    let _ = tree.walk(TreeWalkMode::PreOrder, |dir, entry| {
        let name = entry.name().unwrap_or("");
        if entry.kind() == Some(git2::ObjectType::Tree) {
            return if SKIP_DIRS.contains(&name) {
                TreeWalkResult::Skip
            } else {
                TreeWalkResult::Ok
            };
        }
        let path = Path::new(dir).join(name);
        if wanted(name) && !changed.contains(path.as_path()) {
            found.push((path, entry.id()));
        }
        TreeWalkResult::Ok
    });
    let root = repo.workdir().map(Path::to_path_buf);
    found
        .into_iter()
        .filter_map(|(path, id)| {
            let key = match (sides.new, &root) {
                (NewSide::WorkingTree, Some(root)) => {
                    let full = root.join(&path);
                    let meta = std::fs::metadata(&full).ok()?;
                    CacheKey::Disk(full, meta.len(), meta.modified().ok())
                }
                _ => CacheKey::Blob(id),
            };
            Some((path, key))
        })
        .collect()
}

/// The contents a key stands for.
pub(crate) fn read(repo: &Repository, key: &CacheKey) -> Option<Vec<u8>> {
    match key {
        CacheKey::Disk(path, ..) => std::fs::read(path).ok(),
        CacheKey::Blob(id) => Some(repo.find_blob(*id).ok()?.content().to_vec()),
    }
}
