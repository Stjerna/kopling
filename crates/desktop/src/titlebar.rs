//! On a Mac the tabs sit in the title bar, beside the window's close,
//! minimize and full-screen buttons, as in Safari. The window draws no
//! title bar of its own: the tab bar is it.
//!
//! The app moves the window itself, from the bar's empty space only, so
//! a tab or **+** never drags it. A double click there does what System
//! Settings says: zoom or minimize. In full screen the buttons go, and
//! the tabs move left into their place.
//!
//! On Linux nothing changes: the desktop draws the title bar.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

use crate::keys::MAC;

/// The tab bar's height: the buttons sit in the middle of it.
const HEIGHT: Pixels = px(32.0);
/// The buttons' height, as AppKit draws them.
const BUTTON: Pixels = px(14.0);
/// From the window's left edge to the first button.
const LEFT: Pixels = px(12.0);
/// Room for the three buttons, and a gap after them.
const BUTTONS: Pixels = px(78.0);

/// The window's title bar: hidden on a Mac, with the buttons moved to
/// the middle of the tab bar.
pub fn options(title: &str) -> TitlebarOptions {
    TitlebarOptions {
        title: Some(title.to_string().into()),
        appears_transparent: MAC,
        traffic_light_position: MAC.then(|| point(LEFT, (HEIGHT - BUTTON) / 2.0)),
    }
}

/// The app moves the window, not AppKit: otherwise a drag on a tab
/// would move it, and a click there waits to see if it's a double one.
pub const APP_DRAGS: bool = MAC;

/// The room the buttons take at the bar's left: none in full screen,
/// where they hide, or off a Mac.
pub fn inset(window: &Window) -> Pixels {
    match MAC && !window.is_fullscreen() {
        true => BUTTONS,
        false => px(0.0),
    }
}

/// `el` moves the window when dragged, and zooms it on a double click,
/// as a title bar does. Only on a Mac. `moving` is set by a press here,
/// so a drag that starts on a tab and goes on over `el` doesn't move it.
pub fn drag(el: Stateful<Div>, moving: &Rc<Cell<bool>>) -> Stateful<Div> {
    if !MAC {
        return el;
    }
    let (down, up, out, mv) = (
        moving.clone(),
        moving.clone(),
        moving.clone(),
        moving.clone(),
    );
    el.on_mouse_down(MouseButton::Left, move |_, _, _| down.set(true))
        .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(false))
        .on_mouse_down_out(move |_, _, _| out.set(false))
        .on_mouse_move(move |_, window, _| {
            if mv.replace(false) {
                window.start_window_move();
            }
        })
        .on_click(|e, window, _| {
            if e.click_count() == 2 {
                window.titlebar_double_click();
            }
        })
}

/// An empty title bar, for when no tabs show: the buttons need a row of
/// their own, and the window something to drag it by.
pub fn empty(moving: &Rc<Cell<bool>>) -> Option<Stateful<Div>> {
    MAC.then(|| drag(div().id("title-bar").flex_none().h(HEIGHT).w_full(), moving))
}
