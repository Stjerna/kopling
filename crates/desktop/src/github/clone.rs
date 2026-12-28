//! **Clone repo**: asks where to clone a repo that has no copy on this
//! computer, clones it, and hands back its folder. The folder is
//! remembered for next time. Enter clones, Esc closes.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{Hub, OnCloned, look};
use crate::api;
use crate::hosts::HostKind;
use crate::server::Server;
use crate::theme::Palette;

pub struct CloneDialog {
    server: Server,
    hub: WeakEntity<Hub>,
    /// The code host to clone from: through `gh` or `glab`.
    kind: HostKind,
    host: String,
    /// Like `owner/name`.
    repo: String,
    then: OnCloned,
    /// The folder to clone into.
    into: Entity<InputState>,
    /// When the clone started, while it runs.
    started: Option<std::time::Instant>,
    error: Option<String>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl CloneDialog {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        server: Server,
        hub: WeakEntity<Hub>,
        kind: HostKind,
        host: String,
        repo: String,
        then: OnCloned,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let into = cx.new(|cx| InputState::new(window, cx).placeholder("~/repos"));
        let subscriptions = vec![cx.subscribe_in(
            &into,
            window,
            |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.start(window, cx),
                _ => {}
            },
        )];
        // The folder used last, unless something was typed by then.
        let asked = server.clone();
        let work = cx.background_spawn(async move {
            match kind {
                HostKind::GitHub => api::github::clone_dir(&asked),
                HostKind::GitLab => api::gitlab::clone_dir(&asked),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(dir)) = work.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if this.into.read(cx).value().is_empty() {
                    this.into.update(cx, |i, cx| i.set_value(dir, window, cx));
                }
            });
        })
        .detach();
        CloneDialog {
            server,
            hub,
            kind,
            host,
            repo,
            then,
            into,
            started: None,
            error: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.into.update(cx, |i, cx| i.focus(window, cx));
    }

    /// Closes the dialog, once this view is done with its update: the
    /// hub reads it as it lets it go.
    fn close(&self, window: &mut Window, cx: &mut App) {
        let hub = self.hub.clone();
        window.defer(cx, move |window, cx| {
            let _ = hub.update(cx, |h, cx| h.close_dialog(window, cx));
        });
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let into = self.into.read(cx).value().trim().to_string();
        if self.started.is_some() || into.is_empty() {
            return;
        }
        self.started = Some(std::time::Instant::now());
        self.error = None;
        cx.notify();
        let (server, host, repo) = (self.server.clone(), self.host.clone(), self.repo.clone());
        let kind = self.kind;
        let work = cx.background_spawn(async move {
            match kind {
                HostKind::GitHub => api::github::clone(&server, &host, &repo, &into),
                HostKind::GitLab => api::gitlab::clone(&server, &host, &repo, &into),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(path) => {
                    this.close(window, cx);
                    (this.then)(path, window, cx);
                }
                Err(e) => {
                    this.started = None;
                    this.error = Some(format!("{e:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for CloneDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let busy = self.started.is_some();
        let ready = !busy && !self.into.read(cx).value().trim().is_empty();
        div()
            .track_focus(&self.focus)
            .key_context(crate::keys::DIALOG)
            .text_size(px(14.0))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && this.started.is_none() {
                    this.close(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                look::form()
                    .child(div().child(look::strong(
                        &format!(
                            "**{}** has no copy on this computer yet. To show it here, clone it first.",
                            self.repo
                        ),
                        pal,
                        cx,
                    )))
                    .child(look::label("Clone into this folder"))
                    .child(
                        look::field(pal)
                            .font_family(mono)
                            .when(busy, |el| el.opacity(0.6))
                            .child(Input::new(&self.into).appearance(false)),
                    )
                    .child(look::hint(
                        "It goes in a new folder named after the repo. This folder is \
                         remembered for next time.",
                        pal,
                    ))
                    .children(self.started.map(|started| {
                        crate::progress::card(
                            "clone-progress",
                            crate::progress::words("Cloning ", &self.repo, "…"),
                            started,
                            pal,
                        )
                    }))
                    .children(self.error.clone().map(|e| look::error(e, pal)))
                    .child(
                        look::actions()
                            .child(
                                look::button("clone-cancel", "Cancel", false, !busy, pal)
                                    .when(!busy, |el| {
                                        el.on_click(cx.listener(|this, _, window, cx| {
                                            this.close(window, cx)
                                        }))
                                    }),
                            )
                            .child(
                                look::button(
                                    "clone-start",
                                    crate::widgets::steady(if busy { "Cloning…" } else { "Clone" }, &["Cloning…", "Clone"]),
                                    true,
                                    ready,
                                    pal,
                                )
                                .when(ready, |el| {
                                    el.on_click(
                                        cx.listener(|this, _, window, cx| this.start(window, cx)),
                                    )
                                }),
                            ),
                    ),
            )
    }
}
