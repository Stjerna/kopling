//! The saved view while the app runs: read once from the server when it
//! is found, and written back when it changes, so all tabs share it. See
//! `api/view.rs`.

use gpui_kit::*;

use crate::api::view::{self, SavedView};
use crate::server::Server;

/// The saved view, for every tab.
#[derive(Default)]
pub struct Saved(pub SavedView);

impl Global for Saved {}

/// The saved view now. Defaults until the server answered.
pub fn saved(cx: &App) -> &SavedView {
    match cx.try_global::<Saved>() {
        Some(saved) => &saved.0,
        None => {
            static NONE: std::sync::OnceLock<SavedView> = std::sync::OnceLock::new();
            NONE.get_or_init(SavedView::default)
        }
    }
}

/// Whether findings show, as saved. Off by default.
pub fn findings(cx: &App) -> bool {
    saved(cx).findings.unwrap_or(false)
}

/// Whether outside users show, as saved. Off by default.
pub fn outside(cx: &App) -> bool {
    saved(cx).outside.unwrap_or(false)
}

/// Whether links where none of the names used changed show, as saved.
/// Off by default.
pub fn unchanged_links(cx: &App) -> bool {
    saved(cx).unchanged_links.unwrap_or(false)
}

/// Which lines show their names, as saved. On focus by default.
pub fn line_names(cx: &App) -> crate::link_names::Shown {
    crate::link_names::Shown::from_key(saved(cx).line_names.as_deref())
}

/// Which way links run on the canvas, as saved. Left to right by default.
pub fn direction(cx: &App) -> kopling_canvas::Direction {
    saved(cx).direction.unwrap_or_default()
}

/// Whether tabs open in the Standard view, as saved. Off when unset:
/// the first-run setup turns it on for new users.
pub fn standard(cx: &App) -> bool {
    saved(cx).standard.unwrap_or(false)
}

/// The Standard view's file order, as saved. Folders by default.
pub fn file_order(cx: &App) -> crate::standard::logic::Order {
    crate::standard::logic::Order::from_key(saved(cx).file_order.as_deref())
}

/// Whether the Standard view shows old and new code side by side, as
/// saved. Off by default.
pub fn side_by_side(cx: &App) -> bool {
    saved(cx).side_by_side.unwrap_or(false)
}

/// Saves the switches set in `change` (`findings`, `outside`,
/// `unchanged_links`, `line_names`, `direction`, `standard`, `file_order`,
/// `side_by_side`):
/// here at once, for the other tabs, and to the server in the
/// background.
pub fn save_flag(server: &Server, change: SavedView, cx: &mut App) {
    let saved = &mut cx.default_global::<Saved>().0;
    if change.outside.is_some() {
        saved.outside = change.outside;
    }
    if change.findings.is_some() {
        saved.findings = change.findings;
    }
    if change.unchanged_links.is_some() {
        saved.unchanged_links = change.unchanged_links;
    }
    if change.line_names.is_some() {
        saved.line_names = change.line_names.clone();
    }
    if change.direction.is_some() {
        saved.direction = change.direction;
    }
    if change.standard.is_some() {
        saved.standard = change.standard;
    }
    if change.file_order.is_some() {
        saved.file_order = change.file_order.clone();
    }
    if change.side_by_side.is_some() {
        saved.side_by_side = change.side_by_side;
    }
    let server = server.clone();
    cx.background_spawn(async move {
        if let Err(e) = view::save(&server, &change, &[]) {
            kopling_log::warn!("couldn't save the view: {e:#}");
        }
    })
    .detach();
}

/// A panel's saved width, if it has one.
pub fn width(name: &str, cx: &App) -> Option<f32> {
    saved(cx).widths.get(name).map(|w| *w as f32)
}

/// Sets a panel's width here, at once. [`save_width`] sends it.
pub fn set_width(name: &str, width: f32, cx: &mut App) {
    let width = width.round().max(0.0) as u32;
    cx.default_global::<Saved>()
        .0
        .widths
        .insert(name.to_string(), width);
}

/// Sends a panel's width to the server, in the background: once a drag
/// ends, not at each step.
pub fn save_width(server: &Server, name: &str, cx: &mut App) {
    let Some(width) = saved(cx).widths.get(name).copied() else {
        return;
    };
    let change = SavedView {
        widths: [(name.to_string(), width)].into(),
        ..SavedView::default()
    };
    let server = server.clone();
    cx.background_spawn(async move {
        if let Err(e) = view::save(&server, &change, &[]) {
            kopling_log::warn!("couldn't save the view: {e:#}");
        }
    })
    .detach();
}

/// Puts a panel back to its first width, as a double-click on its edge
/// does: here at once, and on the server for every tab.
pub fn reset_width(server: &Server, name: &str, cx: &mut App) {
    cx.default_global::<Saved>().0.widths.remove(name);
    let server = server.clone();
    let name = name.to_string();
    cx.background_spawn(async move {
        if let Err(e) = view::save(&server, &SavedView::default(), &[name.as_str()]) {
            kopling_log::warn!("couldn't save the view: {e:#}");
        }
    })
    .detach();
}
