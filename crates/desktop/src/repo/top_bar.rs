//! The bar across the top of a tab: what shows on the left, buttons on
//! the right. A feature adds its button as one line in [`top_bar`], in
//! order.
//!
//! under 1280 px wide some labels get shorter ([`short`]), and under
//! 1000 px the repos and ☰ take a row of their own, with the rest below.
//! In between, buttons that don't fit go to a second row, so Live and ☰
//! never go off the edge.

use std::cell::Cell;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::*;

use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;

/// Under this width, labels get shorter.
const SHORT: f32 = 1280.0;
/// Under this width, the bar takes two rows, as `max-width: 1000px`.
const TWO_ROWS: f32 = 1000.0;

thread_local! {
    static SHORT_NOW: Cell<bool> = const { Cell::new(false) };
}

/// Whether the top bar being drawn is narrow enough for short labels, as
/// "3/12" in place of "3 of 12 reviewed". Buttons read it as they are
/// made, inside [`top_bar`].
pub fn short() -> bool {
    SHORT_NOW.with(|s| s.get())
}

/// Says whether a window this wide shows short labels, and whether the
/// bar takes two rows.
pub fn sizes(width: f32) -> (bool, bool) {
    (width <= SHORT, width <= TWO_ROWS)
}

pub fn top_bar(model: &Entity<Model>, width: f32, pal: Palette, cx: &App) -> Div {
    let (short, two_rows) = sizes(width);
    SHORT_NOW.with(|s| s.set(short));
    let m = model.read(cx);
    let repo = m.repo();
    // In a narrow window the Standard view's tree has them alone: its
    // switch takes the room.
    let totals = m.graph.as_ref().filter(|_| !(short && m.standard.on));
    let totals = totals.map(|g| {
        let n = g.files.len();
        let added: u32 = g.files.iter().map(|f| f.additions).sum();
        let removed: u32 = g.files.iter().map(|f| f.deletions).sum();
        let files = if n == 1 { "file" } else { "files" };
        div()
            .flex()
            .flex_none()
            .gap_2()
            .text_color(pal.muted)
            .child(format!("{n} {files}"))
            .child(div().text_color(pal.added).child(format!("+{added}")))
            .child(div().text_color(pal.removed).child(format!("−{removed}")))
    });
    // What shows: the repo, and what it compares. With several, a chip
    // for each.
    let title = crate::repos::strip::strip(model, pal, cx)
        .map(|s| spot(s, "repos"))
        .unwrap_or_else(|| {
            div()
                .flex()
                .flex_1()
                .min_w(px(160.0))
                .items_center()
                .gap_2()
                .overflow_hidden()
                .child(
                    div()
                        .id("repo-name")
                        .child(crate::home::repo_name(repo.name.clone(), pal))
                        .context_menu({
                            let model = model.clone();
                            move |menu, _, cx| crate::repos::strip::repo_menu(menu, &model, 0, cx)
                        }),
                )
                .child(crate::range::button(model, pal, cx))
        });
    // Everything between the title and ☰. It wraps to a second row when
    // it doesn't fit.
    let rest = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_4()
        .gap_y_2()
        .min_w_0()
        .children(totals)
        .children(crate::standard::button(model, pal, cx).map(|b| spot(b, "standard")))
        .children(crate::standard::sides_button(model, pal, cx).map(|b| spot(b, "sides")))
        .children(crate::grouping::button(model, pal, cx).map(|b| spot(b, "grouping")))
        .children(crate::reading::progress(model, pal, cx))
        .children(crate::github::review::button(model, pal, cx))
        .children(crate::lsp::pill(model, pal, cx))
        // Buttons, one line each.
        .children(crate::summary::button(model, pal, cx))
        .children(crate::comments::button(model, pal, cx))
        .children(crate::live::history_button(model, pal, cx))
        .children(crate::live::reconnecting(model, pal, cx));
    let menu = crate::menu::button(model, pal, cx);
    let bar = div()
        .flex()
        .flex_none()
        .gap_4()
        .px_4()
        .py(px(10.0))
        .bg(pal.surface)
        .border_b_1()
        .border_color(pal.border)
        .text_size(px(14.0))
        .text_color(pal.text);
    if two_rows {
        bar.flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(title.flex_1().min_w_0())
                    .child(menu),
            )
            .child(rest)
    } else {
        // The title and the buttons both give up room, each by its own
        // width, so neither the chips nor the buttons vanish.
        bar.items_center()
            .child(title.flex_auto())
            .child(rest.justify_end().flex_shrink(1.0))
            .child(menu)
    }
}
