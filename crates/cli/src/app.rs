//! `kopling app`: starts the desktop app, `kopling-desktop`.
//!
//! A release puts the app next to `kopling`, so this runs the one in the
//! same folder. It runs on in the background, after `kopling` exits and
//! after the terminal closes.
//!
//! On macOS a release puts `Kopling.app` in `~/Applications`, and this
//! starts that, with `open`: macOS shows notifications only from an app
//! bundle. See [`crate::bundle`].

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};

const APP: &str = "kopling-desktop";

/// How long to watch the app after it starts, to tell when it stops
/// right away, like when a library is missing.
const WATCH: Duration = Duration::from_millis(500);

/// `kopling app`.
pub fn run(paths: &[PathBuf]) -> Result<()> {
    start(paths)?;
    println!("Started the kopling app.");
    Ok(())
}

/// Starts the app on `paths`, printing nothing: runs and the MCP server
/// start it too, when it isn't running.
pub fn start(paths: &[PathBuf]) -> Result<()> {
    let exe = fs::canonicalize(std::env::current_exe()?)?;
    let dir = exe.parent().context("kopling has no folder")?;
    let app = dir.join(APP);
    if !app.is_file() {
        bail!("{}", missing(dir));
    }
    // The app may start in another folder, or hand the repos to an app
    // that runs already, so give it full paths.
    let mut repos = Vec::new();
    for path in paths {
        let full = fs::canonicalize(path)
            .with_context(|| format!("no such folder: {}", path.display()))?;
        repos.push(full);
    }
    if cfg!(target_os = "macos")
        && let Some(bundle) =
            crate::bundle::applications().and_then(|apps| crate::bundle::find(&apps, dir))
    {
        return open_bundle(&bundle, &repos);
    }
    let mut command = Command::new(&app);
    command
        .args(&repos)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Its own process group, so Ctrl+C in this terminal leaves it running.
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .spawn()
        .with_context(|| format!("starting {}", app.display()))?;
    std::thread::sleep(WATCH);
    if let Some(status) = child.try_wait()?
        && !status.success()
    {
        bail!(
            "the desktop app stopped right away ({status}). Run {} to see why.",
            app.display()
        );
    }
    Ok(())
}

/// Starts `Kopling.app` on `repos`. `-n` starts it even when it runs:
/// the new one hands the repos to the one that runs, and quits.
fn open_bundle(bundle: &Path, repos: &[PathBuf]) -> Result<()> {
    let status = Command::new("open")
        .arg("-n")
        .arg(bundle)
        .arg("--args")
        .args(repos)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .context("running open")?;
    if !status.success() {
        bail!("couldn't start {} ({status})", bundle.display());
    }
    Ok(())
}

/// What to say when the app isn't next to `kopling`, in `dir`.
fn missing(dir: &Path) -> String {
    format!(
        "the desktop app isn't installed with this kopling: there is no {APP} in {}.
To get it, install kopling with the install script, which puts the app next to it:
  curl -fsSL https://raw.githubusercontent.com/Stjerna/kopling/main/install.sh | sh
Or build it from source: see crates/desktop/README.md, then put {APP} in {}.",
        dir.display(),
        dir.display()
    )
}
