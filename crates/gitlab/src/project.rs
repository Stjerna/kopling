//! A repo's project on GitLab, and running `glab api` against it.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result};
use git2::Repository;
use kopling_git::actions::{NETWORK_TIMEOUT, run, run_with_input};
use kopling_hosts::git::Site;

/// `glab`, set up to never prompt, check for updates, or color.
pub(crate) fn glab() -> Command {
    let mut command = Command::new("glab");
    command
        .env("GLAB_NO_PROMPT", "1")
        .env("NO_COLOR", "1")
        .env("GLAB_CHECK_UPDATE", "false")
        .env("GLAB_SHOW_WHATS_NEW", "false");
    command
}

/// The main remote's project.
pub(crate) struct Project {
    root: PathBuf,
    /// Like `gitlab.com`.
    pub(crate) host: String,
    /// Like `group/subgroup/project`.
    pub(crate) path: String,
}

impl Project {
    pub(crate) fn of(repo: &Repository) -> Result<Project> {
        let site = Site::of(repo)?;
        Ok(Project {
            root: site.root,
            host: site.host,
            path: site.path,
        })
    }

    /// `projects/group%2Fproject`, the start of its API paths.
    pub(crate) fn api_path(&self) -> String {
        format!("projects/{}", encode(&self.path))
    }

    /// Merge request `iid`'s API path.
    pub(crate) fn mr_path(&self, iid: u64) -> String {
        format!("{}/merge_requests/{iid}", self.api_path())
    }

    /// Merge request `iid`'s page on the web.
    pub(crate) fn mr_url(&self, iid: u64) -> String {
        format!("https://{}/{}/-/merge_requests/{iid}", self.host, self.path)
    }

    /// Runs `glab api` for this project's server with `args`, and returns
    /// what it printed.
    pub(crate) fn api(&self, args: &[&str]) -> Result<String> {
        let all = self.with_host(args);
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        logged(&all, run(glab(), &self.root, &all, NETWORK_TIMEOUT))
    }

    /// Like [`Project::api`], with `body` as the request's JSON.
    pub(crate) fn api_with_body(
        &self,
        method: &str,
        endpoint: &str,
        body: &serde_json::Value,
    ) -> Result<String> {
        let all = self.with_host(&["--method", method, endpoint, "--input", "-"]);
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        logged(
            &all,
            run_with_input(
                glab(),
                &self.root,
                &all,
                Some(&body.to_string()),
                NETWORK_TIMEOUT,
            ),
        )
    }

    fn with_host(&self, args: &[&str]) -> Vec<String> {
        let mut all = vec!["api".to_string(), "--hostname".into(), self.host.clone()];
        all.extend(args.iter().map(|a| a.to_string()));
        all
    }
}

/// Runs GraphQL `query` on `host`'s API, with `vars` as strings, and
/// returns its `data`. GraphQL's own errors fail it.
pub(crate) fn graphql(host: &str, query: &str, vars: &[(&str, &str)]) -> Result<serde_json::Value> {
    kopling_hosts::login::check_host(host)?;
    let mut args = vec![
        "api".to_string(),
        "graphql".into(),
        "--hostname".into(),
        host.to_string(),
        "-f".into(),
        format!("query={query}"),
    ];
    for (name, value) in vars {
        args.push("-f".into());
        args.push(format!("{name}={value}"));
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = run(glab(), &std::env::temp_dir(), &args, NETWORK_TIMEOUT).inspect_err(|e| {
        kopling_log::warn!("glab api graphql failed: {e:#}");
    })?;
    data(&out)
}

/// A GraphQL answer's `data`, or its first error.
fn data(out: &str) -> Result<serde_json::Value> {
    let mut answer: serde_json::Value =
        serde_json::from_str(out).context("could not read the answer from glab")?;
    if let Some(message) = answer["errors"][0]["message"].as_str() {
        anyhow::bail!("GitLab: {message}");
    }
    Ok(answer["data"].take())
}

/// The number at the end of a GraphQL id, like `gid://gitlab/Note/12`.
pub(crate) fn gid_number(gid: &str) -> Option<u64> {
    gid.rsplit('/').next()?.parse().ok()
}

/// A project path as one part of a URL: `/` and anything else not plain
/// becomes `%XX`.
pub(crate) fn encode(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Logs a `glab` call that failed: its method and endpoint, and why. Not
/// the rest of its arguments.
fn logged(args: &[&str], result: Result<String>) -> Result<String> {
    if let Err(e) = &result {
        let endpoint = args
            .iter()
            .skip(3)
            .find(|a| !a.starts_with('-') && a.contains('/'))
            .copied()
            .unwrap_or("");
        let endpoint = endpoint.split('?').next().unwrap_or("");
        kopling_log::warn!("glab api {endpoint} failed: {e:#}");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_graphql_answers_and_errors() {
        assert_eq!(data(r#"{"data":{"a":1}}"#).unwrap()["a"], 1);
        let err = data(r#"{"errors":[{"message":"Field 'x' doesn't exist"}]}"#).unwrap_err();
        assert_eq!(err.to_string(), "GitLab: Field 'x' doesn't exist");
        assert_eq!(gid_number("gid://gitlab/DiffNote/12"), Some(12));
        assert_eq!(gid_number("12"), Some(12));
    }

    #[test]
    fn project_paths_are_one_url_part() {
        assert_eq!(encode("group/sub/app"), "group%2Fsub%2Fapp");
        assert_eq!(encode("me/my.app_2"), "me%2Fmy.app_2");
    }
}
