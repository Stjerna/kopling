//! The user's GitHub logins, through the GitHub CLI (`gh`). Works for
//! github.com and GitHub Enterprise servers alike: `gh` keeps one login per
//! host.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use kopling_git::actions::{NETWORK_TIMEOUT, run};
use serde::{Deserialize, Serialize};

/// How long `gh auth login` may take to hand out its one-time code.
const CODE_TIMEOUT: Duration = Duration::from_secs(30);

/// A host `gh` is logged in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitHubAccount {
    /// Like `github.com` or `github.example.com`.
    pub host: String,
    pub login: String,
}

/// Whether `gh` is there, and the hosts it is logged in to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubLogins {
    /// False when the `gh` command is missing.
    pub installed: bool,
    /// One per host, with the account `gh` uses there. Logins that no
    /// longer work are left out.
    pub accounts: Vec<GitHubAccount>,
}

#[derive(Deserialize)]
struct GhStatus {
    hosts: std::collections::BTreeMap<String, Vec<GhHostAccount>>,
}

#[derive(Deserialize)]
struct GhHostAccount {
    state: String,
    active: bool,
    login: String,
}

/// The hosts `gh` is logged in to. Asks each host whether the login still
/// works, so it needs the network.
pub fn logins() -> GitHubLogins {
    if gh().arg("--version").output().is_err() {
        return GitHubLogins {
            installed: false,
            accounts: Vec::new(),
        };
    }
    let accounts = run(
        gh(),
        &std::env::temp_dir(),
        &["auth", "status", "--json", "hosts"],
        NETWORK_TIMEOUT,
    )
    .ok()
    .and_then(|out| serde_json::from_str::<GhStatus>(&out).ok())
    .map(|status| {
        status
            .hosts
            .into_iter()
            .filter_map(|(host, accounts)| {
                let account = accounts
                    .into_iter()
                    .find(|a| a.active && a.state == "success")?;
                Some(GitHubAccount {
                    host,
                    login: account.login,
                })
            })
            .collect()
    })
    .unwrap_or_default();
    GitHubLogins {
        installed: true,
        accounts,
    }
}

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

/// A running `gh auth login`. The user enters [`Login::code`] at
/// [`Login::url`], and `gh` saves the login when they have. Dropping it
/// stops `gh`.
pub struct Login {
    child: Child,
    pub host: String,
    /// The one-time code, like `F465-FE52`.
    pub code: String,
    /// Where to enter it.
    pub url: String,
    /// What `gh` printed, to explain a failure.
    output: Arc<Mutex<String>>,
}

/// Starts logging in to `host` in the browser, and waits for the code.
pub fn start_login(host: &str) -> Result<Login> {
    check_host(host)?;
    let mut child = gh()
        .args([
            "auth",
            "login",
            "--web",
            "--hostname",
            host,
            "--git-protocol",
            "https",
            "--skip-ssh-key",
        ])
        // The command opens no browser of its own: the page links there.
        .env("BROWSER", "true")
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run gh. Is it installed?")?;

    let output = Arc::new(Mutex::new(String::new()));
    let (lines, got) = mpsc::channel::<String>();
    let pipes: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|p| Box::new(p) as _),
        child.stderr.take().map(|p| Box::new(p) as _),
    ];
    for pipe in pipes.into_iter().flatten() {
        let lines = lines.clone();
        let output = output.clone();
        // Keep reading after the code too, so gh never stalls on a full pipe.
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
                    "" => bail!("gh gave no login code"),
                    text => bail!("gh gave no login code: {text}"),
                }
            }
        }
    }
    Ok(Login {
        child,
        host: host.to_string(),
        code: code.unwrap_or_default(),
        url: url.unwrap_or_default(),
        output,
    })
}

impl Login {
    /// Checks on `gh` without waiting for it.
    pub fn state(&mut self) -> LoginState {
        match self.child.try_wait() {
            Ok(None) => LoginState::Waiting,
            Ok(Some(status)) if status.success() => LoginState::Done,
            Ok(Some(_)) => {
                let text = self.output.lock().unwrap_or_else(|e| e.into_inner());
                // The last line says why. The ones before are the code and link.
                let why = text.lines().rev().find(|l| !l.trim().is_empty());
                LoginState::Failed {
                    message: why.unwrap_or("gh stopped").trim().to_string(),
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
/// `gh` could take as a flag.
pub(crate) fn check_host(host: &str) -> Result<()> {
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

/// The one-time code in a line like `! One-time code (F465-FE52) copied`
/// or `! First copy your one-time code: F465-FE52`.
fn find_code(line: &str) -> Option<String> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|word| {
            let b = word.as_bytes();
            b.len() == 9
                && b[4] == b'-'
                && b.iter()
                    .enumerate()
                    .all(|(i, c)| i == 4 || c.is_ascii_uppercase() || c.is_ascii_digit())
        })
        .map(String::from)
}

/// The first web link in `line`.
fn find_url(line: &str) -> Option<String> {
    line.split_whitespace()
        .find(|w| w.starts_with("https://") || w.starts_with("http://"))
        .map(String::from)
}

fn gh() -> Command {
    let mut command = Command::new("gh");
    command.env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1");
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_code_and_link() {
        assert_eq!(
            find_code("! One-time code (F465-FE52) copied to clipboard").as_deref(),
            Some("F465-FE52")
        );
        assert_eq!(
            find_code("! First copy your one-time code: AB12-3CD4").as_deref(),
            Some("AB12-3CD4")
        );
        assert_eq!(find_code("Open this URL to continue"), None);
        assert_eq!(find_code("see pull-request"), None);
        assert_eq!(
            find_url(
                "Open this URL to continue in your web browser: https://github.com/login/device"
            )
            .as_deref(),
            Some("https://github.com/login/device")
        );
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
