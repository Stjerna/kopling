//! Small pieces the Settings sections share, drawn: buttons, hints,
//! errors, a field's box, the list of mistakes, and the line that names
//! a section's file.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::Slot;
use super::data::ConfigFile;
use crate::api;
use crate::theme::Palette;
use crate::widgets::spot;

/// A tooltip that says `text`.
pub fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| Tooltip::new(text).build(window, cx)
}

/// How a button looks: `.button`, `.button-primary` or `.button-small`.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Primary,
    Small,
}

/// A button. `on` false greys it out and takes no clicks: add the click
/// only `.when(on, …)`.
pub fn button(
    name: impl Into<SharedString>,
    label: impl IntoElement,
    look: Look,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    let name = name.into();
    let (bg, border, text) = match look {
        Look::Primary => (pal.accent, pal.accent, pal.surface),
        _ => (pal.surface_2, pal.border, pal.text),
    };
    spot(
        div()
            .id(name.clone())
            .flex_none()
            .map(|el| match look {
                Look::Small => el.px_2().py(px(2.0)).text_size(px(12.0)),
                _ => el.px(px(14.0)).py(px(5.0)),
            })
            .rounded(px(6.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(text)
            .when(!on, |el| el.opacity(0.5))
            .when(on, |el| {
                el.cursor_pointer().hover(move |el| match look {
                    Look::Primary => el.opacity(0.9),
                    _ => el.border_color(pal.accent),
                })
            })
            .child(label),
        name,
    )
}

/// Puts the Ctrl+Enter key (⌘ on a Mac, as `Enter`'s `secondary`) in
/// a button, after its label, small and dimmed in the button's own
/// colour.
pub fn with_enter_key(button: Stateful<Div>) -> Stateful<Div> {
    button
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(11.0))
                .opacity(0.7)
                .child(if crate::keys::MAC {
                    "⌘↵"
                } else {
                    "Ctrl+↵"
                }),
        )
}

/// A link-like button, as `.filter-link`.
pub fn link(name: impl Into<SharedString>, label: &'static str, pal: Palette) -> Stateful<Div> {
    let name = name.into();
    spot(
        div()
            .id(name.clone())
            .flex_none()
            .text_color(pal.accent)
            .cursor_pointer()
            .hover(|el| el.underline())
            .child(label),
        name,
    )
}

/// Quiet text, as `.hint`.
pub fn hint(text: impl Into<SharedString>, pal: Palette) -> Div {
    div()
        .text_size(px(13.0))
        .text_color(pal.muted)
        .child(text.into())
}

/// Why something failed, as `.editor-error`.
pub fn error(text: impl Into<SharedString>, pal: Palette) -> Div {
    div()
        .text_size(px(13.0))
        .text_color(pal.removed)
        .child(text.into())
}

/// "Saved", or "No mistakes found.".
pub fn good(text: &'static str, pal: Palette) -> Div {
    div().text_size(px(13.0)).text_color(pal.added).child(text)
}

/// The box a text field is drawn in, as `.editor-command`.
pub fn field(pal: Palette, mono: SharedString) -> Div {
    div()
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface_2)
        .px_1()
        .font_family(mono)
        .text_size(px(13.0))
}

/// What is wrong in a file, one line each, as `.theme-problems`.
pub fn problems(lines: &[String], pal: Palette) -> Option<Div> {
    (!lines.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pl_4()
            .text_size(px(13.0))
            .text_color(pal.removed)
            .children(lines.iter().map(|l| div().child(format!("• {l}"))))
    })
}

/// A section with parts of its own, `top`, over its plain settings.
pub fn with_plain(top: Div, plain: AnyView) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(top)
        .child(div().flex_1().min_h_0().child(plain))
}

/// A heading inside a section, as `.theme-panel h3`.
pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// Where a section's file is, with **Open in editor**, as `FileLine`.
/// `error` is why opening failed, if it did; `on_error` sets it.
#[allow(clippy::too_many_arguments)]
pub fn file_line(
    slot: &Slot,
    path: &str,
    file: ConfigFile,
    label: &'static str,
    error_text: Option<String>,
    on_error: impl Fn(Option<String>, &mut App) + 'static,
    pal: Palette,
    mono: SharedString,
) -> Div {
    let server = slot.server.clone();
    let on_error = std::rc::Rc::new(on_error);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .mt_1()
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child(label)
                .child(
                    div()
                        .font_family(mono)
                        .text_color(pal.text)
                        .child(path.to_string()),
                ),
        )
        .child(
            button(
                format!("open-file:{}", file.id()),
                "Open in editor",
                Look::Small,
                true,
                pal,
            )
            .on_click(move |_, _, cx| {
                let server = server.clone();
                let on_error = on_error.clone();
                let work =
                    cx.background_spawn(async move { api::settings::open_file(&server, file) });
                cx.spawn(async move |cx| {
                    let said = work.await.err().map(|e| format!("{e:#}"));
                    cx.update(|cx| on_error(said, cx));
                })
                .detach();
            }),
        )
        .children(error_text.map(|e| error(e, pal)))
}
