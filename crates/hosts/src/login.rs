//! Logging in to a code host through its CLI (`gh`, `glab`): the CLI
//! prints a one-time code and a link, the user enters the code there, and
//! the CLI saves the login once they have.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::Serialize;

/// How long the CLI may take to hand out its one-time code.
const CODE_TIMEOUT: Duration = Duration::from_secs(30);

/// Where a login stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LoginState {
    /// Waiting for the user to enter the code on the website.
    Waiting,
    Done,
    Failed {
        message: String,
    },
}

/// A running login. The user enters [`Login::code`] at [`Login::url`],
/// and the CLI saves the login when they have. Dropping it stops the CLI.
pub struct Login {
    child: Child,
    /// The CLI's name, like `gh`, for errors.
    tool: &'static str,
    pub host: String,
    /// The one-time code, like `F465-FE52`.
    pub code: String,
    /// Where to enter it.
    pub url: String,
    /// What the CLI printed, to explain a failure.
    output: Arc<Mutex<String>>,
}

/// Runs `command`, a CLI's login for `host`, and waits for the code it
/// prints. `find_code` picks the code out of one line.
pub fn start(
    mut command: Command,
    tool: &'static str,
    host: &str,
    find_code: fn(&str) -> Option<String>,
) -> Result<Login> {
    check_host(host)?;
    let mut child = command
        // The command opens no browser of its own: the page links there.
        .env("BROWSER", "true")
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("could not run {tool}. Is it installed?"))?;

    let output = Arc::new(Mutex::new(String::new()));
    let (lines, got) = mpsc::channel::<String>();
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|p| Box::new(p) as _),
        child.stderr.take().map(|p| Box::new(p) as _),
    ];
    for pipe in pipes.into_iter().flatten() {
        let lines = lines.clone();
        let output = output.clone();
        // Keep reading after the code too, so the CLI never stalls on a
        // full pipe.
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                let mut text = output.lock().unwrap_or_else(|e| e.into_inner());
                text.push_str(&line);
                text.push('\n');
                let _ = lines.send(line);
            }
        });
    }
    drop(lines);

    let started = Instant::now();
    let (mut code, mut url) = (None, None);
    while code.is_none() || url.is_none() {
        let left = CODE_TIMEOUT.saturating_sub(started.elapsed());
        match got.recv_timeout(left) {
            Ok(line) => {
                code = code.or_else(|| find_code(&line));
                url = url.or_else(|| find_url(&line));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                let text = output.lock().unwrap_or_else(|e| e.into_inner());
                match text.trim() {
                    "" => bail!("{tool} gave no login code"),
                    text => bail!("{tool} gave no login code: {text}"),
                }
            }
        }
    }
    Ok(Login {
        child,
        tool,
        host: host.to_string(),
        code: code.unwrap_or_default(),
        url: url.unwrap_or_default(),
        output,
    })
}

impl Login {
    /// Checks on the CLI without waiting for it.
    pub fn state(&mut self) -> LoginState {
        match self.child.try_wait() {
            Ok(None) => LoginState::Waiting,
            Ok(Some(status)) if status.success() => LoginState::Done,
            Ok(Some(_)) => {
                let text = self.output.lock().unwrap_or_else(|e| e.into_inner());
                // The last line says why. The ones before are the code and link.
                let why = text.lines().rev().find(|l| !l.trim().is_empty());
                LoginState::Failed {
                    message: why
                        .map(|w| w.trim().to_string())
                        .unwrap_or_else(|| format!("{} stopped", self.tool)),
                }
            }
            Err(e) => LoginState::Failed {
                message: e.to_string(),
            },
        }
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// A host name like `github.com` or `ghe.example.com:8443`. Nothing that
/// a CLI could take as a flag.
pub fn check_host(host: &str) -> Result<()> {
    let ok = !host.is_empty()
        && host.len() <= 253
        && !host.starts_with(['-', '.'])
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    if !ok {
        bail!("not a host name: {host}");
    }
    Ok(())
}

/// The first web link in `line`.
pub fn find_url(line: &str) -> Option<String> {
    line.split_whitespace()
        .find(|w| w.starts_with("https://") || w.starts_with("http://"))
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_link() {
        assert_eq!(
            find_url(
                "Open this URL to continue in your web browser: https://github.com/login/device"
            )
            .as_deref(),
            Some("https://github.com/login/device")
        );
        assert_eq!(find_url("Waiting for authorization..."), None);
    }

    #[test]
    fn host_names() {
        assert!(check_host("github.com").is_ok());
        assert!(check_host("ghe.example.com:8443").is_ok());
        assert!(check_host("--with-token").is_err());
        assert!(check_host("a b").is_err());
        assert!(check_host("").is_err());
    }
}
