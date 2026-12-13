//! Where the desktop app's macOS bundle, `Kopling.app`, lives:
//! `~/Applications`, where Spotlight, Launchpad and Finder find it.
//!
//! Releases up to 0.28.0 put it next to `kopling`, in `~/.local/bin`.
//! Spotlight skips that folder, as it is hidden. [`find`] moves a bundle
//! from there to `~/Applications`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const BUNDLE: &str = "Kopling.app";

const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// `~/Applications`, the user's own apps folder.
pub fn applications() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join("Applications"))
}

/// The installed bundle: the one in `apps`, else one an older release
/// left in `old_dir`, moved to `apps` first. If it can't move, the old
/// one. A bundle left in `old_dir` beside one in `apps` goes.
pub fn find(apps: &Path, old_dir: &Path) -> Option<PathBuf> {
    let path = apps.join(BUNDLE);
    let old = old_dir.join(BUNDLE);
    if path.is_dir() {
        if old.is_dir() {
            let _ = fs::remove_dir_all(&old);
        }
        return Some(path);
    }
    if !old.is_dir() {
        return None;
    }
    match move_bundle(&old, &path) {
        Ok(()) => {
            register(&path);
            Some(path)
        }
        Err(_) => Some(old),
    }
}

/// Moves a bundle an older release left next to the running `kopling` to
/// `~/Applications`. On macOS, each time kopling starts.
pub fn move_old() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let exe = std::env::current_exe().and_then(fs::canonicalize);
    if let (Ok(exe), Some(apps)) = (exe, applications())
        && let Some(dir) = exe.parent()
    {
        find(&apps, dir);
    }
}

fn move_bundle(old: &Path, path: &Path) -> io::Result<()> {
    if let Some(apps) = path.parent() {
        fs::create_dir_all(apps)?;
    }
    fs::rename(old, path)
}

/// Tells macOS about the bundle at `path`, so it can ask once whether
/// kopling may send notifications. Best effort, and only on macOS.
pub fn register(path: &Path) {
    if cfg!(target_os = "macos") {
        let _ = Command::new(LSREGISTER)
            .arg("-f")
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::find;

    fn bundle_in(dir: &std::path::Path, mark: &str) {
        let bin = dir.join("Kopling.app/Contents/MacOS");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("mark"), mark).unwrap();
    }

    #[test]
    fn finds_the_bundle_in_applications() {
        let home = tempfile::tempdir().unwrap();
        let apps = home.path().join("Applications");
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(find(&apps, &bin), None);
        bundle_in(&apps, "new");
        assert_eq!(find(&apps, &bin), Some(apps.join("Kopling.app")));
    }

    #[test]
    fn moves_an_old_bundle_to_applications() {
        let home = tempfile::tempdir().unwrap();
        let apps = home.path().join("Applications");
        let bin = home.path().join(".local/bin");
        bundle_in(&bin, "old");
        // ~/Applications doesn't exist yet: it gets made.
        assert_eq!(find(&apps, &bin), Some(apps.join("Kopling.app")));
        let mark = apps.join("Kopling.app/Contents/MacOS/mark");
        assert_eq!(std::fs::read(mark).unwrap(), b"old");
        assert!(!bin.join("Kopling.app").exists());
    }

    #[test]
    fn drops_an_old_bundle_beside_a_new_one() {
        let home = tempfile::tempdir().unwrap();
        let apps = home.path().join("Applications");
        let bin = home.path().join(".local/bin");
        bundle_in(&bin, "old");
        bundle_in(&apps, "new");
        assert_eq!(find(&apps, &bin), Some(apps.join("Kopling.app")));
        let mark = apps.join("Kopling.app/Contents/MacOS/mark");
        assert_eq!(std::fs::read(mark).unwrap(), b"new");
        assert!(!bin.join("Kopling.app").exists());
    }
}
