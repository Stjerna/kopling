//! The "What's new" popup: changelog sections the user has not seen yet.
//!
//! The changelog is built into the binary. The last version the user saw
//! is kept in a file next to the recent repos. A fresh install sees
//! nothing: [`start`] just saves the version, since a changelog means
//! little before you've used the app.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Debug, PartialEq)]
pub struct Section {
    /// Like `v0.5.0`.
    pub version: String,
    /// Markdown, without the version heading.
    pub body: String,
}

/// Saves this version on a fresh install, so the next update is the
/// first to show. Call it when the server starts: opening a repo writes
/// the recent list, after which a fresh install looks like an old one.
pub fn start(state_dir: &Path) -> Result<()> {
    if seen_file(state_dir).exists() || state_dir.join("recent.json").exists() {
        return Ok(());
    }
    mark_seen(state_dir)
}

/// Sections newer than the last version seen, up to this one.
pub fn unseen(state_dir: &Path) -> Result<Vec<Section>> {
    let seen = match std::fs::read_to_string(seen_file(state_dir)) {
        Ok(text) => text.trim().to_string(),
        // No file after `start`: someone used a version from before this
        // popup. Show them what this one brings.
        Err(_) => String::new(),
    };
    let mut sections = sections(CHANGELOG, CURRENT);
    if seen.is_empty() {
        sections.truncate(1);
    } else {
        sections.retain(|s| newer(&s.version, &seen));
    }
    Ok(sections)
}

/// Every section up to this version, newest first.
pub fn all() -> Vec<Section> {
    sections(CHANGELOG, CURRENT)
}

/// Remembers that the user saw this version's changes.
pub fn mark_seen(state_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(seen_file(state_dir), CURRENT)?;
    Ok(())
}

fn seen_file(state_dir: &Path) -> PathBuf {
    state_dir.join("last-seen-version")
}

/// The `## vX.Y.Z` sections of `changelog`, newest first, leaving out any
/// newer than `current`.
fn sections(changelog: &str, current: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for line in changelog.lines() {
        if let Some(version) = line.strip_prefix("## ") {
            out.push(Section {
                version: version.trim().to_string(),
                body: String::new(),
            });
        } else if let Some(section) = out.last_mut() {
            section.body.push_str(line);
            section.body.push('\n');
        }
    }
    for section in &mut out {
        section.body = section.body.trim().to_string();
    }
    out.retain(|s| parse(&s.version).is_some() && !newer(&s.version, current));
    out
}

fn parse(v: &str) -> Option<Vec<u64>> {
    v.trim_start_matches('v')
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}

fn newer(a: &str, b: &str) -> bool {
    match (parse(a), parse(b)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "# Changelog\n\nIntro.\n\n## v0.3.0\n\n### Added\n\n- C\n\n## v0.2.0\n\n- B\n\n## v0.1.0\n\n- A\n";

    fn versions(list: &[Section]) -> Vec<&str> {
        list.iter().map(|s| s.version.as_str()).collect()
    }

    #[test]
    fn splits_sections_newest_first() {
        let list = sections(LOG, "0.3.0");
        assert_eq!(versions(&list), ["v0.3.0", "v0.2.0", "v0.1.0"]);
        assert_eq!(list[0].body, "### Added\n\n- C");
    }

    #[test]
    fn leaves_out_versions_newer_than_this_one() {
        assert_eq!(versions(&sections(LOG, "0.2.0")), ["v0.2.0", "v0.1.0"]);
    }

    #[test]
    fn compares_versions_by_number() {
        assert!(newer("v0.10.0", "0.9.0"));
        assert!(!newer("v0.5.0", "0.5.0"));
    }

    #[test]
    fn fresh_install_sees_nothing_then_saves_the_version() {
        let dir = std::env::temp_dir().join(format!("cr-whats-new-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        start(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(seen_file(&dir)).unwrap(), CURRENT);
        // Opening a repo writes the recent list before the page asks.
        std::fs::write(dir.join("recent.json"), "[]").unwrap();
        assert!(unseen(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn user_from_before_the_popup_sees_this_version() {
        let dir = std::env::temp_dir().join(format!("cr-whats-new-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("recent.json"), "[]").unwrap();
        start(&dir).unwrap();
        let list = unseen(&dir).unwrap();
        assert_eq!(versions(&list), [format!("v{CURRENT}").as_str()]);
        mark_seen(&dir).unwrap();
        assert!(unseen(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn update_shows_every_version_since_the_last_seen() {
        let dir = std::env::temp_dir().join(format!("cr-whats-new-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(seen_file(&dir), "0.0.1").unwrap();
        let list = unseen(&dir).unwrap();
        assert_eq!(list.len(), all().len());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
