//! Installing or updating a language server from the pill's list: says
//! what it downloads, asks, then shows how far it got.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::{InstallPlan, InstallState, InstallStep};
use super::logic;
use crate::api;
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;

/// How often a running install is asked how far it got.
const POLL: Duration = Duration::from_millis(700);

/// Where one language's install stands. None in the map is idle.
#[derive(Clone, Debug)]
pub enum Phase {
    /// Showing what it would download, with Install and Cancel.
    Asking(InstallPlan),
    Running(InstallPlan, Option<InstallStep>),
    Failed(String),
}

/// One language's row, as `InstallServer` takes it.
pub struct Ask<'a> {
    pub language: &'a str,
    /// A command to install it yourself, shown if this fails.
    pub hint: String,
    /// Shown before the button.
    pub status: String,
    /// The status in the warning color.
    pub warn: bool,
    /// The button's label, like "Install" or "Update to 1.2".
    pub label: String,
}

impl Model {
    /// Asks what installing `language`'s server would download.
    fn ask_install(&mut self, language: String, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let asked = language.clone();
        let work = cx.background_spawn(async move { api::lsp::plan(&server, &asked) });
        cx.spawn(async move |this, cx| {
            let plan = work.await;
            let _ = this.update(cx, |m, cx| {
                let phase = match plan {
                    Ok(plan) => Phase::Asking(plan),
                    Err(e) => Phase::Failed(format!("{e:#}")),
                };
                m.lsp.installs.insert(language, phase);
                cx.notify();
            });
        })
        .detach();
    }

    /// Starts the install, and asks how it goes until it ends. Once
    /// done, the links are checked again.
    fn start_install(&mut self, plan: InstallPlan, cx: &mut Context<Self>) {
        let language = plan.language.clone();
        self.lsp
            .installs
            .insert(language.clone(), Phase::Running(plan, None));
        let server = self.server.clone();
        let key = language.clone();
        let poll = cx.spawn(async move |this, cx| {
            let started = {
                let (server, language) = (server.clone(), language.clone());
                cx.background_spawn(async move { api::lsp::install(&server, &language) })
                    .await
            };
            if let Err(e) = started {
                let _ = this.update(cx, |m, cx| m.install_ended(&language, Some(e), cx));
                return;
            }
            loop {
                cx.background_executor().timer(POLL).await;
                let server = server.clone();
                let now = cx
                    .background_spawn(async move { api::lsp::installs(&server) })
                    .await;
                let mine = now.map(|all| all.into_iter().find(|i| i.language == language));
                let go_on = this.update(cx, |m, cx| match mine {
                    Err(e) => m.install_ended(&language, Some(e), cx),
                    Ok(None) => true,
                    Ok(Some(i)) => match i.state {
                        InstallState::Done => m.install_ended(&language, None, cx),
                        InstallState::Failed { error } => {
                            m.install_ended(&language, Some(anyhow::anyhow!(error)), cx)
                        }
                        InstallState::Running { step } => {
                            if let Some(Phase::Running(_, at)) = m.lsp.installs.get_mut(&language) {
                                *at = step;
                            }
                            cx.notify();
                            true
                        }
                    },
                });
                if !go_on.unwrap_or(false) {
                    return;
                }
            }
        });
        self.lsp.polls.insert(key, poll);
        cx.notify();
    }

    /// An install ended: with `error`, or done. False, so the poll stops.
    fn install_ended(
        &mut self,
        language: &str,
        error: Option<anyhow::Error>,
        cx: &mut Context<Self>,
    ) -> bool {
        match error {
            Some(e) => {
                self.lsp
                    .installs
                    .insert(language.to_string(), Phase::Failed(format!("{e:#}")));
            }
            None => {
                self.lsp.installs.remove(language);
                self.recheck_links(cx);
            }
        }
        // The poll ends by itself: dropping its task here would stop it
        // in the middle of this update.
        cx.notify();
        false
    }

    fn cancel_install(&mut self, language: &str, cx: &mut Context<Self>) {
        self.lsp.installs.remove(language);
        cx.notify();
    }
}

/// A small button, or `.button-primary` when `primary`.
pub(super) fn small(name: String, label: String, primary: bool, pal: Palette) -> Stateful<Div> {
    spot(
        div()
            .id(SharedString::from(name.clone()))
            .flex_none()
            .px(px(10.0))
            .py(px(2.0))
            .rounded(px(6.0))
            .border_1()
            .text_size(px(13.0))
            .cursor_pointer()
            .when(primary, |el| {
                el.border_color(pal.accent)
                    .bg(pal.accent)
                    .text_color(gpui_kit::white())
            })
            .when(!primary, |el| {
                el.border_color(pal.border)
                    .bg(pal.surface_2)
                    .text_color(pal.text)
                    .hover(|el| el.border_color(pal.accent))
            })
            .child(label),
        name,
    )
}

/// What the row says after the language's name, for where its install
/// stands: the words, whether they warn, and what goes under them.
pub fn row(
    model: &Entity<Model>,
    installs: &HashMap<String, Phase>,
    ask: Ask,
    pal: Palette,
) -> (String, bool, Div) {
    let language = ask.language.to_string();
    let on = |f: fn(&mut Model, String, &mut Context<Model>)| {
        let (model, language) = (model.clone(), language.clone());
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            model.update(cx, |m, cx| f(m, language.clone(), cx))
        }
    };
    let ask_button = |label: String| {
        small(format!("install:{language}"), label, false, pal)
            .on_click(on(|m, l, cx| m.ask_install(l, cx)))
    };
    match installs.get(&language) {
        None => (
            ask.status,
            ask.warn,
            div().flex().child(ask_button(ask.label)),
        ),
        Some(Phase::Asking(plan)) => {
            let fact = |name: &'static str, value: String| {
                div()
                    .flex()
                    .gap(px(8.0))
                    .text_size(px(13.0))
                    .child(
                        div()
                            .w(px(56.0))
                            .flex_none()
                            .text_color(pal.muted)
                            .child(name),
                    )
                    .child(div().flex_1().min_w_0().text_size(px(12.0)).child(value))
            };
            let plan_now = plan.clone();
            let model_go = model.clone();
            let asking = div()
                .w_full()
                .mt(px(6.0))
                .mb_1()
                .px(px(10.0))
                .py_2()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.surface_2)
                .child(
                    div()
                        .mb(px(4.0))
                        .flex()
                        .gap(px(4.0))
                        .child("Download")
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(format!("{} {}?", plan.server, plan.version)),
                        ),
                )
                .child(fact("From", plan.source.clone()))
                .child(fact("Into", plan.folder.clone()))
                .child(fact("Project", plan.home.clone()))
                .child(
                    div()
                        .mt(px(6.0))
                        .flex()
                        .gap(px(8.0))
                        .child(
                            small(
                                format!("confirm-install:{language}"),
                                "Install".into(),
                                true,
                                pal,
                            )
                            .on_click(move |_, _, cx| {
                                let plan = plan_now.clone();
                                model_go.update(cx, |m, cx| m.start_install(plan, cx))
                            }),
                        )
                        .child(
                            small(
                                format!("cancel-install:{language}"),
                                "Cancel".into(),
                                false,
                                pal,
                            )
                            .on_click(on(|m, l, cx| m.cancel_install(&l, cx))),
                        ),
                );
            (ask.status, ask.warn, asking)
        }
        Some(Phase::Running(plan, step)) => (
            ask.status,
            ask.warn,
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(Spinner::new().with_size(Size::XSmall).color(pal.accent))
                .child(format!("{}: {}", plan.server, logic::step_text(*step))),
        ),
        Some(Phase::Failed(error)) => (
            format!(
                "{} failed: {error}. Install it yourself with: {}",
                ask.label, ask.hint
            ),
            true,
            div().flex().child(ask_button("Try again".into())),
        ),
    }
}
