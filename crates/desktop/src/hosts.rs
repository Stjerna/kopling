//! Code hosts, like GitHub and GitLab: where a repo's change requests
//! (pull requests, merge requests) and their line comments live. The
//! server answers for each through `/api/host`, so the app treats them
//! alike and only names them differently.

use serde::{Deserialize, Serialize};

/// Which code host a repo is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum HostKind {
    #[serde(rename = "github")]
    GitHub,
    #[serde(rename = "gitlab")]
    GitLab,
}

/// GitHub, as before there were others: what an answer that names no
/// host means.
impl Default for HostKind {
    fn default() -> Self {
        HostKind::GitHub
    }
}

impl HostKind {
    pub const ALL: [HostKind; 2] = [HostKind::GitHub, HostKind::GitLab];

    /// Its name, like "GitHub".
    pub fn name(self) -> &'static str {
        match self {
            HostKind::GitHub => "GitHub",
            HostKind::GitLab => "GitLab",
        }
    }

    /// Its name in the server's list of features, like "github".
    pub fn feature(self) -> &'static str {
        match self {
            HostKind::GitHub => "github",
            HostKind::GitLab => "gitlab",
        }
    }

    /// Where the server keeps a downloaded change request, before its
    /// number: `refs/kopling/pr/` or `refs/kopling/mr/`.
    pub fn refs(self) -> &'static str {
        match self {
            HostKind::GitHub => "refs/kopling/pr/",
            HostKind::GitLab => "refs/kopling/mr/",
        }
    }

    /// What it calls a change request: "pull request", "merge request".
    pub fn request(self) -> &'static str {
        match self {
            HostKind::GitHub => "pull request",
            HostKind::GitLab => "merge request",
        }
    }

    /// Change request `number`'s mark: "#7" on GitHub, "!7" on GitLab.
    pub fn mark(self, number: u64) -> String {
        match self {
            HostKind::GitHub => format!("#{number}"),
            HostKind::GitLab => format!("!{number}"),
        }
    }

    /// What it calls its change requests in a heading: "Pull requests".
    pub fn requests(self) -> &'static str {
        match self {
            HostKind::GitHub => "Pull requests",
            HostKind::GitLab => "Merge requests",
        }
    }

    /// Its CLI, which kopling goes through: `gh` or `glab`.
    pub fn cli(self) -> &'static str {
        match self {
            HostKind::GitHub => "gh",
            HostKind::GitLab => "glab",
        }
    }

    /// The host a server name like `gitlab.example.com` is, by its name
    /// alone, as the server guesses it too: `gitlab` in the name is
    /// GitLab. Logins know better: see [`HostKind::of_server`].
    pub fn of_name(server: &str) -> HostKind {
        let server = server.to_ascii_lowercase();
        if server.split(['.', '-']).any(|part| part == "gitlab") {
            HostKind::GitLab
        } else {
            HostKind::GitHub
        }
    }

    /// The host of a web page like `https://gitlab.com/group/app`.
    pub fn of_url(url: &str) -> HostKind {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        HostKind::of_name(rest.split('/').next().unwrap_or_default())
    }

    /// The host of `server`: GitLab when `glab` is logged in there, else
    /// by its name.
    pub fn of_server(server: &str, gitlab_logins: &[&str]) -> HostKind {
        if gitlab_logins.contains(&server) {
            HostKind::GitLab
        } else {
            HostKind::of_name(server)
        }
    }

    /// Change request `number` as the host names it: "PR #7", "MR !7".
    pub fn label(self, number: u64) -> String {
        match self {
            HostKind::GitHub => format!("PR #{number}"),
            HostKind::GitLab => format!("MR !{number}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_host_names_its_change_requests() {
        assert_eq!(HostKind::GitHub.label(7), "PR #7");
        assert_eq!(HostKind::GitLab.label(7), "MR !7");
        assert_eq!(HostKind::GitLab.mark(7), "!7");
    }

    #[test]
    fn tells_hosts_by_name_and_login() {
        assert_eq!(
            HostKind::of_url("https://gitlab.com/g/app"),
            HostKind::GitLab
        );
        assert_eq!(
            HostKind::of_url("https://github.com/o/app"),
            HostKind::GitHub
        );
        assert_eq!(HostKind::of_name("code.example.org"), HostKind::GitHub);
        assert_eq!(
            HostKind::of_server("code.example.org", &["code.example.org"]),
            HostKind::GitLab
        );
    }
}
