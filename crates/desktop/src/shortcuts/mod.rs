//! Your own shortcuts, and **?**. The keys live in `keys` of
//! settings.json.
//!
//! - `logic.rs`: which keys can be one, your keys put in, clashes (no
//!   GPUI).
//! - `panel.rs`: Settings › Keyboard shortcuts, with Change and Reset.
//!
//! The keys now are a global, [`Current`]. [`hint`] and [`label`] give
//! an action's key as it looks, for a tooltip or a menu.

pub mod logic;
pub mod panel;

use gpui_kit::*;

use crate::api;
use crate::keys::MAC;
use crate::server::Server;
use logic::{Bindings, Mine};

/// Your keys now, and each action's keys with them put in.
#[derive(Clone, Default)]
pub struct Current {
    pub mine: Mine,
    pub keys: Bindings,
}

impl Global for Current {}

/// The keys now: the defaults until settings.json is read.
pub fn current(cx: &App) -> Current {
    cx.try_global::<Current>()
        .cloned()
        .unwrap_or_else(|| Current {
            mine: Mine::new(),
            keys: logic::bindings(&Mine::new(), MAC),
        })
}

/// For a tooltip: " (S)" with the action's first key, or nothing when
/// it is off.
pub fn hint(cx: &App, id: &str) -> String {
    match cx.try_global::<Current>() {
        Some(c) => c.keys.hint(id),
        None => logic::bindings(&Mine::new(), MAC).hint(id),
    }
}

/// The action's first key as it looks, like "Shift N". Empty when off.
pub fn label(cx: &App, id: &str) -> String {
    match cx.try_global::<Current>() {
        Some(c) => c.keys.label(id),
        None => logic::bindings(&Mine::new(), MAC).label(id),
    }
}

/// Puts in your keys: binds them, and every window draws again, so
/// hints show the new key. Nothing when they are the same.
pub fn apply(mine: Mine, cx: &mut App) {
    if cx.try_global::<Current>().is_some_and(|c| c.mine == mine) {
        return;
    }
    crate::keys::bind(cx, &mine);
    let keys = logic::bindings(&mine, MAC);
    cx.set_global(Current { mine, keys });
    cx.refresh_windows();
}

/// Reads your keys from settings.json, off the main thread, and puts
/// them in. At the start, and each time a config file changes.
pub fn load(server: &Server, cx: &mut App) {
    let server = server.clone();
    let work = cx.background_spawn(async move { api::settings::get(&server) });
    cx.spawn(async move |cx| {
        if let Ok(status) = work.await {
            cx.update(|cx| apply(status.keys, cx));
        }
    })
    .detach();
}
