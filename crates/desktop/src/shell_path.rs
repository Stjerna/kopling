//! The PATH of the user's login shell, for the `kopling` the app starts.
//!
//! An app opened from Finder, Spotlight or the Dock gets macOS's bare
//! PATH, `/usr/bin:/bin:/usr/sbin:/sbin`, not the one the user's shell
//! sets up. The server inherits its PATH from the `kopling` that starts
//! it, so without this it can't find `gh`, Homebrew's tools or the
//! language servers. So the app asks the shell, as a terminal would start
//! it, and hands that PATH on.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How long the shell may take. A slow `.zshrc` shouldn't keep the
/// server from starting: past this, the app's own PATH stays.
const WAIT: Duration = Duration::from_secs(5);

/// Marks the PATH in what the shell prints, since its startup files may
/// print too.
const MARK: &str = "_KOPLING_PATH_";

/// The PATH to start `kopling` with: the login shell's, then any of the
/// app's own it doesn't have. `None` when it's no different from the
/// app's, or the shell couldn't tell. Asks the shell once.
pub fn path() -> Option<&'static str> {
    static PATH: OnceLock<Option<String>> = OnceLock::new();
    PATH.get_or_init(|| {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let own = std::env::var("PATH").unwrap_or_default();
        let shell = ask_shell()?;
        let merged = merge(&shell, &own);
        (merged != own).then_some(merged)
    })
    .as_deref()
}

/// Sets `command`'s PATH to [`path`], when there is one.
pub fn apply(command: &mut Command) -> &mut Command {
    if let Some(path) = path() {
        command.env("PATH", path);
    }
    command
}

/// Runs `$SHELL` as a login and interactive shell, as a terminal does, so
/// it reads the files PATH is set in, and reads the PATH it ends up with.
fn ask_shell() -> Option<String> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/zsh".into());
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    let mut child = Command::new(&shell)
        .args(["-l", "-i", "-c"])
        .arg(format!("printf '\\n{MARK}%s{MARK}\\n' \"$PATH\""))
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    // Read in a thread, so a chatty startup file can't fill the pipe and
    // stall the shell while this waits.
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        let _ = stdout.read_to_string(&mut out);
        out
    });
    let until = Instant::now() + WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                kopling_log::info!("{shell} took too long to say its PATH; keeping the app's.");
                return None;
            }
        }
    }
    parse(&reader.join().ok()?)
}

/// The PATH between the marks in `out`.
fn parse(out: &str) -> Option<String> {
    let start = out.find(MARK)? + MARK.len();
    let len = out[start..].find(MARK)?;
    let path = out[start..start + len].trim();
    (!path.is_empty()).then(|| path.to_string())
}

/// `first`'s folders, then those of `then` that `first` doesn't have.
fn merge(first: &str, then: &str) -> String {
    let mut seen = Vec::new();
    for dir in first.split(':').chain(then.split(':')) {
        if !dir.is_empty() && !seen.contains(&dir) {
            seen.push(dir);
        }
    }
    seen.join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_path_between_the_marks() {
        let out = format!("Welcome!\n{MARK}/opt/homebrew/bin:/usr/bin{MARK}\n");
        assert_eq!(parse(&out).as_deref(), Some("/opt/homebrew/bin:/usr/bin"));
        assert_eq!(parse("no marks here"), None);
        assert_eq!(parse(&format!("{MARK}{MARK}")), None);
    }

    #[test]
    fn the_shells_folders_come_first_and_none_twice() {
        assert_eq!(
            merge("/opt/homebrew/bin:/usr/bin", "/usr/bin:/bin:/usr/sbin"),
            "/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin"
        );
        assert_eq!(merge("/a::/b", ""), "/a:/b");
    }
}
