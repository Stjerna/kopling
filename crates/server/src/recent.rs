//! The repos opened most recently, for the repo picker.

use std::path::{Path, PathBuf};

/// Repos the recent list shows by default. All of them are kept: the
/// desktop app lists them all.
pub const MAX: usize = 5;

fn recent_file() -> Option<PathBuf> {
    Some(kopling_dirs::state_dir()?.join("recent.json"))
}

pub fn read() -> Vec<PathBuf> {
    recent_file()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Puts `root` at the top of the recent list. Failing to save is fine:
/// the list is a convenience.
pub fn remember(root: &Path) {
    let Some(file) = recent_file() else { return };
    // The tutorial's demo repos aren't the user's.
    if kopling_dirs::tutorial_dir().is_some_and(|dir| root.starts_with(dir)) {
        return;
    }
    let list = put_first(read(), root);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(&list)
        && let Err(e) = std::fs::write(&file, json)
    {
        kopling_log::warn!("couldn't save the recent repos to {}: {e}", file.display());
    }
}

/// Takes `root` off the recent list.
pub fn forget(root: &Path) -> anyhow::Result<()> {
    let Some(file) = recent_file() else {
        return Ok(());
    };
    let mut list = read();
    list.retain(|p| p != root);
    std::fs::write(&file, serde_json::to_vec_pretty(&list)?)?;
    Ok(())
}

/// `list` with `root` at the top, and nowhere else. Nothing is dropped.
fn put_first(mut list: Vec<PathBuf>, root: &Path) -> Vec<PathBuf> {
    list.retain(|p| p != root);
    list.insert(0, root.to_path_buf());
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_goes_first_and_none_are_dropped() {
        let list: Vec<PathBuf> = (0..8).map(|i| PathBuf::from(format!("/r/{i}"))).collect();
        let list = put_first(list, Path::new("/r/5"));
        assert_eq!(list.len(), 8);
        assert_eq!(list[0], PathBuf::from("/r/5"));
        assert_eq!(list.iter().filter(|p| p.ends_with("5")).count(), 1);
        let list = put_first(list, Path::new("/r/new"));
        assert_eq!(list.len(), 9);
        assert_eq!(list[0], PathBuf::from("/r/new"));
    }
}
