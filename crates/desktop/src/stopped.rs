//! "Canvas stopped": what the window shows once kopling's server stops,
//! so no one reviews stale changes. The app keeps looking for the
//! server (see `handoff`): when `kopling` runs again, or **Start
//! server** starts it, the tabs come back and load again.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::theme::Palette;

/// The page in place of the tabs, with `start`, the **Start server**
/// button.
pub fn page(pal: Palette, start: impl IntoElement, cx: &App) -> Div {
    let mono = cx.theme().mono_font_family.clone();
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .bg(pal.bg)
        .text_color(pal.text)
        .text_size(px(14.0))
        .child(
            div()
                .w(px(480.0))
                .px_6()
                .py_5()
                .flex()
                .flex_col()
                .gap_2()
                .rounded(px(10.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.surface)
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .child("Canvas stopped"),
                )
                .child("kopling's server was stopped.")
                .child(div().flex().mt_2().child(start))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .text_color(pal.muted)
                        .child("Or run")
                        .child(
                            div()
                                .px_1()
                                .rounded(px(4.0))
                                .bg(pal.surface_2)
                                .text_color(pal.text)
                                .font_family(mono)
                                .text_size(px(13.0))
                                .child("kopling"),
                        )
                        .child("in your terminal."),
                ),
        )
}
