//! The user's GitLab logins, through `glab`. Works for gitlab.com and
//! self-hosted servers alike: `glab` keeps one login per host.

use std::path::PathBuf;

use anyhow::Result;
use kopling_hosts::login::{Login, check_host};
use serde::{Deserialize, Serialize};

use crate::project::glab;

/// A host `glab` is logged in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitLabAccount {
    /// Like `gitlab.com` or `gitlab.example.com`.
    pub host: String,
    pub login: String,
}

/// Whether `glab` is there, and the hosts it is logged in to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLabLogins {
    /// False when the `glab` command is missing.
    pub installed: bool,
    /// One per host. Logins that no longer work are left out.
    pub accounts: Vec<GitLabAccount>,
}

/// The hosts `glab` is logged in to. Asks each host whether the login
/// still works, so it needs the network.
pub fn logins() -> GitLabLogins {
    if glab().arg("--version").output().is_err() {
        return GitLabLogins {
            installed: false,
            accounts: Vec::new(),
        };
    }
    // `glab auth status` fails when any host's login fails, but still
    // prints them all: read what it printed either way.
    let out = glab()
        .args(["auth", "status", "--all", "--output", "json"])
        .current_dir(std::env::temp_dir())
        .output();
    let accounts = out
        .ok()
        .map(|o| parse_status(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    GitLabLogins {
        installed: true,
        accounts,
    }
}

#[derive(Deserialize)]
struct Status {
    hosts: Vec<HostStatus>,
}

#[derive(Deserialize)]
struct HostStatus {
    host: String,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// The working logins in `glab auth status --output json`.
fn parse_status(json: &str) -> Vec<GitLabAccount> {
    let Ok(status) = serde_json::from_str::<Status>(json) else {
        return Vec::new();
    };
    status
        .hosts
        .into_iter()
        .filter(|h| h.error.as_deref().is_none_or(str::is_empty))
        .filter_map(|h| {
            Some(GitLabAccount {
                host: h.host,
                login: h.user.filter(|u| !u.is_empty())?,
            })
        })
        .collect()
}

/// The hosts in `glab`'s settings, logged in or not. Reads the file, so
/// it is quick: for telling a self-hosted GitLab server by its name.
pub fn configured_hosts() -> Vec<String> {
    let Some(file) = config_file() else {
        return Vec::new();
    };
    std::fs::read_to_string(file)
        .map(|text| hosts_in(&text))
        .unwrap_or_default()
}

/// Where `glab` keeps its settings.
fn config_file() -> Option<PathBuf> {
    let env = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let dir = match env("GLAB_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => match env("XDG_CONFIG_HOME") {
            Some(config) => PathBuf::from(config).join("glab-cli"),
            None => PathBuf::from(env("HOME")?).join(".config/glab-cli"),
        },
    };
    Some(dir.join("config.yml"))
}

/// The keys under `hosts:` in `glab`'s settings file.
fn hosts_in(yaml: &str) -> Vec<String> {
    let Ok(docs) = yaml_rust2::YamlLoader::load_from_str(yaml) else {
        return Vec::new();
    };
    let Some(hosts) = docs.first().and_then(|d| d["hosts"].as_hash()) else {
        return Vec::new();
    };
    hosts
        .keys()
        .filter_map(|k| k.as_str().map(String::from))
        .collect()
}

/// Starts logging in to `host` with a one-time code, and waits for the
/// code. Needs GitLab 17.9 or newer on the server.
pub fn start_login(host: &str) -> Result<Login> {
    check_host(host)?;
    let mut command = glab();
    command.args([
        "auth",
        "login",
        "--hostname",
        host,
        "--device",
        "--git-protocol",
        "https",
    ]);
    kopling_hosts::login::start(command, "glab", host, find_code)
}

/// The one-time code in a line like `First copy your one-time code: PNSJMU1P`.
fn find_code(line: &str) -> Option<String> {
    let (_, rest) = line.split_once("one-time code:")?;
    let code = rest.split_whitespace().next()?;
    (code.len() >= 4 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_working_logins() {
        let json = r#"{"hosts":[
            {"host":"gitlab.com","state":"error","error":"401 Unauthorized","token_source":"none"},
            {"host":"gitlab.example.com","state":"success","user":"ann","token_source":"keyring"},
            {"host":"code.example.org","state":"success","user":""}
        ]}"#;
        assert_eq!(
            parse_status(json),
            [GitLabAccount {
                host: "gitlab.example.com".into(),
                login: "ann".into()
            }]
        );
        assert!(parse_status("not json").is_empty());
    }

    #[test]
    fn reads_the_hosts_in_the_settings() {
        let yaml = "git_protocol: ssh\nhosts:\n  gitlab.com:\n    api_protocol: https\n  code.example.org:\n    token: x\n";
        assert_eq!(hosts_in(yaml), ["gitlab.com", "code.example.org"]);
        assert!(hosts_in("git_protocol: ssh\n").is_empty());
    }

    #[test]
    fn finds_the_code() {
        assert_eq!(
            find_code("First copy your one-time code: PNSJMU1P").as_deref(),
            Some("PNSJMU1P")
        );
        assert_eq!(find_code("Waiting for authorization..."), None);
    }
}
