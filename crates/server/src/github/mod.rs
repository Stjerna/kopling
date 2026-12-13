//! What the server keeps for GitHub: the login that is running, whether
//! the user was asked to connect, and which GitHub repos have a copy here.

use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Result, bail};
use kopling_github::login::Login;

pub(crate) mod clones;

#[derive(Default)]
pub(crate) struct GitHubState {
    /// The `gh auth login` the user started, while it runs.
    pub(crate) login: Mutex<Option<Login>>,
}

// Whether the user was asked to connect to GitHub. Kept in a file next to
// the recent repos, so the prompt shows once, not on every run.

fn asked_file() -> Option<PathBuf> {
    Some(kopling_dirs::state_dir()?.join("github-asked"))
}

pub fn asked() -> bool {
    asked_file().is_some_and(|f| f.exists())
}

pub fn mark_asked() -> Result<()> {
    let Some(file) = asked_file() else {
        bail!("could not find a folder to save state in");
    };
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, "")?;
    Ok(())
}
