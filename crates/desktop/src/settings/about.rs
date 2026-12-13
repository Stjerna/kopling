//! The About section: the version, that kopling is in open beta, what
//! the Mac's kopling menu does, for Linux too, and the background
//! server: its port, **Restart Server** and **Stop Server…**.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use super::Slot;
use super::look::{self, Look};
use crate::theme::Palette;

/// The version, and that it's a beta: also a row in the Mac's menu.
pub const VERSION: &str = concat!("Version ", env!("CARGO_PKG_VERSION"), " (open beta)");

/// Where bugs go.
const ISSUES: &str = "https://github.com/Stjerna/kopling/issues";

/// The libraries kopling is built with, and their licenses. The release
/// download has the same file.
const LICENSES: &str = "https://github.com/Stjerna/kopling/blob/main/THIRD_PARTY_LICENSES.txt";

pub fn view(slot: &Slot, _: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    cx.new(|_| About { slot }).into()
}

pub struct About {
    slot: Slot,
}

/// A small "Open beta" tag.
pub fn beta_tag(pal: Palette) -> Div {
    div()
        .flex_none()
        .px_2()
        .rounded_full()
        .border_1()
        .border_color(pal.border)
        .text_size(px(12.0))
        .text_color(pal.muted)
        .child("Open beta")
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        // Closes Settings, then runs `action` on the window: the window
        // shows how it went.
        let run = |name: &'static str, label: &'static str, action: fn() -> Box<dyn Action>| {
            let slot = self.slot.clone();
            look::button(name, label, Look::Plain, true, pal).on_click(move |_, window, cx| {
                slot.close(cx);
                window.dispatch_action(action(), cx);
            })
        };
        div()
            .id("about-section")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pt_1()
            .pb_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("kopling"),
                    )
                    .child(
                        div()
                            .font_family(mono)
                            .text_size(px(13.0))
                            .text_color(pal.muted)
                            .child(env!("CARGO_PKG_VERSION")),
                    )
                    .child(beta_tag(pal)),
            )
            .child(look::hint(
                "kopling is in open beta. Expect bugs and changes.",
                pal,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(run("about-update", "Check for Updates…", || {
                        Box::new(crate::control::UpdateKopling)
                    }))
                    .child(
                        look::button("about-report", "Report a Bug…", Look::Plain, true, pal)
                            .on_click(|_, _, cx| cx.open_url(ISSUES)),
                    )
                    .child(
                        look::button(
                            "about-licenses",
                            "Third-Party Licenses",
                            Look::Plain,
                            true,
                            pal,
                        )
                        .on_click(|_, _, cx| cx.open_url(LICENSES)),
                    )
                    .child(run("about-logs", "Open Logs", || {
                        Box::new(crate::control::OpenLogs)
                    }))
                    .child(run("about-quit", "Quit kopling", || {
                        Box::new(crate::keys::Quit)
                    })),
            )
            .child(div().pt_2().child(look::heading("Server")))
            .child(look::hint(
                format!(
                    "kopling's background server, on port {}. Other windows and your agents use it too.",
                    self.slot.server.port()
                ),
                pal,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(run("about-restart", "Restart Server", || {
                        Box::new(crate::control::RestartServer)
                    }))
                    .child(run("about-stop", "Stop Server…", || {
                        Box::new(crate::control::StopServer)
                    })),
            )
    }
}
