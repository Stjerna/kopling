//! The Standard view: the change as one long page, no canvas. A file
//! tree on the left; on the right every file's diff, one after another,
//! each with the file panel's code, ⌘+click, comments and notes.
//!
//! The switch **Standard | Canvas** in the top bar, or **V**, picks it.
//! The pick is kept in the saved view, so new tabs open the same way.
//!
//! - [`logic`]: the tree, the order, where each file sits. No GPUI.
//! - [`page`]: the page, drawn.

pub mod logic;
pub mod page;
pub mod settings;

use std::rc::Rc;

use gpui_kit::*;

use crate::api::view::SavedView;
use crate::diff::links::{Definition, Jump};
use crate::graph::DiffRange;
use crate::keys::{self, ToggleStandard};
use crate::repo::model::Model;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::toggles_noted;
use logic::Order;

/// Where a file of the page, or a panel, wants to go.
#[derive(Clone, Debug)]
pub enum Go {
    /// To lines of a changed file, or its top when there are none.
    Jump(Jump),
    /// To a file outside the change, where ⌘+click found a name: it
    /// opens as a file of its own on the page. `repo`, `key` and `range`
    /// are those of the file it came from.
    Visit {
        def: Definition,
        repo: String,
        key: String,
        range: DiffRange,
    },
}

/// Takes a [`Go`] to the page.
pub type Router = Rc<dyn Fn(Go, &mut App)>;

/// The Standard view's share of a tab's model.
pub struct State {
    /// The page shows, not the canvas.
    pub on: bool,
    /// Old and new code side by side, where the page has room for it.
    pub side_by_side: bool,
    /// Takes jumps to the page, once it is made.
    pub router: Option<Router>,
    /// The files on the page, in its order: **N** and **P** walk it.
    pub files: Vec<String>,
}

impl State {
    pub fn new(cx: &App) -> State {
        State {
            on: crate::saved_view::standard(cx),
            side_by_side: crate::saved_view::side_by_side(cx),
            router: None,
            files: Vec::new(),
        }
    }
}

impl Model {
    /// Shows the page, or the canvas, and keeps the pick for new tabs.
    pub fn set_standard(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.standard.on == on {
            return;
        }
        self.standard.on = on;
        let change = SavedView {
            standard: Some(on),
            ..SavedView::default()
        };
        crate::saved_view::save_flag(&self.server.clone(), change, cx);
        cx.notify();
    }

    pub fn toggle_standard(&mut self, cx: &mut Context<Self>) {
        self.set_standard(!self.standard.on, cx);
    }

    pub fn toggle_side_by_side(&mut self, cx: &mut Context<Self>) {
        self.set_side_by_side(!self.standard.side_by_side, cx);
    }

    /// Shows old and new code side by side, or in one column, and keeps
    /// the pick for new tabs.
    pub fn set_side_by_side(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.standard.side_by_side == on {
            return;
        }
        self.standard.side_by_side = on;
        let change = SavedView {
            side_by_side: Some(on),
            ..SavedView::default()
        };
        crate::saved_view::save_flag(&self.server.clone(), change, cx);
        cx.notify();
    }
}

/// Puts every page's files in `order`, and keeps it. Settings sets it.
pub fn set_file_order(server: &Server, order: Order, cx: &mut App) {
    let change = SavedView {
        file_order: Some(order.key().to_string()),
        ..SavedView::default()
    };
    crate::saved_view::save_flag(server, change, cx);
    cx.refresh_windows();
}

/// **Standard | Canvas**, for the top bar. None while there are no
/// files. Each is a spot: `standard:0` and `standard:1`.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<Div> {
    let m = model.read(cx);
    if m.graph.as_ref()?.files.is_empty() {
        return None;
    }
    let on = if m.standard.on { 0 } else { 1 };
    let model = model.clone();
    let notes = [
        ("Every file's changes on one long page", "toggle-standard"),
        (
            "The files as cards, with their dependencies",
            "toggle-standard",
        ),
    ];
    Some(toggles_noted(
        "standard",
        &["Standard", "Canvas"],
        &notes,
        on,
        pal,
        move |i, _, cx| model.update(cx, |m, cx| m.set_standard(i == 0, cx)),
    ))
}

/// **Unified | Side by side**, for the top bar, while the page shows.
/// Each is a spot: `side-by-side:0` and `side-by-side:1`.
pub fn sides_button(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<Div> {
    let m = model.read(cx);
    if !m.standard.on || m.graph.as_ref()?.files.is_empty() {
        return None;
    }
    let on = usize::from(m.standard.side_by_side);
    let model = model.clone();
    let labels = match crate::repo::top_bar::short() {
        true => ["Unified", "Split"],
        false => ["Unified", "Side by side"],
    };
    let notes = [
        ("Old and new code in one column", "group-by"),
        (
            "Old code on the left, new code on the right. In a narrow window it stays one column",
            "group-by",
        ),
    ];
    Some(toggles_noted(
        "side-by-side",
        &labels,
        &notes,
        on,
        pal,
        move |i, _, cx| model.update(cx, |m, cx| m.set_side_by_side(i == 1, cx)),
    ))
}

/// **V** switches between the page and the canvas. **B** switches
/// between one column and side by side: see `grouping`.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &ToggleStandard, _, cx| {
        m.toggle_standard(cx)
    }))
}
