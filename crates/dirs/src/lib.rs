//! The folders kopling keeps its files in, per platform. Each ends in
//! `kopling`.

use std::path::{Path, PathBuf};

/// Settings, themes and prompts. `~/.config` on
/// macOS too, like most command-line tools.
pub fn config_dir() -> Option<PathBuf> {
    xdg_dir("XDG_CONFIG_HOME", ".config")
}

/// What lives in [`config_dir`].
const CONFIG: [&str; 3] = ["settings.json", "themes", "prompts"];

/// Moves the config from `~/Library/Application Support/kopling`, where
/// kopling kept it on macOS before, to [`config_dir`].
pub fn move_old_config() {
    if !library() {
        return;
    }
    if let (Some(home), Some(new)) = (std::env::home_dir(), config_dir()) {
        move_config(&home.join("Library/Application Support/kopling"), &new);
    }
}

/// Moves each config file in `old` to `new`, unless `new` has its own.
fn move_config(old: &Path, new: &Path) {
    for name in CONFIG {
        let (from, to) = (old.join(name), new.join(name));
        if from.exists() && !to.exists() && std::fs::create_dir_all(new).is_ok() {
            let _ = std::fs::rename(from, to);
        }
    }
}

/// Whether state and data go in `~/Library/Application Support`: on
/// macOS, unless `KOPLING_XDG` is set. A test setup sets it, to keep its
/// own server and state in the XDG folders it names, apart from yours.
fn library() -> bool {
    uses_library(
        cfg!(target_os = "macos"),
        std::env::var_os("KOPLING_XDG").as_deref(),
    )
}

fn uses_library(mac: bool, xdg: Option<&std::ffi::OsStr>) -> bool {
    mac && xdg.is_none_or(|v| v.is_empty())
}

/// What the app remembers between runs: recent repos, the last version
/// seen, and where the background server is.
pub fn state_dir() -> Option<PathBuf> {
    if library() {
        let home = std::env::home_dir()?;
        return Some(home.join("Library/Application Support/kopling"));
    }
    xdg_dir("XDG_STATE_HOME", ".local/state")
}

/// Files that are fine to lose, like the time of the last update check.
pub fn cache_dir() -> Option<PathBuf> {
    xdg_dir("XDG_CACHE_HOME", ".cache")
}

/// Things the app downloads to keep, like language servers.
pub fn data_dir() -> Option<PathBuf> {
    if library() {
        let home = std::env::home_dir()?;
        Some(home.join("Library/Application Support/kopling"))
    } else {
        xdg_dir("XDG_DATA_HOME", ".local/share")
    }
}

/// Where pull and merge requests are checked out, each in a worktree of
/// its own. The code in it is someone else's.
pub fn pr_worktrees_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("pr-worktrees"))
}

/// The tutorial's demo repos. Rebuilt each time the tour starts, so
/// nothing here is the user's own.
pub fn tutorial_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("tutorial"))
}

/// Where Neovim's Mason puts the programs it installs. Mason uses the XDG
/// folders on macOS too.
pub fn mason_bin_dir() -> Option<PathBuf> {
    let data = match std::env::var_os("XDG_DATA_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(".local/share"),
    }
    .join("nvim");
    Some(data.join("mason/bin"))
}

fn xdg_dir(var: &str, fallback: &str) -> Option<PathBuf> {
    let base = match std::env::var_os(var) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(fallback),
    };
    Some(base.join("kopling"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_keeps_to_its_library_unless_kopling_xdg_is_set() {
        use std::ffi::OsStr;
        assert!(uses_library(true, None));
        assert!(uses_library(true, Some(OsStr::new(""))));
        assert!(!uses_library(true, Some(OsStr::new("1"))));
        assert!(!uses_library(false, None));
    }

    #[test]
    fn old_config_moves_but_never_over_a_new_one() {
        let dir = std::env::temp_dir().join(format!("kopling-dirs-{}", std::process::id()));
        let (old, new) = (dir.join("old"), dir.join("new"));
        std::fs::create_dir_all(old.join("themes")).unwrap();
        std::fs::write(old.join("themes/mine.json"), "{}").unwrap();
        std::fs::write(old.join("settings.json"), "old").unwrap();
        std::fs::write(old.join("recent.json"), "[]").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("settings.json"), "new").unwrap();

        move_config(&old, &new);

        assert!(new.join("themes/mine.json").is_file());
        assert_eq!(
            std::fs::read_to_string(new.join("settings.json")).unwrap(),
            "new"
        );
        // State stays where it was.
        assert!(old.join("recent.json").is_file());
        assert!(!new.join("recent.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
