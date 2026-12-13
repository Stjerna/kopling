//! Which threads to list. Every field left empty matches all of them.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use globset::{Glob, GlobMatcher};

use crate::{Thread, repo_key, time};

#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Read or unread threads only.
    pub read: Option<bool>,
    /// Resolved or open threads only.
    pub resolved: Option<bool>,
    /// In one of these repos.
    pub repos: Vec<PathBuf>,
    /// On a file matching this glob, like `src/**/*.rs`.
    pub path: Option<String>,
    /// Made on a range whose label holds this text, ignoring case.
    pub range: Option<String>,
    /// With a comment newer than this id.
    pub after: Option<u64>,
    /// With a comment written at or after this time.
    pub since: Option<SystemTime>,
    /// With one of these comments in it.
    pub ids: Vec<u64>,
    /// Not in a repo inside one of these folders, like the tutorial's.
    pub skip_under: Vec<PathBuf>,
}

impl Filter {
    /// Unread threads, as `kopling comments` lists them by default.
    pub fn unread() -> Self {
        Self {
            read: Some(false),
            ..Self::default()
        }
    }

    /// The filter, ready to test threads with. Fails on a bad glob.
    pub(crate) fn compile(&self) -> Result<Compiled> {
        let path = match &self.path {
            Some(glob) => Some(
                Glob::new(glob)
                    .with_context(|| format!("`{glob}` is not a file pattern"))?
                    .compile_matcher(),
            ),
            None => None,
        };
        Ok(Compiled {
            filter: self.clone(),
            repos: self.repos.iter().map(|r| repo_key(r)).collect(),
            skip_under: self.skip_under.iter().map(|d| repo_key(d)).collect(),
            path,
            range: self.range.as_ref().map(|r| r.to_lowercase()),
            since: self.since.map(time::format),
        })
    }
}

pub(crate) struct Compiled {
    filter: Filter,
    repos: Vec<PathBuf>,
    skip_under: Vec<PathBuf>,
    path: Option<GlobMatcher>,
    range: Option<String>,
    since: Option<String>,
}

impl Compiled {
    pub(crate) fn matches(&self, thread: &Thread) -> bool {
        let root = thread.root();
        let f = &self.filter;
        f.read.is_none_or(|read| root.read == read)
            && f.resolved.is_none_or(|resolved| root.resolved == resolved)
            && (self.repos.is_empty() || self.repos.iter().any(|r| r == &root.repo))
            && !self.skip_under.iter().any(|d| root.repo.starts_with(d))
            && self
                .path
                .as_ref()
                .is_none_or(|glob| glob.is_match(Path::new(&root.path)))
            && self
                .range
                .as_ref()
                .is_none_or(|r| root.range.to_lowercase().contains(r))
            && f.after
                .is_none_or(|after| thread.comments.iter().any(|c| c.id > after))
            && self.since.as_ref().is_none_or(|since| {
                thread
                    .comments
                    .iter()
                    .any(|c| c.created_at.as_str() >= since.as_str())
            })
            && (f.ids.is_empty() || thread.comments.iter().any(|c| f.ids.contains(&c.id)))
    }
}
