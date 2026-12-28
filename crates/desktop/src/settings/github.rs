//! The Accounts section: who is logged in to each, worktrees,
//! and where repos are cloned. A host shows only in builds with it.
//!
//! **Connect to GitHub…** opens `github::connect`'s login dialog. The
//! section follows the window's `github::Hub`, so a login shows here at
//! once. The GitLab part is `gitlab.rs`'s view.
//!
//! **Worktrees** lists the worktrees made to show two pull or merge
//! requests of one repo on one canvas, each with **Remove**, and
//! **Remove all**. One with changes in it asks a second click.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::{self, GitHubStatus};
use super::look;
use super::{Changed, Slot};
use crate::api;
use crate::api::host::ListedWorktree;
use crate::comments::time;
use crate::theme::Palette;

pub fn view(slot: &Slot, window: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    let clone_dir = super::plain::view(&slot, data::GITHUB, window, cx);
    let gitlab = super::gitlab::view(&slot, window, cx);
    cx.new(|cx| GitHubPanel::new(slot, clone_dir, gitlab, window, cx))
        .into()
}

pub struct GitHubPanel {
    slot: Slot,
    status: Option<GitHubStatus>,
    error: Option<String>,
    /// The clone folder, a plain setting.
    clone_dir: AnyView,
    /// The GitLab part.
    gitlab: AnyView,
    /// The build's modules, once known: a host shows only when built in.
    features: Option<Vec<String>>,
    /// The pull requests' worktrees, once listed.
    worktrees: Option<Vec<ListedWorktree>>,
    /// Being removed, by path.
    removing: Vec<String>,
    /// One with changes whose Remove was clicked once: the next click
    /// removes it.
    confirm: Option<String>,
    worktree_error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl GitHubPanel {
    fn new(
        slot: Slot,
        clone_dir: AnyView,
        gitlab: AnyView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions =
            vec![cx.observe_global_in::<Changed>(window, |this, _, cx| this.read(cx))];
        // A login in the dialog: who is logged in shows here.
        if let Some(hub) = crate::github::hub(cx) {
            subscriptions.push(cx.observe(&hub, |this, hub, cx| {
                if let Some(s) = &hub.read(cx).status {
                    this.status = Some(GitHubStatus {
                        installed: s.installed,
                        accounts: s
                            .accounts
                            .iter()
                            .map(|a| data::Account {
                                host: a.host.clone(),
                                login: a.login.clone(),
                            })
                            .collect(),
                    });
                    cx.notify();
                }
            }));
        }
        let mut this = GitHubPanel {
            slot,
            status: None,
            error: None,
            clone_dir,
            gitlab,
            features: None,
            worktrees: None,
            removing: Vec::new(),
            confirm: None,
            worktree_error: None,
            _subscriptions: subscriptions,
        };
        this.read(cx);
        this.list_worktrees(cx);
        this.read_features(cx);
        this
    }

    fn read_features(&mut self, cx: &mut Context<Self>) {
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move { api::settings::features(&server) });
        cx.spawn(async move |this, cx| {
            if let Ok(features) = work.await {
                let _ = this.update(cx, |this, cx| {
                    this.features = Some(features);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Whether this build has `feature`. Yes until known.
    fn has(&self, feature: &str) -> bool {
        self.features
            .as_ref()
            .is_none_or(|f| f.iter().any(|g| g == feature))
    }

    fn list_worktrees(&mut self, cx: &mut Context<Self>) {
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move { api::host::worktrees(&server) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(list) => this.worktrees = Some(list),
                    Err(e) => this.worktree_error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Removes the worktrees at `paths`, one after another, then lists
    /// them again. `force` removes ones with changes too.
    fn remove(&mut self, paths: Vec<String>, force: bool, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        self.confirm = None;
        self.worktree_error = None;
        self.removing.extend(paths.iter().cloned());
        cx.notify();
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move {
            let mut errors = Vec::new();
            for path in &paths {
                if let Err(e) = api::host::remove_worktree(&server, path, force) {
                    errors.push(format!("{e:#}"));
                }
            }
            errors
        });
        cx.spawn(async move |this, cx| {
            let errors = work.await;
            let _ = this.update(cx, |this, cx| {
                this.removing.clear();
                if !errors.is_empty() {
                    this.worktree_error = Some(errors.join("\n"));
                }
                this.list_worktrees(cx);
            });
        })
        .detach();
    }

    /// **Worktrees**: each with Remove, and Remove all.
    fn worktrees_block(&self, pal: Palette, mono: SharedString, cx: &mut Context<Self>) -> Div {
        let busy = !self.removing.is_empty();
        let list = self.worktrees.as_deref().unwrap_or_default();
        let clean: Vec<String> = list
            .iter()
            .filter(|w| !w.dirty)
            .map(|w| w.path.clone())
            .collect();
        let now = time::now();
        let body = match &self.worktrees {
            None => look::hint("Loading…", pal).into_any_element(),
            Some(list) if list.is_empty() => look::hint("No worktrees", pal).into_any_element(),
            Some(list) => div()
                .flex()
                .flex_col()
                .gap_1()
                .children(
                    list.iter()
                        .enumerate()
                        .map(|(i, w)| self.worktree_row(i, w, busy, now, pal, mono.clone(), cx)),
                )
                .into_any_element(),
        };
        let remove_all = (clean.len() > 1).then(|| {
            look::button(
                "pr-worktrees-remove-all",
                "Remove all",
                look::Look::Small,
                !busy,
                pal,
            )
            .when(!busy, |el| {
                el.on_click(
                    cx.listener(move |this, _, _, cx| this.remove(clean.clone(), false, cx)),
                )
            })
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .pb_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(look::heading("Worktrees"))
                    .children(remove_all),
            )
            .child(look::hint(
                "Made to show two pull or merge requests of one repo on one canvas. \
                 Ones not opened for 14 days go on their own.",
                pal,
            ))
            .child(body)
            .children(self.worktree_error.clone().map(|e| look::error(e, pal)))
    }

    /// One worktree: its repo and number, its folder, and Remove.
    #[allow(clippy::too_many_arguments)]
    fn worktree_row(
        &self,
        i: usize,
        w: &ListedWorktree,
        busy: bool,
        now: i64,
        pal: Palette,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let removing = self.removing.contains(&w.path);
        let asking = self.confirm.as_deref() == Some(w.path.as_str());
        let label = match (removing, asking) {
            (true, _) => "Removing…",
            (false, true) => "Remove with changes",
            (false, false) => "Remove",
        };
        // Only one with changes asks again.
        let others: &[&str] = match w.dirty {
            true => &["Remove with changes"],
            false => &["Removing…"],
        };
        let label = crate::widgets::steady(label, others);
        let path = w.path.clone();
        let dirty = w.dirty;
        let opened = w
            .opened
            .map(|t| format!("opened {}", time::ago(t, now)))
            .unwrap_or_default();
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(13.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(format!("{} {}", w.repo, w.kind.mark(w.number)))
                            .when(dirty, |el| {
                                el.child(
                                    div()
                                        .px(px(6.0))
                                        .rounded(px(4.0))
                                        .bg(pal.removed_bg)
                                        .text_color(pal.removed)
                                        .text_size(px(11.0))
                                        .child("has changes"),
                                )
                            })
                            .when(!opened.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(pal.muted)
                                        .child(opened),
                                )
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_family(mono)
                            .text_size(px(12.0))
                            .text_color(pal.muted)
                            .child(w.path.clone()),
                    ),
            )
            .child(
                look::button(
                    SharedString::from(format!("pr-worktree-remove-{i}")),
                    label,
                    look::Look::Small,
                    !busy,
                    pal,
                )
                .when(!busy, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        if dirty && this.confirm.as_deref() != Some(path.as_str()) {
                            this.confirm = Some(path.clone());
                            cx.notify();
                        } else {
                            this.remove(vec![path.clone()], dirty, cx);
                        }
                    }))
                }),
            )
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move { api::settings::github(&server) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(status) => this.status = Some(status),
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl GitHubPanel {
    /// **Connect to GitHub…**, or log in again or elsewhere. Once `gh` is
    /// known to be there.
    fn connect_button(&self, pal: Palette) -> Option<Stateful<Div>> {
        let status = self.status.as_ref().filter(|s| s.installed)?;
        let label = if status.accounts.is_empty() {
            "Connect to GitHub…"
        } else {
            "Log in to another host, or again…"
        };
        Some(
            look::button(
                "github-connect-settings",
                label,
                look::Look::Small,
                true,
                pal,
            )
            .on_click(|_, window, cx| crate::github::connect(window, cx)),
        )
    }
}

impl Render for GitHubPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let login = match &self.status {
            None => look::hint(
                if self.error.is_some() {
                    "Could not check the GitHub login."
                } else {
                    "Checking the GitHub login…"
                },
                pal,
            ),
            Some(s) if !s.installed => look::hint(
                "The GitHub CLI, gh, is not installed. Install it to see pull requests.",
                pal,
            ),
            Some(s) if s.accounts.is_empty() => look::hint(
                "Not logged in. Log in to see pull requests, and to approve or comment on them.",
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
        let github = self.has("github").then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .px_4()
                .pt_1()
                .pb_3()
                .child(look::heading("GitHub"))
                .child(login)
                .children(self.error.clone().map(|e| look::error(e, pal)))
                .children(self.connect_button(pal).map(|b| div().flex().child(b)))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(github)
            .when(self.has("gitlab"), |el| el.child(self.gitlab.clone()))
            .child(self.worktrees_block(pal, mono, cx))
            .child(div().flex_1().min_h_0().child(self.clone_dir.clone()))
    }
}
