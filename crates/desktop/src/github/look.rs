//! Small pieces the GitHub dialogs and lists share: the form, its
//! buttons row, an error box, a label, a text field's box, a pill.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

use super::data::Checks;
use crate::settings::look::{self, Look};
use crate::theme::Palette;

pub use look::hint;

/// A dialog's body, as `.git-form`.
pub fn form() -> Div {
    div().flex().flex_col().gap(px(10.0)).px_4().pt_1()
}

/// The buttons at the bottom, on the right, as `.git-actions`.
pub fn actions() -> Div {
    div().flex().items_center().justify_end().gap_2().pt_1()
}

/// A button, as `.button`; `primary` is `.button-primary`. `on` false
/// greys it out: add the click only `.when(on, …)`.
pub fn button(
    name: impl Into<SharedString>,
    label: impl Into<SharedString>,
    primary: bool,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    let look = if primary { Look::Primary } else { Look::Plain };
    look::button(name, label, look, on, pal)
}

/// A small button, as `.button-small`.
pub fn small_button(
    name: impl Into<SharedString>,
    label: impl Into<SharedString>,
    pal: Palette,
) -> Stateful<Div> {
    look::button(name, label, Look::Small, true, pal)
}

/// Why something failed, as `.git-error`: red on a red ground.
pub fn error(text: impl Into<SharedString>, pal: Palette) -> Div {
    div()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(6.0))
        .bg(pal.removed_bg)
        .text_color(pal.removed)
        .child(text.into())
}

/// A field's title, as `.git-label`.
pub fn label(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// The box a text field is drawn in, as `.git-message`.
pub fn field(pal: Palette) -> Div {
    div()
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.bg)
        .px_1()
}

/// A dashed pill, as `.pr-draft`: Draft, Private, Fork.
pub fn pill(text: &'static str, pal: Palette) -> Div {
    div()
        .flex_none()
        .px(px(6.0))
        .rounded(px(10.0))
        .border_1()
        .border_dashed()
        .border_color(pal.border)
        .text_color(pal.muted)
        .text_size(px(11.0))
        .child(text)
}

/// The green tick before a login, as `.github-ok`.
pub fn tick(pal: Palette) -> Div {
    div()
        .flex_none()
        .text_color(pal.added)
        .font_weight(FontWeight::SEMIBOLD)
        .child("✓")
}

/// A dot for how a pull request's CI checks stand, with a tooltip.
/// None when it has no checks.
pub fn checks_dot(
    name: impl Into<SharedString>,
    checks: Checks,
    pal: Palette,
) -> Option<Stateful<Div>> {
    let (colour, text) = match checks {
        Checks::Passing => (pal.added, "Checks pass"),
        Checks::Failing => (pal.removed, "Checks fail"),
        Checks::Running => (pal.modified, "Checks running"),
        Checks::None => return None,
    };
    Some(
        div()
            .id(name.into())
            .flex_none()
            .size(px(8.0))
            .rounded_full()
            .bg(colour)
            .tooltip(move |window, cx| Tooltip::new(text).build(window, cx)),
    )
}

/// The menu a right-click on a pull request opens: open it or its
/// checks on GitHub, copy its link or its branch name.
pub fn pr_menu(
    menu: PopupMenu,
    host: crate::hosts::HostKind,
    url: &str,
    head: &str,
    checks: Checks,
) -> PopupMenu {
    let menu = menu.link(format!("Open on {}", host.name()), url.to_string());
    let checks_page = match host {
        crate::hosts::HostKind::GitHub => format!("{url}/checks"),
        crate::hosts::HostKind::GitLab => format!("{url}/pipelines"),
    };
    let menu = match checks {
        Checks::None => menu,
        _ => menu.link("Open checks", checks_page),
    };
    let link = url.to_string();
    let menu = menu
        .separator()
        .item(PopupMenuItem::new("Copy link").on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
        }));
    if head.is_empty() {
        return menu;
    }
    let branch = head.to_string();
    menu.item(
        PopupMenuItem::new("Copy branch name").on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(branch.clone()));
        }),
    )
}

/// Text with `code` in the code font: one text that wraps as a whole.
pub fn rich(text: &str, pal: Palette, cx: &App) -> StyledText {
    spans(crate::text::code_spans(text), pal, cx)
}

/// Text with `code` and **bold**, as kopling's own words use them.
pub fn strong(text: &str, pal: Palette, cx: &App) -> StyledText {
    spans(crate::text::inline(text), pal, cx)
}

fn spans(spans: Vec<crate::text::Span>, pal: Palette, cx: &App) -> StyledText {
    let blocks = [crate::text::Block::Text {
        spans,
        heading: false,
        marker: None,
    }];
    let base = font(cx.theme().font_family.clone());
    let look = crate::text::draw::Look {
        pal,
        mono: cx.theme().mono_font_family.clone(),
        size: px(14.0),
        on_link: None,
    };
    // Titles in rows you click: not selectable, so a click stays a click.
    crate::text::draw::flowing_styled(&blocks, &base, &look, false)
}
