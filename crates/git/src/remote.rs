//! The repo's remote, and its page on the web.

use std::collections::HashMap;
use std::process::Command;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use anyhow::Result;
use git2::Repository;
use serde::Serialize;

use crate::actions::run;
use crate::head_branch;

/// The remote the repo most likely pushes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Remote {
    /// Like `origin`.
    pub name: String,
    /// Its page on the web, like `https://github.com/owner/repo`. `None`
    /// for remotes that are not on a website, like a folder.
    pub web_url: Option<String>,
}

/// The remote the current branch tracks, else `origin`, else the only one.
pub fn main_remote(repo: &Repository) -> Result<Option<Remote>> {
    let tracked = head_branch(repo).and_then(|b| {
        let buf = repo
            .branch_upstream_remote(&format!("refs/heads/{b}"))
            .ok()?;
        buf.as_str().ok().map(String::from)
    });
    let names: Vec<String> = repo
        .remotes()?
        .iter()
        .flatten()
        .flatten()
        .map(String::from)
        .collect();
    let name = match tracked {
        Some(name) => name,
        None if names.iter().any(|n| n == "origin") => "origin".into(),
        None if names.len() == 1 => names[0].clone(),
        None => return Ok(None),
    };
    let web_url = repo
        .find_remote(&name)
        .ok()
        .and_then(|r| r.url().ok().and_then(|url| web_url_with(url, ssh_hostname)));
    Ok(Some(Remote { name, web_url }))
}

/// The web page for a remote URL: `git@github.com:owner/repo.git` becomes
/// `https://github.com/owner/repo`. `None` for local paths. SSH host
/// aliases are kept as they are; [`main_remote`] looks them up.
pub fn web_url(url: &str) -> Option<String> {
    web_url_with(url, str::to_string)
}

/// Like [`web_url`], with `ssh_host` turning an SSH host, which may be an
/// alias from `~/.ssh/config` like `github-work`, into the real one.
pub fn web_url_with(url: &str, ssh_host: impl Fn(&str) -> String) -> Option<String> {
    let (host, path) = if let Some((scheme, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = match scheme {
            "http" | "https" => host.to_string(),
            // An SSH port is not the website's port.
            "ssh" | "git+ssh" | "ssh+git" => ssh_host(host.split(':').next()?),
            "git" => host.split(':').next()?.to_string(),
            _ => return None,
        };
        (host, path)
    } else {
        // scp-like: `[user@]host:path`. A colon after a slash is a local
        // path.
        let (authority, path) = url.split_once(':')?;
        if authority.contains('/') {
            return None;
        }
        (
            ssh_host(authority.rsplit_once('@').map_or(authority, |(_, h)| h)),
            path,
        )
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if host.is_empty() || path.is_empty() {
        return None;
    }
    let scheme = if url.starts_with("http://") {
        "http"
    } else {
        "https"
    };
    Some(format!("{scheme}://{host}/{path}"))
}

/// The real host behind an SSH host alias, from `ssh -G`, which reads
/// `~/.ssh/config` without connecting. The alias itself when ssh is
/// missing or names no other host. Asked once per alias.
fn ssh_hostname(alias: &str) -> String {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(host) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(alias)
    {
        return host.clone();
    }
    let host = ask_ssh(alias).unwrap_or_else(|| alias.to_string());
    cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(alias.to_string(), host.clone());
    host
}

fn ask_ssh(alias: &str) -> Option<String> {
    // Not an option, and not a host anyone types.
    if alias.is_empty() || alias.starts_with('-') {
        return None;
    }
    let out = run(
        Command::new("ssh"),
        &std::env::temp_dir(),
        &["-G", alias],
        Duration::from_secs(5),
    )
    .ok()?;
    let host = out
        .lines()
        .find_map(|line| line.strip_prefix("hostname "))?
        .trim()
        .to_lowercase();
    // GitHub's SSH over port 443 is the same site.
    Some(match host.as_str() {
        "ssh.github.com" => "github.com".into(),
        "" => return None,
        _ => host,
    })
}
