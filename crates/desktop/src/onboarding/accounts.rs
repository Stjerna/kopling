//! The accounts' step: GitHub and GitLab, each with who is logged in
//! there already, or a button to connect. It follows the window's
//! `github::Hub` and `gitlab::Hub`, so a login shows here at once.

use gpui_kit::*;

use super::Onboarding;
use crate::hosts::HostKind;
use crate::settings::look::{self, Look};
use crate::theme::Palette;

/// Where a code host's login stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Login {
    /// The server hasn't answered yet.
    Checking,
    /// Nobody is logged in, or its CLI is missing: the dialog says so.
    Out,
    /// Logged in: each login name, and its server.
    In(Vec<(String, String)>),
}

/// Draws the setup again when a login changes.
pub(super) fn follow(cx: &mut Context<Onboarding>) -> Vec<Subscription> {
    let github = crate::github::hub(cx).map(|h| cx.observe(&h, |_, _, cx| cx.notify()));
    let gitlab = crate::gitlab::hub(cx).map(|h| cx.observe(&h, |_, _, cx| cx.notify()));
    github.into_iter().chain(gitlab).collect()
}

pub(super) fn login(host: HostKind, cx: &App) -> Login {
    // Whether the server answered, and the accounts, if it could tell.
    let (answered, accounts) = match host {
        HostKind::GitHub => crate::github::hub(cx).map(|h| {
            let h = h.read(cx);
            let accounts = h.status.iter().flat_map(|s| &s.accounts);
            let accounts = accounts.map(|a| (a.login.clone(), a.host.clone()));
            (h.enabled.is_some(), accounts.collect::<Vec<_>>())
        }),
        HostKind::GitLab => crate::gitlab::hub(cx).map(|h| {
            let h = h.read(cx);
            let accounts = h.status.iter().flat_map(|s| &s.accounts);
            let accounts = accounts.map(|a| (a.login.clone(), a.host.clone()));
            (h.enabled.is_some(), accounts.collect::<Vec<_>>())
        }),
    }
    .unwrap_or_default();
    match (answered, accounts.is_empty()) {
        (false, _) => Login::Checking,
        (true, true) => Login::Out,
        (true, false) => Login::In(accounts),
    }
}

pub(super) fn view(hosts: &[HostKind], pal: Palette, cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child("See your pull and merge requests, and the reviews you're asked for.")
        .children(hosts.iter().map(|&host| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(look::heading(host.name()))
                .child(row(host, login(host, cx), pal))
        }))
        .child(look::hint(
            "You can change this later in Settings › Accounts.",
            pal,
        ))
        .into_any_element()
}

fn row(host: HostKind, login: Login, pal: Palette) -> Div {
    match login {
        Login::Checking => look::hint("Checking the login…", pal),
        Login::In(accounts) => div()
            .flex()
            .flex_col()
            .gap_1()
            .children(accounts.into_iter().map(|(login, server)| {
                div()
                    .flex()
                    .gap_1()
                    .child(div().text_color(pal.added).child("✓"))
                    .child(format!("Connected as {login} on {server}"))
            })),
        Login::Out => {
            let (id, label) = match host {
                HostKind::GitHub => ("onboarding-github", "Connect to GitHub…"),
                HostKind::GitLab => ("onboarding-gitlab", "Connect to GitLab…"),
            };
            div()
                .flex()
                .child(look::button(id, label, Look::Plain, true, pal).on_click(
                    move |_, window, cx| match host {
                        HostKind::GitHub => crate::github::connect(window, cx),
                        HostKind::GitLab => crate::github::connect_gitlab(window, cx),
                    },
                ))
        }
    }
}
