//! The canvases opened most recently, for the start page's Recent list:
//! each one the repos it showed, one or several. The app keeps them in a
//! file of its own in the state folder. No GPUI.
//!
//! Before the app kept any, the list starts from the recent repos the
//! server keeps, each a canvas of its own.

use std::path::{Path, PathBuf};

use super::rows::norm;

/// The file the list is kept in.
pub fn file() -> Option<PathBuf> {
    Some(kopling_dirs::state_dir()?.join("desktop-recent-canvases.json"))
}

/// The list in `path`, newest first. `None` when there is no file yet.
pub fn read(path: &Path) -> Option<Vec<Vec<String>>> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(serde_json::from_str(&text).unwrap_or_default())
}

/// Whether two canvases show the same repos, in any order.
pub fn same(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| norm(p) == norm(q)))
}

/// `list` with `repos` on top, and nowhere else. Nothing is dropped.
pub fn put_first(mut list: Vec<Vec<String>>, repos: &[String]) -> Vec<Vec<String>> {
    let repos: Vec<String> = repos.iter().map(|p| norm(p).to_string()).collect();
    list.retain(|c| !same(c, &repos));
    list.insert(0, repos);
    list
}

/// `list` without `repos`.
pub fn without(mut list: Vec<Vec<String>>, repos: &[String]) -> Vec<Vec<String>> {
    list.retain(|c| !same(c, repos));
    list
}

/// Whether a canvas is the tutorial's: its demo repos aren't the user's.
fn tutorial(repos: &[String]) -> bool {
    let Some(dir) = kopling_dirs::tutorial_dir() else {
        return false;
    };
    repos.iter().any(|p| Path::new(p).starts_with(&dir))
}

/// Puts a canvas on `repos` at the top of the list in the state folder.
/// `seed` is what the list starts from when there is no file yet.
/// Failing to save is fine: the list is a convenience.
pub fn remember(repos: &[String], seed: impl FnOnce() -> Vec<String>) {
    if repos.is_empty() || tutorial(repos) {
        return;
    }
    let Some(path) = file() else { return };
    let list = read(&path).unwrap_or_else(|| seed().into_iter().map(|p| vec![p]).collect());
    write(&path, &put_first(list, repos));
}

/// Takes the canvas on `repos` off the list in the state folder.
pub fn forget(repos: &[String]) -> anyhow::Result<()> {
    let Some(path) = file() else { return Ok(()) };
    let list = read(&path).unwrap_or_default();
    std::fs::write(&path, serde_json::to_vec_pretty(&without(list, repos))?)?;
    Ok(())
}

fn write(path: &Path, list: &[Vec<String>]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(list)
        && let Err(e) = std::fs::write(path, json)
    {
        kopling_log::warn!(
            "couldn't save the recent canvases to {}: {e}",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn the_newest_goes_first_once_in_any_order() {
        let list = vec![v(&["/r/a"]), v(&["/r/a", "/r/b"]), v(&["/r/c"])];
        let list = put_first(list, &v(&["/r/b/", "/r/a"]));
        assert_eq!(list.len(), 3);
        assert_eq!(list[0], v(&["/r/b", "/r/a"]));
        assert_eq!(list[1], v(&["/r/a"]));
        // One repo alone is another canvas than it with others.
        let list = put_first(list, &v(&["/r/a"]));
        assert_eq!(list[0], v(&["/r/a"]));
        assert_eq!(list.len(), 3);
    }

    #[test]
    fn forgetting_takes_only_that_canvas() {
        let list = vec![v(&["/r/a"]), v(&["/r/a", "/r/b"])];
        assert_eq!(without(list, &v(&["/r/b", "/r/a"])), vec![v(&["/r/a"])]);
    }

    #[test]
    fn no_file_reads_as_none() {
        assert!(read(Path::new("/no/such/file.json")).is_none());
    }
}
