//! GitLab, for the window: whether the build has it, and who `glab` is
//! logged in as on each server. Settings › Accounts logs in
//! (`settings::gitlab`). A repo's merge requests then show like GitHub's
//! pull requests, through `api::host`: the range drawer's tab, the
//! Review button and line comments.
//!
//! One [`Hub`] per window, like `github::Hub`. Get it with [`hub`].

pub use crate::github::data::{LoginCode, LoginState};

use gpui_kit::*;
use serde::Deserialize;

use crate::api;
use crate::server::Server;

/// A server `glab` is logged in to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Account {
    /// Like `gitlab.com` or `gitlab.example.com`.
    pub host: String,
    pub login: String,
}

/// `/api/gitlab`: whether `glab` is there, and who it is logged in as.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Status {
    /// False when the `glab` command is missing.
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub accounts: Vec<Account>,
}

impl Status {
    /// The account on `host`, if `glab` is logged in there.
    pub fn account_on(&self, host: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.host == host)
    }
}

pub struct Hub {
    pub server: Server,
    /// `None` until `/api/features` answers; false in a build without
    /// GitLab.
    pub enabled: Option<bool>,
    /// `None` until `/api/gitlab` answers.
    pub status: Option<Status>,
}

struct Global_(Entity<Hub>);

impl Global for Global_ {}

/// The window's GitLab, once the server is found.
pub fn hub(cx: &App) -> Option<Entity<Hub>> {
    cx.try_global::<Global_>().map(|g| g.0.clone())
}

/// Starts GitLab for the window: asks whether the build has it and who
/// is logged in.
pub fn start(server: Server, cx: &mut App) -> Entity<Hub> {
    let hub = cx.new(|_| Hub {
        server: server.clone(),
        enabled: None,
        status: None,
    });
    cx.set_global(Global_(hub.clone()));
    let work = cx.background_spawn(async move {
        let on = api::settings::features(&server)
            .map(|f| f.iter().any(|f| f == "gitlab"))
            .unwrap_or(false);
        let status = on.then(|| api::gitlab::status(&server).ok()).flatten();
        (on, status)
    });
    let started = hub.clone();
    cx.spawn(async move |cx| {
        let (on, status) = work.await;
        started.update(cx, |h, cx| {
            h.enabled = Some(on);
            h.set_status(status, cx);
            cx.notify();
        });
    })
    .detach();
    hub
}

impl Hub {
    fn set_status(&mut self, status: Option<Status>, cx: &mut Context<Self>) {
        if status.is_some() && self.status != status {
            self.status = status;
            cx.notify();
        }
    }

    /// Asks who is logged in again, and tells the views that show it.
    /// Gives the answer too.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Task<Option<Status>> {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::gitlab::status(&server).ok() });
        cx.spawn(async move |this, cx| {
            let status = work.await;
            let _ = this.update(cx, |h, cx| h.set_status(status.clone(), cx));
            status
        })
    }

    /// The servers `glab` is logged in to.
    pub fn servers(&self) -> Vec<&str> {
        self.status
            .iter()
            .flat_map(|s| s.accounts.iter().map(|a| a.host.as_str()))
            .collect()
    }
}

/// The login name on GitLab server `host`, if `glab` is logged in there.
pub fn viewer_on(host: &str, cx: &App) -> Option<String> {
    let hub = hub(cx)?;
    let status = hub.read(cx).status.as_ref()?;
    Some(status.account_on(host)?.login.clone())
}

/// The code host a repo's server `host` is: GitLab when `glab` is
/// logged in there, else by its name.
pub fn kind_of(host: &str, cx: &App) -> crate::hosts::HostKind {
    let servers: Vec<String> = hub(cx)
        .map(|h| h.read(cx).servers().into_iter().map(String::from).collect())
        .unwrap_or_default();
    let servers: Vec<&str> = servers.iter().map(String::as_str).collect();
    crate::hosts::HostKind::of_server(host, &servers)
}

/// The code host of a web page like `https://gitlab.com/group/app`.
pub fn kind_of_url(url: &str, cx: &App) -> crate::hosts::HostKind {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    kind_of(rest.split('/').next().unwrap_or_default(), cx)
}

#[cfg(test)]
mod tests {
    use super::Status;

    #[test]
    fn reads_the_status() {
        let s: Status = serde_json::from_str(
            r#"{"installed":true,"accounts":[{"host":"gitlab.com","login":"me"}]}"#,
        )
        .unwrap();
        assert_eq!(s.account_on("gitlab.com").unwrap().login, "me");
        assert!(s.account_on("code.example.org").is_none());
    }
}
