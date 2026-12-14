//! The GitLab part of Settings › Accounts: who `glab` is logged in as on
//! each server, and **Connect to GitLab…**. Only in builds with GitLab.
//!
//! The button opens the same login dialog as GitHub's
//! (`github::connect_gitlab`): GitLab.com, or your own server. The part
//! follows the window's `gitlab::Hub`, so a login shows here at once.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use super::Slot;
use super::look;
use crate::gitlab::Status;
use crate::theme::Palette;

/// Where `glab` comes from.
const GLAB_PAGE: &str = "https://gitlab.com/gitlab-org/cli#installation";

pub fn view(_: &Slot, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(GitLabPanel::new).into()
}

pub struct GitLabPanel {
    status: Option<Status>,
    _subscriptions: Vec<Subscription>,
}

impl GitLabPanel {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut this = GitLabPanel {
            status: None,
            _subscriptions: Vec::new(),
        };
        // A login in the dialog, or elsewhere: who is logged in shows at
        // once.
        if let Some(hub) = crate::gitlab::hub(cx) {
            this._subscriptions.push(cx.observe(&hub, |this, hub, cx| {
                if let Some(s) = &hub.read(cx).status {
                    this.status = Some(s.clone());
                    cx.notify();
                }
            }));
            this.status = hub.read(cx).status.clone();
            if this.status.is_none() {
                hub.update(cx, |h, cx| h.refresh(cx)).detach();
            }
        }
        this
    }

    /// **Connect to GitLab…**, or log in again or elsewhere. Once `glab`
    /// is known to be there.
    fn connect_button(&self, pal: Palette) -> Option<Stateful<Div>> {
        let status = self.status.as_ref().filter(|s| s.installed)?;
        let label = if status.accounts.is_empty() {
            "Connect to GitLab…"
        } else {
            "Log in to another server, or again…"
        };
        Some(
            look::button(
                "gitlab-connect-settings",
                label,
                look::Look::Small,
                true,
                pal,
            )
            .on_click(|_, window, cx| crate::github::connect_gitlab(window, cx)),
        )
    }
}

impl Render for GitLabPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let login = match &self.status {
            None => look::hint("Checking the GitLab login…", pal),
            Some(s) if !s.installed => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(look::hint(
                    "GitLab's CLI, glab, is not installed. Install it to see merge requests.",
                    pal,
                ))
                .child(
                    look::link("gitlab-install", "How to install glab ↗", pal)
                        .on_click(|_, _, cx| cx.open_url(GLAB_PAGE)),
                ),
            Some(s) if s.accounts.is_empty() => look::hint(
                "Not logged in. Log in to see merge requests, and to approve or comment on them.",
                pal,
            ),
            Some(s) => div()
                .flex()
                .flex_col()
                .gap_1()
                .text_size(px(13.0))
                .children(s.accounts.iter().map(|a| {
                    div()
                        .flex()
                        .gap_1()
                        .child(div().text_color(pal.added).child("✓"))
                        .child(format!("{} on", a.login))
                        .child(div().font_family(mono.clone()).child(a.host.clone()))
                })),
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .pt_1()
            .pb_3()
            .child(look::heading("GitLab"))
            .child(login)
            .children(self.connect_button(pal).map(|b| div().flex().child(b)))
    }
}
