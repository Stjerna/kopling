//! The summary's flags as a checklist: which ones this viewer ticked
//! off. Ticks belong to one summary: a new summary starts with none
//! ticked. The app keeps them in a file of its own in the state folder.
//! No GPUI.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::data::Flag;

/// The file the ticks are kept in.
pub fn file() -> Option<PathBuf> {
    Some(kopling_dirs::state_dir()?.join("desktop-checked.json"))
}

/// A summary's name in the list: its repo and when it was written.
pub fn summary_key(repo: &str, created_at: &str) -> String {
    format!("{repo}:{created_at}")
}

/// A flag's name in the list, the same for the same flag: its path in
/// its repo, its line and why. `key` is its repo's key on a canvas of
/// several, which the app put in front of its path.
pub fn flag_key(f: &Flag, key: &str) -> String {
    let path = match key {
        "" => f.path.as_str(),
        key => f
            .path
            .strip_prefix(key)
            .and_then(|p| p.strip_prefix('/'))
            .unwrap_or(&f.path),
    };
    let line = f.line.map(|l| l.to_string()).unwrap_or_default();
    format!("{path}:{line}:{}", f.reason)
}

/// Every summary's ticks, by [`summary_key`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Checklist {
    ticked: HashMap<String, HashSet<String>>,
}

impl Checklist {
    /// Reads the ticks from `path`. A missing or broken file has none.
    pub fn read(path: &Path) -> Checklist {
        let ticked: HashMap<String, Vec<String>> = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Checklist {
            ticked: ticked
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().collect()))
                .collect(),
        }
    }

    /// The ticks as the file keeps them: sorted, so it reads the same
    /// each time.
    pub fn to_json(&self) -> String {
        let sorted: std::collections::BTreeMap<&String, Vec<&String>> = self
            .ticked
            .iter()
            .map(|(k, v)| {
                let mut v: Vec<&String> = v.iter().collect();
                v.sort();
                (k, v)
            })
            .collect();
        serde_json::to_string_pretty(&sorted).unwrap_or_default()
    }

    /// Whether flag `flag` (a [`flag_key`]) of summary `summary` is
    /// ticked.
    pub fn has(&self, summary: &str, flag: &str) -> bool {
        self.ticked.get(summary).is_some_and(|s| s.contains(flag))
    }

    /// Ticks a flag, or takes the tick off.
    pub fn set(&mut self, summary: &str, flag: &str, on: bool) {
        if on {
            self.ticked
                .entry(summary.to_string())
                .or_default()
                .insert(flag.to_string());
        } else if let Some(set) = self.ticked.get_mut(summary) {
            set.remove(flag);
            if set.is_empty() {
                self.ticked.remove(summary);
            }
        }
    }

    /// Forgets the ticks of a summary that was removed.
    pub fn forget(&mut self, summary: &str) {
        self.ticked.remove(summary);
    }

    /// How many of `flags` are ticked: the heading's "2 of 5 checked".
    pub fn count(&self, summary: &str, flags: &[&Flag], key: &str) -> usize {
        flags
            .iter()
            .filter(|f| self.has(summary, &flag_key(f, key)))
            .count()
    }
}

/// "2 of 5 checked".
pub fn checked_label(checked: usize, all: usize) -> String {
    format!("{checked} of {all} checked")
}

/// The note on a flag's box.
pub fn box_title(done: bool) -> &'static str {
    if done {
        "Checked. Click to untick"
    } else {
        "Tick when you checked it"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::summary::data::Level;

    fn flag(path: &str, line: Option<u32>, reason: &str) -> Flag {
        Flag {
            path: path.into(),
            line,
            reason: reason.into(),
            level: Level::Look,
        }
    }

    #[test]
    fn a_flag_is_named_by_its_path_line_and_reason() {
        assert_eq!(flag_key(&flag("a.rs", Some(3), "New."), ""), "a.rs:3:New.");
        assert_eq!(flag_key(&flag("a.rs", None, "New."), ""), "a.rs::New.");
        // The repo's key in front, on a canvas of several, is left out.
        assert_eq!(flag_key(&flag("api/a.rs", None, "x"), "api"), "a.rs::x");
    }

    #[test]
    fn ticks_belong_to_one_summary() {
        let mut list = Checklist::default();
        let one = summary_key("/r", "2026-11-13T10:00:00Z");
        let two = summary_key("/r", "2026-11-13T11:00:00Z");
        list.set(&one, "a.rs::x", true);
        assert!(list.has(&one, "a.rs::x"));
        assert!(!list.has(&two, "a.rs::x"));
        list.set(&one, "a.rs::x", false);
        assert!(!list.has(&one, "a.rs::x"));
        assert_eq!(list, Checklist::default());
    }

    #[test]
    fn counts_the_ticked_flags() {
        let mut list = Checklist::default();
        let s = summary_key("/r", "t");
        let (a, b) = (flag("a.rs", None, "x"), flag("b.rs", Some(2), "y"));
        list.set(&s, &flag_key(&b, ""), true);
        assert_eq!(list.count(&s, &[&a, &b], ""), 1);
        assert_eq!(checked_label(1, 2), "1 of 2 checked");
    }

    #[test]
    fn forgets_a_removed_summary() {
        let mut list = Checklist::default();
        list.set("s", "f", true);
        list.forget("s");
        assert!(!list.has("s", "f"));
    }

    #[test]
    fn keeps_the_ticks_in_a_file() {
        let dir = std::env::temp_dir().join(format!("kopling-checked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("checked.json");
        assert_eq!(Checklist::read(&path), Checklist::default());
        let mut list = Checklist::default();
        list.set("s", "f", true);
        std::fs::write(&path, list.to_json()).unwrap();
        assert_eq!(Checklist::read(&path), list);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Checklist::read(&path), Checklist::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
