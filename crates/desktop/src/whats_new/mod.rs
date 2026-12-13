//! "What's new": the changelog. Once after an update it shows by itself,
//! over the whole window; closing it waits for the next update. Every
//! release's changes are in Settings › What's new.
//!
//! - [`data`]: what `/api/whats-new` answers (no GPUI).

pub mod data;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::server::Server;
use crate::text::{self, Block};
use crate::theme::Palette;
use crate::widgets::{OnClick, dialog};
use data::Section;

/// The sections not seen yet, read off the main thread. Empty when there
/// is nothing new, or when the server can't say.
pub fn unseen(server: &Server, cx: &App) -> Task<Vec<Section>> {
    let server = server.clone();
    cx.background_spawn(async move { api::whats_new::get(&server, false).unwrap_or_default() })
}

/// Remembers that the user saw them, so they wait for the next update.
pub fn seen(server: &Server, cx: &App) {
    let server = server.clone();
    cx.background_spawn(async move {
        if let Err(e) = api::whats_new::seen(&server) {
            kopling_log::warn!("couldn't save that What's new was seen: {e:#}");
        }
    })
    .detach();
}

/// The dialog after an update: 600 wide, and as tall as 720 or the
/// window.
pub fn dialog_of(
    sections: &[Section],
    pal: Palette,
    on_close: OnClick,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let tall = (window.viewport_size().height.as_f32() * 0.8).min(720.0) - 60.0;
    let body = div()
        .id("whats-new")
        .max_h(px(tall))
        .overflow_y_scroll()
        .child(changelog(sections, pal, window, cx));
    dialog("What's new", 600.0, pal, on_close, body)
}

/// Changelog sections, newest first.
pub fn changelog(sections: &[Section], pal: Palette, window: &Window, cx: &App) -> Div {
    let look = text::draw::Look {
        pal,
        mono: cx.theme().mono_font_family.clone(),
        size: px(14.0),
        on_link: None,
    };
    let base = window.text_style().font();
    div()
        .px_4()
        .pb_4()
        .flex()
        .flex_col()
        .text_size(px(14.0))
        .line_height(relative(1.5))
        .children(sections.iter().enumerate().map(|(i, s)| {
            let blocks = text::markdown(&s.body);
            div()
                .when(i > 0, |el| {
                    el.mt_4().pt_2().border_t_1().border_color(pal.border)
                })
                .child(
                    div()
                        .mt_2()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::BOLD)
                        .child(s.version.clone()),
                )
                .children(
                    blocks
                        .iter()
                        .enumerate()
                        .map(|(j, b)| block((i << 16) | j, b, &base, &look)),
                )
        }))
}

/// One block: a heading like "Added" in small capitals, a list item
/// with its marker hanging, a paragraph, or code.
fn block(at: usize, b: &Block, base: &Font, look: &text::draw::Look) -> AnyElement {
    let pal = look.pal;
    match b {
        Block::Space => div().h(px(6.0)).into_any_element(),
        Block::Text {
            spans,
            heading: true,
            ..
        } => {
            let words: String = spans.iter().map(|s| s.text.as_str()).collect();
            div()
                .mt_2()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.muted)
                .child(words.clone())
                .into_any_element()
        }
        Block::Text {
            spans,
            marker: Some(marker),
            ..
        } => {
            let item = Block::Text {
                spans: spans.clone(),
                heading: false,
                marker: None,
            };
            div()
                .mt(px(6.0))
                .flex()
                .child(
                    div()
                        .flex_none()
                        .w(px(20.0))
                        .text_color(pal.muted)
                        .child(marker.clone()),
                )
                .child(div().flex_1().min_w_0().child(text::draw::flowing(
                    ("whats-new", at),
                    &[item],
                    base,
                    look,
                )))
                .into_any_element()
        }
        b => div()
            .child(text::draw::flowing(
                ("whats-new", at),
                std::slice::from_ref(b),
                base,
                look,
            ))
            .into_any_element(),
    }
}
