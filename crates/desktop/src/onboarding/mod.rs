//! The first-run setup: a few steps in a dialog, shown once on a fresh
//! install. It ends by offering the tour. **Skip setup**, Esc or a click
//! outside end it on any step. Either way the server keeps that it was
//! seen, so it doesn't come back. **Run setup again** in Settings ›
//! Tutorial ([`RunSetup`]) shows it once more.
//!
//! - [`accounts`]: who is logged in to GitHub and GitLab.
//! - [`card`]: **Set up your agent?**, in the window's corner.
//! - [`steps`]: the steps, in order (no GPUI).

mod accounts;
pub mod card;
pub mod steps;
#[cfg(all(test, feature = "shot"))]
mod tests;

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::api::editor::Editors;
use crate::hosts::HostKind;
use crate::server::Server;
use crate::settings::agents::AgentsPanel;
use crate::settings::look::{self, Look};
use crate::theme::Palette;
use crate::themes::logic::SYSTEM;
use crate::tutorial::StartTour;

use steps::Step;

/// Shows the setup again: **Run setup again**, in Settings › Tutorial.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = kopling, no_json)]
pub struct RunSetup;

/// How the setup ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// **Skip setup**, Esc or a click outside.
    Skipped,
    /// **Start using kopling**.
    Done,
    /// **Take the tour**.
    Tour,
}

/// Called once, when the setup ends.
pub type OnEnd = Rc<dyn Fn(End, &mut Window, &mut App)>;

pub struct Onboarding {
    server: Server,
    step: Step,
    /// The code hosts the build has.
    hosts: Vec<HostKind>,
    agents: Entity<AgentsPanel>,
    /// The editors, once the server answers.
    editors: Option<Editors>,
    on_end: OnEnd,
    /// Ended already: `on_end` was called.
    ended: bool,
    pub focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Onboarding {
    pub fn new(
        server: Server,
        hosts: Vec<HostKind>,
        on_end: OnEnd,
        cx: &mut App,
    ) -> Entity<Onboarding> {
        let agents = cx.new(|cx| AgentsPanel::new(server.clone(), cx).bare());
        let focus = cx.focus_handle();
        cx.new(|cx| {
            // The editors, looked up off the main thread.
            let asked = server.clone();
            let work = cx.background_spawn(async move { api::editor::editors(&asked) });
            cx.spawn(async move |this: WeakEntity<Onboarding>, cx| {
                if let Ok(editors) = work.await {
                    let _ = this.update(cx, |o, cx| {
                        o.editors = Some(editors);
                        cx.notify();
                    });
                }
            })
            .detach();
            Onboarding {
                server,
                step: Step::Welcome,
                hosts,
                agents,
                editors: None,
                on_end,
                ended: false,
                focus,
                _subscriptions: accounts::follow(cx),
            }
        })
    }

    /// Shows `to`, if there is one.
    fn go(&mut self, to: Option<Step>, cx: &mut Context<Self>) {
        if let Some(to) = to {
            self.step = to;
        }
        cx.notify();
    }

    /// The next step. On the last, nothing.
    pub fn next(&mut self, cx: &mut Context<Self>) {
        self.go(steps::next(self.step, !self.hosts.is_empty()), cx);
    }

    /// The step before. On the first, nothing.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.go(steps::back(self.step, !self.hosts.is_empty()), cx);
    }

    /// Ends the setup, once: the server is told it was seen, and
    /// `on_end` is called. **Take the tour** also opens the tour.
    pub fn end(&mut self, how: End, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = api::onboarding::seen(&server) {
                kopling_log::warn!("couldn't save that the setup was seen: {e:#}");
            }
        })
        .detach();
        (self.on_end.clone())(how, window, cx);
        if how == End::Tour {
            window.dispatch_action(Box::new(StartTour(1)), cx);
        }
    }

    /// Picks a theme, and shows it at once. The choice is saved, so the
    /// preview goes once the server has it: Settings › Theme must not
    /// think there are unsaved changes.
    fn pick_theme(&mut self, chosen: &str, cx: &mut Context<Self>) {
        let mut choice = crate::themes::current(cx).choice();
        choice.chosen = chosen.to_string();
        crate::themes::preview(Some(choice.clone()), cx);
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::theme::choose(&server, &choice) });
        cx.spawn(async move |_this: WeakEntity<Onboarding>, cx| {
            let done = work.await;
            cx.update(|cx| match done {
                Ok(themes) => {
                    crate::themes::saved(themes, cx);
                    crate::themes::preview(None, cx);
                }
                // The save failed: show the saved theme again.
                Err(_) => crate::themes::preview(None, cx),
            });
        })
        .detach();
    }

    /// Picks an editor, and keeps the server's answer.
    fn pick_editor(&mut self, id: String, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let choice = api::editor::Choice { id, command: None };
        let work = cx.background_spawn(async move { api::editor::choose(&server, &choice) });
        cx.spawn(async move |this: WeakEntity<Onboarding>, cx| {
            if let Ok(e) = work.await {
                let _ = this.update(cx, |o, cx| {
                    o.editors = Some(e);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The step's content.
    fn content(&mut self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        match self.step {
            Step::Welcome => div()
                .flex()
                .flex_col()
                .gap_2()
                .child("See what your coding agent changed, and how the changes connect.")
                .child(look::hint(
                    "First, a few quick choices. You can change them later in Settings.",
                    pal,
                ))
                .into_any_element(),
            Step::Look => {
                let chosen = crate::themes::current(cx).choice().chosen;
                let on = if chosen == SYSTEM {
                    0
                } else if chosen == "light" {
                    1
                } else if chosen == "dark" {
                    2
                } else {
                    // Another theme, picked in Settings: none of these.
                    usize::MAX
                };
                let this = cx.entity().downgrade();
                let theme = crate::widgets::toggles(
                    "onboarding-theme",
                    &["Follow the system", "Light", "Dark"],
                    on,
                    pal,
                    move |i, _, cx| {
                        let id = match i {
                            0 => SYSTEM.to_string(),
                            1 => "light".to_string(),
                            _ => "dark".to_string(),
                        };
                        let _ = this.update(cx, |o, cx| o.pick_theme(&id, cx));
                    },
                );
                let editors = match &self.editors {
                    None => look::hint("Looking for editors…", pal).into_any_element(),
                    Some(all) => {
                        if !all.editors.iter().any(|e| e.found) {
                            look::hint("No editor found. Pick one later in Settings › Editor.", pal)
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .children(all.editors.iter().filter(|e| e.found).map(|e| {
                                    let picked = e.id.clone();
                                    let primary = all.chosen.as_ref().is_some_and(|c| c.id == e.id);
                                    look::button(
                                        format!("onboarding-editor-{}", e.id),
                                        e.name.clone(),
                                        if primary { Look::Primary } else { Look::Plain },
                                        true,
                                        pal,
                                    )
                                    .on_click(cx.listener(
                                        move |o, _, _, cx| {
                                            o.pick_editor(picked.clone(), cx);
                                        },
                                    ))
                                }))
                                .into_any_element()
                        }
                    }
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(look::heading("Theme"))
                    .child(div().flex().child(theme))
                    .child(look::heading("Editor"))
                    .child(look::hint("Where files open.", pal))
                    .child(editors)
                    .into_any_element()
            }
            Step::Accounts => accounts::view(&self.hosts, pal, cx),
            Step::Agents => div().child(self.agents.clone()).into_any_element(),
            Step::Done => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    "Open a repo to see its changes. Or take a short tour on a demo project first.",
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            look::button(
                                "onboarding-start",
                                "Start using kopling",
                                Look::Plain,
                                true,
                                pal,
                            )
                            .on_click(cx.listener(
                                |o, _, window, cx| {
                                    o.end(End::Done, window, cx);
                                },
                            )),
                        )
                        .child(
                            look::button(
                                "onboarding-tour",
                                "Take the tour",
                                Look::Primary,
                                true,
                                pal,
                            )
                            .on_click(cx.listener(
                                |o, _, window, cx| {
                                    o.end(End::Tour, window, cx);
                                },
                            )),
                        ),
                )
                .into_any_element(),
        }
    }

    /// Where the step is, and **Skip setup**, **Back**, **Next**.
    fn footer(&self, pal: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_2()
            .mt_2()
            .child(look::hint(
                steps::count(self.step, !self.hosts.is_empty()),
                pal,
            ))
            .child(div().flex_1())
            // Skip setup, and Next: not on the last step, which has its
            // own buttons.
            .when(self.step != Step::Done, |el| {
                el.child(
                    look::button("onboarding-skip", "Skip setup", Look::Plain, true, pal).on_click(
                        cx.listener(|o, _, window, cx| {
                            o.end(End::Skipped, window, cx);
                        }),
                    ),
                )
            })
            .when(self.step != Step::Welcome, |el| {
                el.child(
                    look::button("onboarding-back", "Back", Look::Plain, true, pal)
                        .on_click(cx.listener(|o, _, _, cx| o.back(cx))),
                )
            })
            .when(self.step != Step::Done, |el| {
                el.child(
                    look::button(
                        "onboarding-next",
                        if self.step == Step::Welcome {
                            "Get started"
                        } else {
                            "Next"
                        },
                        Look::Primary,
                        true,
                        pal,
                    )
                    .on_click(cx.listener(|o, _, _, cx| o.next(cx))),
                )
            })
    }
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        // A click on the backdrop, and the ×: Skip setup.
        let this = cx.entity().downgrade();
        let on_close = Box::new(move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |o, cx| o.end(End::Skipped, window, cx));
        });
        let body = div()
            .id("onboarding")
            .track_focus(&self.focus)
            .px_4()
            .pt_1()
            .flex()
            .flex_col()
            .gap_3()
            // Enter goes on, as a focused button would.
            .on_key_down(cx.listener(|o, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "enter" {
                    if o.step == Step::Done {
                        o.end(End::Tour, window, cx);
                    } else {
                        o.next(cx);
                    }
                }
            }))
            .child(self.content(pal, cx))
            .child(self.footer(pal, cx));
        crate::widgets::dialog(steps::title(self.step), 560.0, pal, on_close, body)
    }
}
