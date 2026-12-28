//! The review dialog: approve a pull request, ask for changes, or
//! comment, as the user `gh` is logged in as. It covers the commits that
//! were downloaded.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Enter, InputEvent, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::super::data::{ReviewInfo, ReviewVerdict};
use super::super::look;
use super::logic::{self, Target};
use crate::api;
use crate::repo::model::Model;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::spot;

pub struct ReviewDialog {
    model: WeakEntity<Model>,
    server: Server,
    target: Target,
    /// The pull request as GitHub has it now, or why it couldn't be read.
    info: Option<Result<ReviewInfo, String>>,
    pub(super) body: Entity<TextareaState>,
    sending: Option<ReviewVerdict>,
    pub(super) error: Option<String>,
    _changes: Subscription,
}

impl ReviewDialog {
    pub fn new(
        model: WeakEntity<Model>,
        server: Server,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(5, 12)
                .placeholder("What do you think of the change?")
        });
        let changes = cx.subscribe(&body, |_, _, e: &InputEvent, cx| {
            if let InputEvent::Change = e {
                cx.notify();
            }
        });
        let (s, repo, number) = (server.clone(), target.repo.clone(), target.number);
        let work = cx.background_spawn(async move { api::host::review_info(&s, &repo, number) });
        // The field shows, and takes the focus, once GitHub answers.
        cx.spawn_in(window, async move |this, cx| {
            let info = work.await.map_err(|e| format!("{e:#}"));
            let _ = this.update_in(cx, |this, window, cx| {
                let ok = info.is_ok();
                this.info = Some(info);
                if ok {
                    this.body.update(cx, |b, cx| b.focus(window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        ReviewDialog {
            model,
            server,
            target,
            info: None,
            body,
            sending: None,
            error: None,
            _changes: changes,
        }
    }

    /// Its title, like "Review app #7" or "Review app !7".
    pub fn title(&self) -> String {
        format!(
            "Review {} {}",
            self.target.name,
            self.target.host.mark(self.target.number)
        )
    }

    fn send(&mut self, verdict: ReviewVerdict, cx: &mut Context<Self>) {
        if self.sending.is_some() {
            return;
        }
        self.sending = Some(verdict);
        self.error = None;
        let body = self.body.read(cx).value().to_string();
        let (server, repo, number) = (
            self.server.clone(),
            self.target.repo.clone(),
            self.target.number,
        );
        let work = cx.background_spawn(async move {
            api::host::review(&server, &repo, number, verdict, &body)
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(done) => {
                    let _ = this
                        .model
                        .update(cx, |m, cx| m.review_sent(done.message, cx));
                }
                Err(e) => {
                    this.sending = None;
                    this.error = Some(format!("{e:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn form(&self, info: &ReviewInfo, pal: Palette, cx: &mut Context<Self>) -> Div {
        let empty = self.body.read(cx).value().trim().is_empty();
        let mine = logic::mine(info);
        let t = &self.target;
        let url = info.url.clone();
        let mono = cx.theme().mono_font_family.clone();
        let code = |text: &str| {
            div()
                .flex_none()
                .font_family(mono.clone())
                .text_size(px(12.0))
                .child(text.to_string())
        };
        let pr = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(super::repo_label(t, pal, false))
                    .child(
                        div()
                            .flex_none()
                            .font_family(mono.clone())
                            .text_color(pal.muted)
                            .child(t.host.mark(t.number)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(look::rich(&info.title, pal, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child(super::marks(t, info, pal))
                    .children(look::checks_dot("review-checks", info.checks, pal))
                    .child(code(&info.head))
                    .child("→")
                    .child(code(&info.base))
                    .child(format!("· by {} ·", info.author))
                    .child(spot(
                        div()
                            .id("review-web")
                            .text_color(pal.accent)
                            .cursor_pointer()
                            .hover(|el| el.underline())
                            .child(format!("open on {} ↗", t.host.name()))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                        "review-web",
                    )),
            );
        let warn = logic::warning(t.host, info).map(|text| {
            div()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(6.0))
                .bg(pal.surface_2)
                .child(text)
        });
        let buttons = logic::buttons(t.host, info, empty, self.sending);
        // Ctrl+Enter (⌘ on a Mac) approves, while Approve is on.
        let approve = buttons
            .iter()
            .any(|b| b.verdict == ReviewVerdict::Approve && b.on);
        let actions = look::actions()
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child(format!("as {}", info.viewer)),
            )
            .children(buttons.into_iter().map(|b| {
                let name = match b.verdict {
                    ReviewVerdict::Comment => "review-comment",
                    ReviewVerdict::RequestChanges => "review-changes",
                    ReviewVerdict::Approve => "review-approve",
                };
                let primary = b.verdict == ReviewVerdict::Approve;
                let title: SharedString = b.title.clone().into();
                let verdict = b.verdict;
                let others: &[&str] = match b.verdict {
                    ReviewVerdict::Comment => &["Comment", "Commenting…"],
                    ReviewVerdict::RequestChanges => &["Request changes"],
                    ReviewVerdict::Approve => &["Approve", "Approving…"],
                };
                look::button(
                    name,
                    crate::widgets::steady(b.label, others),
                    primary,
                    b.on,
                    pal,
                )
                .when(primary, crate::settings::look::with_enter_key)
                .when(verdict == ReviewVerdict::RequestChanges && b.on, |el| {
                    el.text_color(pal.modified)
                })
                .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                .when(b.on, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| this.send(verdict, cx)))
                })
            }));
        look::form()
            .capture_action(cx.listener(move |this, e: &Enter, _, cx| {
                if e.secondary {
                    cx.stop_propagation();
                    if approve {
                        this.send(ReviewVerdict::Approve, cx);
                    }
                }
            }))
            .child(pr)
            .children(warn)
            .when(mine, |el| {
                el.child(look::hint(
                    format!(
                        "This is your own {}, so you can only comment.",
                        t.host.request()
                    ),
                    pal,
                ))
            })
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .child(look::label("Comment"))
                    .when(!mine, |el| {
                        el.child(look::hint("optional when you approve", pal))
                    }),
            )
            .child(
                look::field(pal).child(
                    Textarea::new(&self.body)
                        .appearance(false)
                        .disabled(self.sending.is_some()),
                ),
            )
            .children(self.error.clone().map(|e| look::error(e, pal)))
            .child(actions)
    }
}

impl Render for ReviewDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let host = self.target.host;
        match &self.info {
            None => look::form().child(look::hint(format!("Asking {}…", host.name()), pal)),
            Some(Err(e)) => look::form()
                .child(look::error(e.clone(), pal))
                .child(look::hint(
                    format!(
                        "Reviews go through the {} CLI. Install {} and run {} auth login.",
                        host.name(),
                        host.cli(),
                        host.cli()
                    ),
                    pal,
                )),
            Some(Ok(info)) => {
                let info = info.clone();
                self.form(&info, pal, cx)
            }
        }
    }
}
