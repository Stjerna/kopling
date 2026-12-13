//! "New to kopling?": offers the tour on a fresh install, in the window's
//! bottom right corner. It waits for What's new and GitHub's first prompt to
//! be out of the way. It shows once: the server keeps that it was offered as
//! soon as it shows, so it doesn't come back, even when it goes
//! unanswered. The same corner says while a demo is built, and why it
//! failed.

use gpui_kit::*;

use super::StartTour;
use crate::api;
use crate::app::Kopling;
use crate::server::Server;
use crate::settings::look::{self, Look};
use crate::theme::Palette;
use crate::widgets::close_button;

/// What the corner says instead of the offer.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// A demo is being built.
    Starting,
    /// It failed: why, in words.
    Failed(String),
}

pub struct Offer {
    server: Server,
    kopling: WeakEntity<Kopling>,
    /// Whether the user was offered the tour already. `None` until the
    /// server says.
    asked: Option<bool>,
    /// What's new is out of the way.
    ready: bool,
    /// The server was told it was offered.
    saved: bool,
    note: Option<Note>,
}

impl Offer {
    pub fn new(server: Server, kopling: WeakEntity<Kopling>, cx: &mut App) -> Entity<Offer> {
        cx.new(|cx| {
            let ask = server.clone();
            let work = cx.background_spawn(async move { api::tutorial::asked(&ask) });
            cx.spawn(async move |this: WeakEntity<Offer>, cx| {
                // When the server can't say, it doesn't ask.
                let asked = work.await.unwrap_or(true);
                let _ = this.update(cx, |o, cx| {
                    o.asked = Some(asked);
                    cx.notify();
                });
            })
            .detach();
            Offer {
                server,
                kopling,
                asked: None,
                ready: false,
                saved: false,
                note: None,
            }
        })
    }

    /// What's new is closed, or had nothing to show.
    pub fn ready(&mut self, cx: &mut Context<Self>) {
        if !self.ready {
            self.ready = true;
            cx.notify();
        }
    }

    pub fn note(&mut self, note: Option<Note>, cx: &mut Context<Self>) {
        self.note = note;
        cx.notify();
    }

    /// Tells the server the tour was offered, once: it doesn't ask again.
    fn save(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.saved, true) {
            return;
        }
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = api::tutorial::seen(&server) {
                kopling_log::warn!("couldn't save that the tour was offered: {e:#}");
            }
        })
        .detach();
    }

    /// Not now, or Take the tour: it goes.
    fn answer(&mut self, take: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.asked = Some(true);
        self.save(cx);
        if take {
            // After this click: starting tells this offer what it does.
            let kopling = self.kopling.clone();
            window.defer(cx, move |window, cx| {
                let _ = kopling.update(cx, |k, cx| super::start(k, StartTour(1).0, window, cx));
            });
        }
        cx.notify();
    }

    /// GitHub's first prompt is out of the way: the build has no GitHub,
    /// or the user answered it, or is logged in.
    pub(crate) fn github_settled(cx: &App) -> bool {
        let Some(hub) = crate::github::hub(cx) else {
            return false;
        };
        let h = hub.read(cx);
        match h.enabled {
            None => false,
            Some(false) => true,
            Some(true) => h
                .status
                .as_ref()
                .is_some_and(|s| s.asked || !s.accounts.is_empty()),
        }
    }
}

/// A box in the corner, as `.tour-offer`.
fn corner(pal: Palette) -> Div {
    div()
        .absolute()
        .right(px(16.0))
        .bottom(px(16.0))
        .w(px(320.0))
        .px(px(16.0))
        .pt(px(14.0))
        .pb(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .text_color(pal.text)
        .text_size(px(14.0))
        .shadow_lg()
}

impl Render for Offer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        match &self.note {
            Some(Note::Starting) => {
                return corner(pal)
                    .child(look::hint("Building the demo for the tour…", pal))
                    .into_any_element();
            }
            Some(Note::Failed(why)) => {
                let this = cx.entity().downgrade();
                let close = Box::new(move |_: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |o, cx| o.note(None, cx));
                });
                return corner(pal)
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(pal.removed)
                            .child(why.clone()),
                    )
                    .child(close_button("close-tour-note", pal, close))
                    .into_any_element();
            }
            None => {}
        }
        if self.asked != Some(false) || !self.ready || !Self::github_settled(cx) {
            return div().into_any_element();
        }
        // Shown once: it stays up now, but won't come back.
        self.save(cx);
        let later = look::button("tour-offer-later", "Not now", Look::Plain, true, pal)
            .on_click(cx.listener(|o, _, window, cx| o.answer(false, window, cx)));
        let take = look::button("tour-offer-take", "Take the tour", Look::Primary, true, pal)
            .on_click(cx.listener(|o, _, window, cx| o.answer(true, window, cx)));
        corner(pal)
            .id("tour-offer")
            .occlude()
            .child(
                div()
                    .mb(px(6.0))
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .child("New to kopling?"),
            )
            .child("Take a short tour on a demo project. It opens in a new tab.")
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .mt(px(14.0))
                    .child(later)
                    .child(take),
            )
            .into_any_element()
    }
}
