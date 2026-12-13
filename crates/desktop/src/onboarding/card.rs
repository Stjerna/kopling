//! **Set up your agent?**: once, in the window's bottom right corner, for
//! a user who updated and has no agent set up. **Set up** opens Settings ›
//! Agents.

use gpui_kit::*;

use crate::api;
use crate::app::Kopling;
use crate::server::Server;
use crate::settings::Section;
use crate::settings::look::{self, Look};
use crate::theme::Palette;

pub struct AgentCard {
    server: Server,
    kopling: WeakEntity<Kopling>,
    /// Shown already, so the server was told.
    saved: bool,
    /// Answered: it's gone.
    closed: bool,
}

impl AgentCard {
    pub fn new(server: Server, kopling: WeakEntity<Kopling>, cx: &mut App) -> Entity<AgentCard> {
        cx.new(|_| AgentCard {
            server,
            kopling,
            saved: false,
            closed: false,
        })
    }

    /// Tells the server the card was shown, once: it doesn't come back.
    fn save(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.saved, true) {
            return;
        }
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = api::onboarding::agents_offered(&server) {
                kopling_log::warn!("couldn't save that the agent card was offered: {e:#}");
            }
        })
        .detach();
    }

    /// **Not now** or **Set up**: it goes. **Set up** opens Settings ›
    /// Agents, after this click.
    fn answer(&mut self, setup: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.closed = true;
        if setup {
            let kopling = self.kopling.clone();
            window.defer(cx, move |window, cx| {
                let _ = kopling.update(cx, |k, cx| {
                    k.open_settings(Section::Agents, window, cx);
                });
            });
        }
        cx.notify();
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

impl Render for AgentCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.closed {
            return div().into_any_element();
        }
        // Not over GitHub's first prompt: it waits, as the tour's offer does.
        if !crate::tutorial::offer::Offer::github_settled(cx) {
            return div().into_any_element();
        }
        let pal = Palette::of(window);
        // Shown once: it stays up now, but won't come back.
        self.save(cx);
        let later = look::button("agent-card-later", "Not now", Look::Plain, true, pal)
            .on_click(cx.listener(|o, _, window, cx| o.answer(false, window, cx)));
        let setup = look::button("agent-card-setup", "Set up", Look::Primary, true, pal)
            .on_click(cx.listener(|o, _, window, cx| o.answer(true, window, cx)));
        corner(pal)
            .id("agent-card")
            .occlude()
            .child(
                div()
                    .mb(px(6.0))
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .child("Set up your agent?"),
            )
            .child(
                "Your agent can tell kopling when a change is ready, with a summary of what it did.",
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .mt(px(14.0))
                    .child(later)
                    .child(setup),
            )
            .into_any_element()
    }
}
