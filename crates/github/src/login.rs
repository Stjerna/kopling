//! The user's GitHub logins, through the GitHub CLI (`gh`). Works for
//! github.com and GitHub Enterprise servers alike: `gh` keeps one login per
//! host.

use std::process::Command;

use anyhow::Result;
use kopling_git::actions::{NETWORK_TIMEOUT, run};
use serde::{Deserialize, Serialize};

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

pub(crate) use kopling_hosts::login::check_host;
pub use kopling_hosts::login::{Login, LoginState};

/// Starts logging in to `host` in the browser, and waits for the code.
pub fn start_login(host: &str) -> Result<Login> {
    check_host(host)?;
    let mut command = gh();
    command.args([
        "auth",
        "login",
        "--web",
        "--hostname",
        host,
        "--git-protocol",
        "https",
        "--skip-ssh-key",
    ]);
    kopling_hosts::login::start(command, "gh", host, find_code)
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
    }
}
