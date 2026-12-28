//! Small pieces every feature uses: toolbar and top bar buttons, menus
//! and toasts. Plain functions that return elements.
//!
//! - [`button`]: the top bar's `.button`.
//! - [`toggles`]: a row of `.toggle`s, one on, like Flow, Folders, Diff.
//! - [`panel_header`]: a side panel's title and its ×.
//! - [`dialog`]: a dialog over the tab, with a header, that Esc closes.
//! - [`toast`]: a note at the bottom, with its ×.
//! - [`steady`]: a label that changes, in a button that keeps its width.
//! - [`skeleton`]: lines that shimmer while something loads.
//! - [`spot`]: names a place for `shot`'s `tap:NAME`.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::theme::Palette;

/// What a click does: given the window and the app.
pub type OnClick = Box<dyn Fn(&mut Window, &mut App) + 'static>;

/// A button with a label, like Refresh. `name` is its id and its spot.
pub fn button(name: &'static str, label: impl Into<SharedString>, pal: Palette) -> Stateful<Div> {
    spot(
        div()
            .id(name)
            .flex()
            .flex_none()
            .items_center()
            .px(px(14.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_color(pal.text)
            .text_size(px(14.0))
            .cursor_pointer()
            .hover(|el| el.border_color(pal.accent))
            .child(label.into()),
        name,
    )
}

/// A label whose words change, like Save to Saving…: as wide as the
/// widest of `now` and `others`, so its button keeps its width.
pub fn steady(now: impl Into<SharedString>, others: &[&'static str]) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .child(now.into())
        .children(
            others
                .iter()
                .map(|l| div().h(px(0.0)).overflow_hidden().invisible().child(*l)),
        )
}

/// What a page shows while it loads: lines that shimmer, each this share
/// of the width.
pub fn skeleton(name: &str, widths: &[f32], pal: Palette) -> Div {
    let (low, high) = (pal.surface_2, pal.border);
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(widths.iter().enumerate().map(|(i, w)| {
            div()
                .h(px(10.0))
                .w(relative(*w))
                .rounded(px(4.0))
                .bg(low)
                .with_animation(
                    SharedString::from(format!("{name}:{i}")),
                    Animation::new(std::time::Duration::from_millis(1400))
                        .repeat()
                        .with_easing(pulsating_between(0.0, 1.0)),
                    move |el, t| el.bg(low.blend(high.opacity(t))),
                )
        }))
}

/// A row of toggles, the one at `on` lit. `on_pick` gets the index of
/// the one clicked. Each is a spot, named `NAME:INDEX`.
pub fn toggles(
    name: &'static str,
    labels: &[&'static str],
    on: usize,
    pal: Palette,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    toggles_noted(name, labels, &[], on, pal, on_pick)
}

/// [`toggles`], each with a note, as `(words, action)`: the note ends
/// with the action's key, as [`note`] does.
pub fn toggles_noted(
    name: &'static str,
    labels: &[&'static str],
    notes: &[(&'static str, &'static str)],
    on: usize,
    pal: Palette,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let on_pick = std::rc::Rc::new(on_pick);
    div()
        .flex()
        .flex_none()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(pal.border)
        .children(labels.iter().enumerate().map(|(i, label)| {
            let pick = on_pick.clone();
            let lit = i == on;
            spot(
                div()
                    .id((name, i))
                    .px(px(12.0))
                    .py(px(3.0))
                    .rounded_full()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .when(lit, |el| {
                        el.bg(pal.accent.opacity(0.14)).text_color(pal.text)
                    })
                    .when(!lit, |el| {
                        el.text_color(pal.muted).hover(|el| el.text_color(pal.text))
                    })
                    .when_some(notes.get(i), |el, &(words, action)| {
                        el.tooltip(note(words, action))
                    })
                    .child(*label)
                    .on_click(move |_, window, cx| pick(i, window, cx)),
                format!("{name}:{i}"),
            )
        }))
}

/// A hover note that says `words`, then the key of `action` in the
/// user's keys, like "Close (F)". An empty `action` adds no key. The key
/// is read when the note shows, so a changed key shows at once.
pub fn note(
    words: impl Into<SharedString>,
    action: &'static str,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let words: SharedString = words.into();
    move |window, cx| {
        let hint = if action.is_empty() {
            String::new()
        } else {
            crate::shortcuts::hint(cx, action)
        };
        gpui_kit::component::tooltip::Tooltip::new(format!("{words}{hint}")).build(window, cx)
    }
}

/// A key that moves through a menu's rows or picks one, as Tab and
/// Enter do in menus, and the arrows too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuKey {
    Next,
    Back,
    Pick,
}

impl MenuKey {
    /// The menu key `key` is (`down`, `shift-tab`, `enter`), if any.
    pub fn of(key: &Keystroke) -> Option<MenuKey> {
        let m = &key.modifiers;
        if m.control || m.alt || m.platform {
            return None;
        }
        match (key.key.as_str(), m.shift) {
            ("down", _) | ("tab", false) => Some(MenuKey::Next),
            ("up", _) | ("tab", true) => Some(MenuKey::Back),
            ("enter", _) | ("space", _) => Some(MenuKey::Pick),
            _ => None,
        }
    }

    /// The row lit after this key, of `n` rows, from `at`. Wraps round.
    pub fn moved(self, at: usize, n: usize) -> usize {
        match (self, n) {
            (_, 0) => 0,
            (MenuKey::Next, n) => (at + 1) % n,
            (MenuKey::Back, n) => (at + n - 1) % n,
            (MenuKey::Pick, n) => at.min(n - 1),
        }
    }
}

/// Gives a menu's keys to `on_key` while it is open: Tab and Enter as
/// keys, and the arrows, which are bound to pan or scroll, as actions
/// taken before those.
pub fn menu_keys<E: InteractiveElement>(
    el: E,
    on_key: impl Fn(MenuKey, &mut Window, &mut App) + 'static,
) -> E {
    use crate::keys::{PanDown, PanUp, ScrollDown, ScrollUp};
    let on_key = std::rc::Rc::new(on_key);
    let (a, b, c, d) = (
        on_key.clone(),
        on_key.clone(),
        on_key.clone(),
        on_key.clone(),
    );
    el.capture_key_down(move |e: &KeyDownEvent, window, cx| {
        if let Some(key) = MenuKey::of(&e.keystroke) {
            cx.stop_propagation();
            on_key(key, window, cx);
        }
    })
    .capture_action(move |_: &PanDown, window, cx| {
        cx.stop_propagation();
        a(MenuKey::Next, window, cx)
    })
    .capture_action(move |_: &ScrollDown, window, cx| {
        cx.stop_propagation();
        b(MenuKey::Next, window, cx)
    })
    .capture_action(move |_: &PanUp, window, cx| {
        cx.stop_propagation();
        c(MenuKey::Back, window, cx)
    })
    .capture_action(move |_: &ScrollUp, window, cx| {
        cx.stop_propagation();
        d(MenuKey::Back, window, cx)
    })
}

/// The × that closes a panel, a dialog or a toast.
pub fn close_button(name: &'static str, pal: Palette, on_close: OnClick) -> Stateful<Div> {
    spot(
        div()
            .id(name)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.0))
            .rounded(px(6.0))
            .text_color(pal.muted)
            .cursor_pointer()
            .hover(|el| el.bg(pal.surface_2).text_color(pal.text))
            .child("✕")
            .on_click(move |_, window, cx| on_close(window, cx)),
        name,
    )
}

/// A side panel's header: its title, and the × that closes it. `name`
/// names the ×'s spot, like `close-filters`.
pub fn panel_header(
    name: &'static str,
    title: impl Into<SharedString>,
    pal: Palette,
    on_close: OnClick,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_4()
        .pl_4()
        .pr_3()
        .pt(px(10.0))
        .pb_1()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(16.0))
                .font_weight(FontWeight::BOLD)
                .text_color(pal.text)
                .child(title.into()),
        )
        .child(close_button(name, pal, on_close).tooltip(close_note(name)))
}

/// The note on a panel's ×: the key that opens and closes the panel, or
/// Esc for a dialog.
fn close_note(name: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    match name {
        "close-filters" => note("Close", "toggle-filters"),
        "close-comments" => note("Close", "toggle-comments"),
        "close-summary" => note("Close", "toggle-summary"),
        "close-history" => note("Close", "toggle-history"),
        _ => note("Close (Esc)", ""),
    }
}

/// A dialog over the whole tab: a dim backdrop, and a card `width` wide
/// with `title`, its ×, and `body`. A click on the backdrop closes it,
/// as does Esc (the tab's `Close`).
pub fn dialog(
    title: impl Into<SharedString>,
    width: f32,
    pal: Palette,
    on_close: OnClick,
    body: impl IntoElement,
) -> Stateful<Div> {
    let on_close = std::rc::Rc::new(on_close);
    let backdrop = on_close.clone();
    div()
        .id("dialog-backdrop")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui_kit::black().opacity(0.25))
        // The wheel and the mouse stop here: the canvas under it stays put.
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| backdrop(window, cx))
        .child(
            div()
                .id("dialog")
                .flex()
                .flex_col()
                .w(px(width))
                .max_w(relative(0.96))
                .max_h(relative(0.9))
                .pb_3()
                .rounded(px(10.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.surface)
                .text_color(pal.text)
                .text_size(px(14.0))
                .shadow_lg()
                .overflow_hidden()
                // A click inside isn't a click on the backdrop.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(panel_header(
                    "close-dialog",
                    title,
                    pal,
                    Box::new(move |w, cx| on_close(w, cx)),
                ))
                .child(body),
        )
}

/// A note at the bottom of the tab, with a dot and a ×: a toast. `name`
/// names the ×'s spot.
pub fn toast(
    name: &'static str,
    dot: Hsla,
    pal: Palette,
    on_close: OnClick,
    body: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .max_w(px(640.0))
        .pl(px(14.0))
        .pr_2()
        .py_2()
        .rounded(px(10.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .text_color(pal.text)
        .text_size(px(14.0))
        .shadow_lg()
        .child(div().flex_none().size(px(8.0)).rounded_full().bg(dot))
        .child(div().flex_1().min_w_0().child(body))
        .child(close_button(name, pal, on_close))
}

thread_local! {
    static SPOTS: RefCell<HashMap<SharedString, Bounds<Pixels>>> = RefCell::new(HashMap::new());
}

/// Names `el`'s place in the window, for `shot`'s `tap:NAME`. Only
/// `shot` builds record it, and a running tour the spots it points at
/// (`tutorial::wants`): else the app pays nothing.
pub fn spot<E: ParentElement>(el: E, name: impl Into<SharedString>) -> E {
    let name = name.into();
    let tour = crate::tutorial::wants(&name);
    if !cfg!(feature = "shot") && !tour {
        return el;
    }
    el.child(
        canvas(
            move |bounds, _, _| {
                #[cfg(feature = "shot")]
                SPOTS.with(|s| s.borrow_mut().insert(name.clone(), bounds));
                if tour {
                    crate::tutorial::seen(&name, bounds);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// Where the spot called `name` was last drawn. A cached view, like the
/// diff panel, doesn't draw its spots again until it changes, so a spot
/// stays known after it went away: tap only what shows.
pub fn spot_at(name: &str) -> Option<Bounds<Pixels>> {
    SPOTS.with(|s| s.borrow().get(name).copied())
}

/// A button with `popover` under it while it shows, like the ☰ menu: a
/// mouse down anywhere but on the two calls `on_out`. The popover is
/// drawn last, over everything, and is `absolute` from the button's
/// box.
pub fn with_popover(
    button: impl IntoElement,
    popover: Option<Div>,
    on_out: impl Fn(&mut App) + 'static,
) -> Div {
    let slot = div().relative().flex_none().child(button);
    let Some(popover) = popover else {
        return slot;
    };
    // The button's box, from the last paint.
    let at = std::rc::Rc::new(std::cell::Cell::new(None::<Bounds<Pixels>>));
    let seen = at.clone();
    slot.child(
        canvas(move |bounds, _, _| seen.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .inset_0(),
    )
    .child(
        deferred(popover.on_mouse_down_out(move |e, _, cx| {
            if !at.get().is_some_and(|b| b.contains(&e.position)) {
                on_out(cx);
            }
        }))
        .with_priority(1),
    )
}

/// A small square button with an icon, as in the file panel's header:
/// `icon` is its path in the app's icons (`crate::icons`), drawn in
/// `color`. Its note says what it does.
pub fn icon_button(
    id: &'static str,
    icon: &'static str,
    color: Hsla,
    pal: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
        .cursor_pointer()
        .hover(|el| el.border_color(color).bg(pal.surface_2))
        .child(svg().path(icon).size(px(15.0)).text_color(color))
}

/// A list that scrolls keeps the mouse wheel, so the page behind it
/// stays put. GPUI scrolls both: it hands the wheel on to every
/// scrolling element under the mouse.
pub fn keep_wheel(list: UniformList, handle: &UniformListScrollHandle) -> UniformList {
    let handle = handle.clone();
    list.on_scroll(move |_, _, cx| {
        if handle.is_scrollable() {
            cx.stop_propagation();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::MenuKey;

    #[test]
    fn menu_keys_wrap_round() {
        assert_eq!(MenuKey::Next.moved(2, 3), 0);
        assert_eq!(MenuKey::Back.moved(0, 3), 2);
        assert_eq!(MenuKey::Next.moved(0, 0), 0);
        assert_eq!(MenuKey::Pick.moved(5, 3), 2);
    }
}
