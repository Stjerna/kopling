//! Places in the repo, as writers give them: `src/a.rs`, `src/a.rs:12`
//! or `src/a.rs:12-20`.

use std::path::{Component, Path};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// Lines from `start` to `end`, both included, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lines {
    pub start: u32,
    pub end: u32,
}

impl Lines {
    /// `12` or `12-20`. `None` if it isn't one.
    pub fn parse(text: &str) -> Option<Self> {
        let (start, end) = text.split_once('-').unwrap_or((text, text));
        let (start, end) = (start.parse().ok()?, end.parse().ok()?);
        (0 < start && start <= end).then_some(Self { start, end })
    }
}

/// A path with optional lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: String,
    pub lines: Option<Lines>,
}

impl Location {
    /// `path`, `path:12` or `path:12-20`. A `:` not followed by lines
    /// stays part of the path.
    pub fn parse(text: &str) -> Self {
        if let Some((path, lines)) = text.rsplit_once(':')
            && let Some(lines) = Lines::parse(lines)
        {
            return Self {
                path: path.to_string(),
                lines: Some(lines),
            };
        }
        Self {
            path: text.to_string(),
            lines: None,
        }
    }
}

/// `path` relative to the repo root, with `/` between parts. A full
/// path inside the repo is made relative. Fails for paths outside it.
pub fn clean_path(repo: &Path, path: &str) -> Result<String> {
    let given = Path::new(path.trim());
    let relative = if given.is_absolute() {
        match given.strip_prefix(repo) {
            Ok(rest) => rest,
            Err(_) => bail!("{path} is outside the repo {}", repo.display()),
        }
    } else {
        given
    };
    let mut parts = Vec::new();
    for part in relative.components() {
        match part {
            Component::Normal(p) => parts.push(p.to_string_lossy()),
            Component::CurDir => {}
            _ => bail!("{path} must be a path inside the repo, like src/main.rs"),
        }
    }
    if parts.is_empty() {
        bail!("a file path is missing");
    }
    Ok(parts.join("/"))
}
