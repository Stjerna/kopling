//! The ☰ menu at the top right: actions that don't need a button of
//! their own.
//!
//! Its rows are a list, built each time it opens, in [`entries`]. A
//! feature adds its row there as one line: an [`Item`] that dispatches
//! the feature's action on the tab, like `FindFile`, so the menu needs
//! nothing else from it. Everything else, like the theme, the shortcuts
//! and the tutorial, is in Settings.

use std::rc::Rc;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::keys::{self, Close, FindFile, OpenRepo, OpenSettings, Refresh, ToggleFilters};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::{spot, with_popover};

/// The menu's part of a tab's model.
#[derive(Default)]
pub struct State {
    pub open: bool,
    /// The row the keys are on, among the rows that can be picked. The
    /// first when it opens.
    pub lit: usize,
}

/// One row of the menu.
pub enum Entry {
    Item(Item),
    /// A line between groups of rows.
    Divider,
}

/// A row: its words, and the action it dispatches on the tab.
pub struct Item {
    /// Its spot, as `menu:NAME`.
    pub name: &'static str,
    pub label: String,
    /// A count after the label, like Filters' "3 files faded".
    pub count: Option<String>,
    /// The id of the action whose key shows on the right, like
    /// `find-file`.
    pub key: Option<&'static str>,
    /// Its note on hover.
    pub title: Option<String>,
    /// Grayed out, and does nothing.
    pub disabled: bool,
    pub action: Rc<dyn Fn() -> Box<dyn Action>>,
}

/// A row that dispatches `action`.
pub fn item<A: Action + Clone>(name: &'static str, label: impl Into<String>, action: A) -> Item {
    Item {
        name,
        label: label.into(),
        count: None,
        key: None,
        title: None,
        disabled: false,
        action: Rc::new(move || action.boxed_clone()),
    }
}

impl Item {
    pub fn key(mut self, id: &'static str) -> Self {
        self.key = Some(id);
        self
    }

    pub fn count(mut self, count: Option<String>) -> Self {
        self.count = count;
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The rows, in order. One line per row.
pub fn entries(m: &Model) -> Vec<Entry> {
    let mut rows = Vec::new();
    let files = m.graph.as_ref().is_some_and(|g| !g.files.is_empty());
    if files {
        rows.push(Entry::Item(
            item("find", "Find a file…", FindFile).key("find-file"),
        ));
        rows.push(Entry::Item(
            item("filters", "Filters", ToggleFilters)
                .key("toggle-filters")
                .count(m.filtered_label())
                .title("Filter what the canvas shows"),
        ));
        let (label, note) = m.lock_label();
        rows.push(Entry::Item(
            item("lock", label, crate::moving::ToggleLock).title(note),
        ));
        rows.push(Entry::Divider);
    }
    let loading = m.is_loading();
    rows.push(Entry::Item(
        item(
            "refresh",
            if loading { "Loading…" } else { "Refresh" },
            Refresh,
        )
        .disabled(loading),
    ));
    rows.push(Entry::Item(
        // A canvas of several repos adds to itself.
        item(
            "open-repo",
            if m.several() {
                "Add a repo…"
            } else {
                "Open another repo…"
            },
            OpenRepo,
        )
        .key("open-repo"),
    ));
    rows.push(Entry::Item(item("settings", "Settings…", OpenSettings)));
    rows
}

impl Model {
    pub fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        self.menu.open = !self.menu.open;
        self.menu.lit = 0;
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.open {
            self.menu.open = false;
            cx.notify();
        }
    }
}

/// Esc closes the menu, and nothing else, while it is open.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>, cx: &App) -> E {
    if !model.read(cx).menu.open {
        return el;
    }
    let keyed = model.clone();
    let el = el.on_action(keys::on(model, |m, _: &Close, _, cx| m.close_menu(cx)));
    // Up, Down and Tab move through the rows; Enter picks one.
    crate::widgets::menu_keys(el, move |key, window, cx| {
        let items: Vec<Item> = entries(keyed.read(cx))
            .into_iter()
            .filter_map(|e| match e {
                Entry::Item(it) if !it.disabled => Some(it),
                _ => None,
            })
            .collect();
        let at = key.moved(keyed.read(cx).menu.lit, items.len());
        if key == crate::widgets::MenuKey::Pick {
            if let Some(it) = items.get(at) {
                keyed.update(cx, |m, cx| m.close_menu(cx));
                window.dispatch_action((it.action)(), cx);
            }
            return;
        }
        keyed.update(cx, |m, cx| {
            m.menu.lit = at;
            cx.notify();
        });
    })
}

/// The ☰ button, and the menu under it while open.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> Div {
    let open = model.read(cx).menu.open;
    let toggle = model.clone();
    let bars = svg()
        .path("icons/menu.svg")
        .size(px(18.0))
        .text_color(if open { pal.text } else { pal.muted });
    let icon = div()
        .id("menu")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .when(open, |el| el.bg(pal.surface_2))
        .hover(|el| el.bg(pal.surface_2))
        .child(bars)
        .tooltip(|window, cx| Tooltip::new("Menu").build(window, cx))
        .on_click(move |_, _, cx| toggle.update(cx, |m, cx| m.toggle_menu(cx)));
    let close = model.clone();
    with_popover(
        spot(icon, "menu"),
        open.then(|| popover(model, pal, cx)),
        move |cx| close.update(cx, |m, cx| m.close_menu(cx)),
    )
}

/// The open menu.
fn popover(model: &Entity<Model>, pal: Palette, cx: &App) -> Div {
    let lit = model.read(cx).menu.lit;
    let mut n = 0;
    let rows = entries(model.read(cx))
        .into_iter()
        .map(|entry| match entry {
            Entry::Divider => div()
                .h(px(1.0))
                .mx(px(6.0))
                .my_1()
                .bg(pal.border)
                .into_any_element(),
            Entry::Item(it) => {
                let on = !it.disabled && n == lit;
                n += usize::from(!it.disabled);
                row(model, it, on, pal, cx).into_any_element()
            }
        });
    div()
        .absolute()
        .top(px(40.0))
        .right_0()
        .min_w(px(220.0))
        .p_1()
        .flex()
        .flex_col()
        .rounded(px(8.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .shadow_lg()
        .text_size(px(14.0))
        .text_color(pal.text)
        // The canvas under it gets no clicks.
        .occlude()
        .children(rows)
}

/// One row: the label, its count, and its key on the right.
/// `lit`: the keys are on it.
fn row(model: &Entity<Model>, it: Item, lit: bool, pal: Palette, cx: &App) -> impl IntoElement {
    let count = it.count.map(|c| {
        div()
            .ml_2()
            .px(px(5.0))
            .rounded_full()
            .bg(pal.surface_2)
            .text_size(px(11.0))
            .text_color(pal.muted)
            .child(c)
    });
    let key = it.key.and_then(|id| key_cap(id, cx)).map(|k| {
        div()
            .flex_none()
            .px(px(6.0))
            .rounded(px(4.0))
            .border_1()
            .border_b_2()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_size(px(12.0))
            .child(k)
    });
    let model = model.clone();
    let action = it.action.clone();
    let title = it.title.clone();
    spot(
        div()
            .id(it.name)
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .when(it.disabled, |el| el.text_color(pal.muted))
            .when(lit, |el| el.bg(pal.surface_2))
            .when(!it.disabled, |el| {
                el.cursor_pointer()
                    .hover(|el| el.bg(pal.surface_2))
                    .on_click(move |_, window, cx| {
                        model.update(cx, |m, cx| m.close_menu(cx));
                        window.dispatch_action(action(), cx);
                    })
            })
            .when_some(title, |el, title| {
                el.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
            })
            .child(div().flex().items_center().child(it.label).children(count))
            .children(key),
        format!("menu:{}", it.name),
    )
}

/// How the first key of the action `id` looks now, like `/` or `F`:
/// yours, from Settings. None when it is off.
fn key_cap(id: &str, cx: &App) -> Option<String> {
    Some(crate::shortcuts::label(cx, id)).filter(|k| !k.is_empty())
}
