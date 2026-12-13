//! `kopling logs`: where the background server and the desktop app keep
//! their logs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use anyhow::{Context, Result};

pub fn run(open: bool) -> Result<()> {
    let dir = kopling_log::dir().context("could not find a state folder")?;
    println!("Logs are in {}", dir.display());
    let files = logs(&dir);
    if files.is_empty() {
        println!("No logs yet.");
    }
    for file in files {
        println!("  {}", file.display());
    }
    if open {
        open_folder(&dir)?;
    }
    Ok(())
}

/// The `.log` and `.log.1` files in `dir`, newest first.
fn logs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.ends_with(".log") || name.ends_with(".log.1")
        })
        .map(|path| {
            let modified = path.metadata().and_then(|m| m.modified());
            (modified.unwrap_or(SystemTime::UNIX_EPOCH), path)
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    files.into_iter().map(|(_, path)| path).collect()
}

fn open_folder(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(opener)
        .arg(dir)
        .spawn()
        .with_context(|| format!("could not run {opener} to open {}", dir.display()))?;
    Ok(())
}
