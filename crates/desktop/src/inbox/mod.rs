//! The bell at the end of the tab bar: the last notifications, newest
//! first, on every system. The server keeps them: the app gets the list
//! when it finds the server, and says what you read and removed. A red count on the
//! bell, and on a Mac on the Dock icon too, says how many are unread.
//! Clicking one does what clicking the system notification does: shows
//! its repos, or opens its pull request.
//!
//! - `list.rs`: the list itself (no GPUI).
//! - Here: the list as a global, the bell, and the panel it opens.

pub mod list;

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use serde::Deserialize;

use crate::api::desktop::{self, Mark};
use crate::handoff::{Asked, Open, Pull};
use crate::notifications::Notify;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::{spot, with_popover};

/// What clicking a notification opens.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub repos: Vec<String>,
    pub pull: Option<Pull>,
}

/// One notification as the server keeps it.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Saved {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub time: i64,
    pub read: bool,
    pub repos: Vec<String>,
    #[serde(default)]
    pub pull: Option<Pull>,
}

/// The app's notifications, and whether the bell's panel is open.
#[derive(Default)]
pub struct Inbox {
    pub list: list::List<Target>,
    pub open: bool,
    /// Keeps the list. None until it is found.
    server: Option<Server>,
}

impl Global for Inbox {}

/// The server that keeps the list now.
pub fn use_server(server: Server, cx: &mut App) {
    cx.default_global::<Inbox>().server = Some(server);
}

/// The server's list, in place of the app's.
pub fn load(saved: Vec<Saved>, cx: &mut App) {
    let entries = saved.into_iter().map(|s| list::Entry {
        n: s.id,
        title: s.title,
        body: s.body,
        time: s.time,
        read: s.read,
        open: Target {
            repos: s.repos,
            pull: s.pull,
        },
    });
    cx.default_global::<Inbox>().list = list::List::of(entries.collect());
    changed(cx);
}

/// Tells the server what you did with notifications `ids`. An older one
/// keeps no list, and answers with an error.
fn tell(ids: Vec<u64>, mark: Mark, cx: &mut App) {
    let Some(server) = cx.default_global::<Inbox>().server.clone() else {
        return;
    };
    if ids.is_empty() {
        return;
    }
    cx.background_spawn(async move {
        if let Err(e) = desktop::mark(&server, &ids, mark) {
            kopling_log::warn!("couldn't save the notifications: {e:#}");
        }
    })
    .detach();
}

/// The numbers of every notification.
fn all(cx: &mut App) -> Vec<u64> {
    let list = &cx.default_global::<Inbox>().list;
    list.entries().iter().map(|e| e.n).collect()
}

/// A notification came, numbered `n` as its system notification.
pub fn add(notify: &Notify, n: u64, cx: &mut App) {
    let target = Target {
        repos: notify.paths(),
        pull: notify.pull.clone(),
    };
    cx.default_global::<Inbox>().list.add(
        n,
        notify.title.clone(),
        notify.body.clone(),
        notify.time.unwrap_or_else(crate::comments::time::now),
        target,
    );
    changed(cx);
}

/// Notification `n` was clicked, here or as a system notification.
pub fn read(n: u64, cx: &mut App) {
    if cx.default_global::<Inbox>().list.read(n) {
        tell(vec![n], Mark::Read, cx);
        changed(cx);
    }
}

/// The count on the bell and the Dock, drawn again.
fn changed(cx: &mut App) {
    let unread = cx.default_global::<Inbox>().list.unread();
    crate::status::badge(list::badge(unread));
    cx.refresh_windows();
}

fn set_open(open: bool, cx: &mut App) {
    cx.default_global::<Inbox>().open = open;
    cx.refresh_windows();
}

fn read_all(cx: &mut App) {
    let ids = all(cx);
    tell(ids, Mark::Read, cx);
    cx.default_global::<Inbox>().list.read_all();
    changed(cx);
}

fn clear(cx: &mut App) {
    let ids = all(cx);
    tell(ids, Mark::Remove, cx);
    cx.default_global::<Inbox>().list.clear();
    changed(cx);
}

/// What clicking a notification with `target` asks of the app.
fn asked(target: &Target) -> Asked {
    Asked::Open(Open {
        repo: None,
        repos: target.repos.clone(),
        pick: false,
        pull: target.pull.clone(),
    })
}

/// A click on notification `n` in the panel: as a click on the system
/// notification.
fn click(n: u64, cx: &mut App) {
    let Some(target) = cx
        .default_global::<Inbox>()
        .list
        .get(n)
        .map(|e| e.open.clone())
    else {
        return;
    };
    read(n, cx);
    set_open(false, cx);
    // Deferred: the click runs while its window is being updated, and
    // then `heard` can't reach the window, takes it for closed, and
    // opens a second one. Afterwards it opens a tab in this one.
    let asked = asked(&target);
    cx.defer(move |cx| crate::life::heard(asked, cx));
}

/// The right-click menu of notification `n`: open it, mark it read or
/// unread, open its pull request on GitHub, copy it, remove it.
fn entry_menu(menu: PopupMenu, n: u64, cx: &App) -> PopupMenu {
    let Some(e) = cx.try_global::<Inbox>().and_then(|i| i.list.get(n)) else {
        return menu;
    };
    let read = e.read;
    let mut menu = menu
        .item(PopupMenuItem::new("Open").on_click(move |_, _, cx| click(n, cx)))
        .item(
            PopupMenuItem::new(if read { "Mark unread" } else { "Mark read" }).on_click(
                move |_, _, cx| {
                    if !read {
                        return self::read(n, cx);
                    }
                    cx.default_global::<Inbox>().list.unread_again(n);
                    tell(vec![n], Mark::Unread, cx);
                    changed(cx);
                },
            ),
        );
    if let Some(pull) = &e.open.pull {
        menu = menu.link(format!("Open on {}", pull.kind.name()), pull.url());
    }
    let text = match e.body.is_empty() {
        true => e.title.clone(),
        false => format!("{}\n{}", e.title, e.body),
    };
    menu.separator()
        .item(crate::right_click::copy("Copy text", text))
        .item(PopupMenuItem::new("Remove").on_click(move |_, _, cx| {
            cx.default_global::<Inbox>().list.remove(n);
            tell(vec![n], Mark::Remove, cx);
            changed(cx);
        }))
}

/// The bell, with the unread count, and its panel when open.
pub fn bell(pal: Palette, cx: &App) -> Div {
    let (unread, open) = cx
        .try_global::<Inbox>()
        .map_or((0, false), |i| (i.list.unread(), i.open));
    let count = list::badge(unread).map(|text| {
        div()
            .absolute()
            .top(px(-2.0))
            .right(px(-4.0))
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(16.0))
            .h(px(16.0))
            .px(px(4.0))
            .rounded_full()
            .bg(pal.removed)
            .text_size(px(10.0))
            .font_weight(FontWeight::BOLD)
            .text_color(white())
            .child(text)
    });
    let icon = div()
        .id("bell")
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.0))
        .ml_1()
        .mr_3()
        .mt(px(4.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .when(open, |el| el.bg(pal.surface_2))
        .hover(|el| el.bg(pal.surface_2))
        .child(
            svg()
                .path("icons/bell.svg")
                .size(px(15.0))
                .text_color(if open || unread > 0 {
                    pal.text
                } else {
                    pal.muted
                }),
        )
        .children(count)
        .tooltip(|window, cx| Tooltip::new("Notifications").build(window, cx))
        .on_click(move |_, _, cx| set_open(!open, cx));
    with_popover(spot(icon, "bell"), open.then(|| panel(pal, cx)), |cx| {
        set_open(false, cx)
    })
}

/// A small link in the panel's top row.
fn link(id: &'static str, label: &'static str, pal: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .text_size(px(12.0))
        .text_color(pal.accent)
        .cursor_pointer()
        .hover(|el| el.underline())
        .child(label)
}

/// The panel: the notifications, newest first.
fn panel(pal: Palette, cx: &App) -> Div {
    let inbox = cx.try_global::<Inbox>();
    let entries = inbox.map(|i| i.list.entries()).unwrap_or_default();
    let unread = inbox.map_or(0, |i| i.list.unread());
    let now = crate::comments::time::now();
    let head = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(pal.border)
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Notifications"),
        )
        .when(unread > 0, |el| {
            el.child(link("inbox-read-all", "Mark all read", pal).on_click(|_, _, cx| read_all(cx)))
        })
        .when(!entries.is_empty(), |el| {
            el.child(link("inbox-clear", "Clear", pal).on_click(|_, _, cx| clear(cx)))
        });
    let rows = entries.iter().map(|e| {
        let n = e.n;
        let dot = div()
            .flex_none()
            .mt(px(6.0))
            .size(px(8.0))
            .rounded_full()
            .when(!e.read, |el| el.bg(pal.accent));
        div()
            .id(("inbox", n as usize))
            .flex()
            .gap_2()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(pal.border)
            .cursor_pointer()
            .hover(|el| el.bg(pal.surface_2))
            .child(dot)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .when(!e.read, |el| el.font_weight(FontWeight::SEMIBOLD))
                            .child(e.title.clone()),
                    )
                    .when(!e.body.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(pal.muted)
                                .line_clamp(2)
                                .child(e.body.clone()),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(pal.muted)
                            .child(crate::comments::time::ago(e.time, now)),
                    ),
            )
            .on_click(move |_, _, cx| click(n, cx))
            .context_menu(move |menu, _, cx| entry_menu(menu, n, cx))
    });
    let empty = entries.is_empty().then(|| {
        div()
            .px_3()
            .py_4()
            .text_size(px(13.0))
            .text_color(pal.muted)
            .child("No notifications")
    });
    div()
        .absolute()
        .top(px(32.0))
        .right_0()
        .w(px(360.0))
        .max_h(px(480.0))
        .flex()
        .flex_col()
        .bg(pal.surface)
        .border_1()
        .border_color(pal.border)
        .rounded(px(8.0))
        .shadow_lg()
        .text_size(px(13.0))
        .text_color(pal.text)
        .overflow_hidden()
        // What's under it gets no clicks.
        .occlude()
        .child(head)
        .child(
            div()
                .id("inbox-list")
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .children(rows)
                .children(empty),
        )
}

#[cfg(all(test, feature = "shot"))]
mod window_tests;

#[cfg(test)]
mod tests {
    use super::{Target, asked};
    use crate::handoff::{Asked, Pull};

    #[test]
    fn a_click_asks_what_the_system_notification_asks() {
        let pull = Pull {
            kind: Default::default(),
            host: "github.com".into(),
            repo: "me/app".into(),
            number: 7,
        };
        let target = Target {
            repos: vec!["/a".into()],
            pull: Some(pull.clone()),
        };
        let Asked::Open(open) = asked(&target) else {
            panic!("not an open");
        };
        assert_eq!(open.paths(), ["/a"]);
        assert_eq!(open.pull, Some(pull));
        assert!(!open.pick);
    }
}
