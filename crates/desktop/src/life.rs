//! The app with or without its window. On a Mac it runs on when you
//! close the window, as Mac apps do, in the menu bar (`status`): the
//! server and agents' notifications go on without it. Clicking the Dock
//! icon, **Show kopling** in the menu bar, a run of `kopling`, or a
//! notification opens the window again. **Quit** (⌘Q) ends it. Elsewhere
//! closing the window quits, as GPUI does there.
//!
//! What `kopling` runs and other apps hand over ([`Asked`]) comes here,
//! not to the window, so it still works with none.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use gpui_kit::*;

use crate::app::Kopling;
use crate::handoff::Asked;
use crate::keys::{Hide, NewTab, OpenRepo, OpenSettings, Quit};
use crate::menu_bar::{HideOthers, ShowAll};
use crate::notifications::Place;
use crate::server::Server;
use crate::{notifications, status, titlebar};

actions!(kopling, [ShowKopling]);

/// What the app knows of the server, for the menu bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Known {
    /// Not found yet.
    #[default]
    Looking,
    Running {
        port: u16,
        version: String,
    },
    Stopped,
}

impl Global for Known {}

/// The actions that work with no window, like Quit: a window's would
/// gray them out in the menu bar then.
pub fn init(cx: &mut App) {
    cx.set_global(Known::default());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &ShowKopling, cx| show(cx));
    // With no window, ⌘T and ⌘O open one, on a start tab, and ⌘, opens
    // it on Settings. A window takes them itself.
    cx.on_action(|_: &NewTab, cx| open_if_none(cx));
    cx.on_action(|_: &OpenRepo, cx| open_if_none(cx));
    cx.on_action(|_: &OpenSettings, cx| {
        if kopling(cx).is_none() {
            show_and(Box::new(OpenSettings), cx);
        }
    });
    cx.on_action(|_: &crate::menu_bar::OpenAbout, cx| {
        if kopling(cx).is_none() {
            show_and(Box::new(crate::menu_bar::OpenAbout), cx);
        }
    });
}

/// Opens the window, on a start tab, when none is open.
fn open_if_none(cx: &mut App) {
    if kopling(cx).is_none() {
        open_window(Vec::new(), cx);
        cx.activate(true);
    }
}

/// Opens the window, with each set of repos in `tabs` in a tab: a start
/// tab with none.
pub fn open_window(tabs: Vec<Vec<String>>, cx: &mut App) -> Option<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(size(px(1400.0), px(900.0)), cx)),
        // On a Mac, the tabs in the title bar: see `titlebar`.
        titlebar: Some(titlebar::options("kopling")),
        app_owns_titlebar_drag: titlebar::APP_DRAGS,
        // Matches kopling.desktop, which the install script writes on
        // Linux, so the launcher shows its icon.
        app_id: Some("kopling".into()),
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Kopling::new(None, tabs, window, cx))
    });
    match opened {
        Ok((handle, _)) => Some(handle),
        Err(e) => {
            kopling_log::error!("couldn't open a window: {e:#}");
            None
        }
    }
}

/// The window and the app in it, if it is open.
pub fn kopling(cx: &mut App) -> Option<(AnyWindowHandle, Entity<Kopling>)> {
    cx.windows().into_iter().find_map(|handle| {
        let app = handle
            .update(cx, |_, window, cx| Kopling::of(window, cx))
            .ok()
            .flatten()?;
        Some((handle, app))
    })
}

/// Runs `f` on the app in the window, if it is open.
pub fn with_kopling(
    cx: &mut App,
    f: impl FnOnce(&mut Kopling, &mut Window, &mut Context<Kopling>),
) -> bool {
    let Some((handle, app)) = kopling(cx) else {
        return false;
    };
    handle
        .update(cx, |_, window, cx| {
            app.update(cx, |this, cx| f(this, window, cx))
        })
        .is_ok()
}

/// Brings the window to the front, or opens it.
pub fn show(cx: &mut App) {
    let shown = with_kopling(cx, |_, window, _| window.activate_window());
    if !shown {
        open_window(Vec::new(), cx);
    }
    cx.activate(true);
}

/// Shows the window, then has it do `action`, as its root would: a new
/// window, once it is drawn.
pub fn show_and(action: Box<dyn Action>, cx: &mut App) {
    if let Some((handle, _)) = kopling(cx) {
        show(cx);
        let _ = handle.update(cx, |_, window, cx| window.dispatch_action(action, cx));
        return;
    }
    let Some(handle) = open_window(Vec::new(), cx) else {
        return;
    };
    cx.activate(true);
    let _ = handle.update(cx, |_, window, _| {
        window.on_next_frame(move |window, cx| window.dispatch_action(action, cx));
    });
}

/// Opens what `kopling` runs and other apps hand over, and comes to the
/// front for it, with a new window when none is open. Every tab moves to
/// the server it last found.
pub fn follow(opens: Receiver<Asked>, cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            for asked in opens.try_iter() {
                cx.update(|cx| heard(asked, cx));
            }
            status::back();
        }
    })
    .detach();
}

/// Does what `kopling`, the server or a click on a notification asks.
pub(crate) fn heard(asked: Asked, cx: &mut App) {
    match asked {
        Asked::Server(server) => {
            cx.set_global(known(&server));
            crate::inbox::use_server(server.clone(), cx);
            with_kopling(cx, |this, window, cx| this.use_server(server, window, cx));
        }
        Asked::Stopped => {
            cx.set_global(Known::Stopped);
            with_kopling(cx, |this, _, cx| this.server_stopped(cx));
        }
        // A click on a review request: its pull request, in a tab.
        Asked::Open(open) if open.pull.is_some() => {
            let local = open.paths().into_iter().next();
            let Some(pull) = open.pull else {
                return;
            };
            let open_pull =
                move |this: &mut Kopling, window: &mut Window, cx: &mut Context<Kopling>| {
                    this.open_pull(pull, local, window, cx);
                    window.activate_window();
                };
            if !with_kopling(cx, open_pull.clone()) {
                // A new window opens it once it has found the server.
                open_window(Vec::new(), cx);
                with_kopling(cx, open_pull);
            }
            cx.activate(true);
        }
        Asked::Open(open) => {
            let repos = open.paths();
            let open_here = |this: &mut Kopling, window: &mut Window, cx: &mut Context<Kopling>| {
                if !repos.is_empty() {
                    this.open_for_run(repos.clone(), window, cx);
                } else if open.pick {
                    this.picker_for_run(window, cx);
                }
                window.activate_window();
            };
            if !with_kopling(cx, open_here) {
                let tabs = if repos.is_empty() {
                    Vec::new()
                } else {
                    vec![repos.clone()]
                };
                open_window(tabs, cx);
            }
            cx.activate(true);
        }
        Asked::Notify(notify) => {
            let n = notify.id.unwrap_or_else(notifications::next);
            if notify.place != Place::Bell {
                notifications::show(&notify, n, cx);
            }
            if notify.place != Place::Popup {
                crate::inbox::add(&notify, n, cx);
            }
            status::unseen(cx);
        }
        Asked::Bell(list) => crate::inbox::load(list, cx),
        Asked::Read(id) => crate::inbox::read(id, cx),
    }
}

fn known(server: &Server) -> Known {
    Known::Running {
        port: server.port(),
        version: server.version(),
    }
}
