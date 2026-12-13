//! The files the viewer marked as reviewed, by repo. Every tab of the
//! desktop app reads and writes them here, so a tick in one shows in the
//! others. Kept in the state folder.
//!
//! A mark is the page's short hash of the file's diff, so a file that
//! changes again counts as unreviewed. The server only keeps it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};

/// A repo's marks: each path inside it, and the hash of its diff then.
pub type Marks = BTreeMap<String, String>;

/// Every repo's marks, by repo root.
type All = BTreeMap<PathBuf, Marks>;

/// Two changes at once would lose one.
static WRITING: Mutex<()> = Mutex::new(());

fn file() -> Option<PathBuf> {
    Some(kopling_dirs::state_dir()?.join("reviewed.json"))
}

fn read_all(file: &Path) -> All {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The marks in the repo at `root`.
pub fn read(root: &Path) -> Marks {
    file()
        .map(|f| read_all(&f).remove(root).unwrap_or_default())
        .unwrap_or_default()
}

/// Sets each mark in `set`, or takes it off when it is `None`. Others
/// stay. Answers with the repo's marks now.
pub fn change(root: &Path, set: BTreeMap<String, Option<String>>) -> Result<Marks> {
    let file = file().context("could not find a state folder")?;
    let _held = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read_all(&file);
    let marks = all.entry(root.to_path_buf()).or_default();
    apply(marks, set);
    let now = marks.clone();
    if now.is_empty() {
        all.remove(root);
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&file, serde_json::to_vec_pretty(&all)?)
        .with_context(|| format!("could not save {}", file.display()))?;
    Ok(now)
}

fn apply(marks: &mut Marks, set: BTreeMap<String, Option<String>>) {
    for (path, mark) in set {
        match mark {
            Some(mark) => marks.insert(path, mark),
            None => marks.remove(&path),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_sets_and_takes_off_only_what_it_names() {
        let mut marks = Marks::from([("a.ts".into(), "1".into()), ("b.ts".into(), "2".into())]);
        apply(
            &mut marks,
            BTreeMap::from([("a.ts".into(), None), ("c.ts".into(), Some("3".into()))]),
        );
        assert_eq!(
            marks,
            Marks::from([("b.ts".into(), "2".into()), ("c.ts".into(), "3".into())])
        );
    }
}
