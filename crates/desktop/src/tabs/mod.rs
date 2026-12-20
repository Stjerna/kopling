//! The tab bar and its keys, as in a browser: **+** right after the last
//! tab, **Ctrl+T** for a new one, **Ctrl+W** to close it, **Ctrl+Tab**
//! and **Ctrl+Shift+Tab** (or **Ctrl+Page Down** and **Page Up**) to the
//! next and the one before, **Ctrl+1** to **Ctrl+8** to that tab,
//! **Ctrl+9** to the last, **Ctrl+Shift+T** to open the one you closed
//! again. They work anywhere in the window, a text field too. The
//! mouse's back and forward buttons go through the files you viewed in
//! the tab: see `viewed`.
//!
//! On a Mac, Cmd takes Ctrl's place, as in Safari: **Cmd+T**, **Cmd+W**,
//! **Cmd+Shift+T**, **Cmd+1** to **Cmd+9**, and **Cmd+Shift+]** and
//! **[** besides Ctrl+Tab. **Cmd+Q**, **Cmd+H** and **Cmd+M** quit,
//! hide and minimize, as a Mac app's menu does. See `keys`.
//!
//! A tab shows a repo, or the start page: the repo picker, as a
//! browser's new tab. **+** and **Ctrl+T** open a start tab; picking a
//! repo there fills that tab. Closing the last repo tab leaves a start
//! tab, so the window is never empty.
//!
//! Drag a tab to put it somewhere else in the bar: the others make way
//! as it goes.
//!
//! - `logic.rs`: which tab comes next, what a close does, and the
//!   closed ones (no GPUI).

pub mod logic;

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::tab::{Tab as TabTitle, TabBar};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::Kopling;
use crate::graph::DiffRange;
use crate::home::Picker;
use crate::keys::{
    CloseTab, GoBack, GoForward, Minimize, NewTab, NextTab, PickTab, PreviousTab, ReopenTab, WINDOW,
};
use crate::repo::tab::Tab;
use crate::theme::Palette;
use crate::widgets::{note, spot};
use logic::{Close, Closed, Kind};

/// What a tab shows.
#[derive(Clone, PartialEq)]
pub enum Page {
    /// The start page, as a browser's new tab: the repo picker.
    Start(Entity<Start>),
    Repo(Entity<Tab>),
}

impl Page {
    pub fn kind(&self) -> Kind {
        match self {
            Page::Start(_) => Kind::Start,
            Page::Repo(_) => Kind::Repo,
        }
    }

    /// The repo tab, if it is one.
    pub fn repo(&self) -> Option<&Entity<Tab>> {
        match self {
            Page::Repo(tab) => Some(tab),
            Page::Start(_) => None,
        }
    }

    /// Its title in the tab bar.
    pub fn name(&self, cx: &App) -> SharedString {
        match self {
            Page::Repo(tab) => tab.read(cx).name(cx),
            Page::Start(_) => "New tab".into(),
        }
    }
}

/// A start tab.
pub struct Start {
    /// The repo picker. Made once the server is found.
    pub picker: Option<Entity<Picker>>,
    /// The repos of the tab it was opened from: on top of the recent
    /// list, to open again in one click.
    pub from: Vec<String>,
}

/// A tab that closed: what opens it again.
pub struct ClosedTab {
    paths: Vec<String>,
    /// The range it showed, with one repo.
    range: Option<DiffRange>,
}

/// The window's part.
#[derive(Default)]
pub struct State {
    closed: Closed<ClosedTab>,
    /// The tabs' row, which scrolls when they don't fit.
    scroll: ScrollHandle,
    /// The tabs didn't fit, at the last draw: **+** stays at the bar's
    /// right end then, so it shows.
    full: bool,
    /// The tab in front, and how many there were, at the last draw: a
    /// change scrolls the tab in front into the bar.
    shown: (usize, usize),
    /// Draws left to bring the tab in front into view, after a change.
    reveal: std::rc::Rc<std::cell::Cell<u8>>,
    /// The window's title, as last set: see `Kopling::sync_title`.
    pub(crate) title: String,
    /// A press on the bar's empty space, which a drag then moves the
    /// window by: see `titlebar::drag`.
    pub(crate) moving: Rc<Cell<bool>>,
    /// How many times the bar was drawn: a dragged tab waits for a draw
    /// after it moves, to know where the tabs are. See `drag`.
    drawn: Rc<Cell<u64>>,
}

/// A tab you drag to another place in the bar. The others make way as
/// it goes, as in Safari.
#[derive(Clone)]
pub struct DraggedTab {
    /// Where it is now.
    at: Rc<Cell<usize>>,
    /// Its width, to know when it takes another's place.
    width: Rc<Cell<f32>>,
    /// The draw it last moved at: until the next one, the tabs' places
    /// are from before the move.
    moved: Rc<Cell<u64>>,
    name: SharedString,
    pal: Palette,
}

/// What follows the pointer: the tab's name.
impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pal = self.pal;
        div()
            .px_3()
            .py_1()
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_color(pal.text)
            .text_sm()
            .shadow_md()
            .opacity(0.9)
            .child(self.name.clone())
    }
}

/// Tab `i` drags to another place: over a tab, it takes that one's place
/// once it would be there.
fn drag(
    title: TabTitle,
    i: usize,
    name: SharedString,
    drawn: &Rc<Cell<u64>>,
    pal: Palette,
    cx: &Context<Kopling>,
) -> TabTitle {
    let dragged = DraggedTab {
        at: Rc::new(Cell::new(i)),
        width: Rc::new(Cell::new(0.0)),
        moved: Rc::new(Cell::new(0)),
        name,
        pal,
    };
    let drawn = drawn.clone();
    title
        .on_drag(dragged, |d, _, _, cx| cx.new(|_| d.clone()))
        .on_drag_move(
            cx.listener(move |this, e: &DragMoveEvent<DraggedTab>, _, cx| {
                let d = e.drag(cx).clone();
                // Places from before a move: wait for the draw after it.
                if d.moved.get() == drawn.get() {
                    return;
                }
                let from = d.at.get();
                let (left, right) = (f32::from(e.bounds.left()), f32::from(e.bounds.right()));
                if from == i {
                    d.width.set(right - left);
                    return;
                }
                let x = f32::from(e.event.position.x);
                if !(left..right).contains(&x)
                    || !logic::takes_place(x, left, right, d.width.get(), i > from)
                {
                    return;
                }
                d.at.set(i);
                d.moved.set(drawn.get());
                this.move_tab(from, i, cx);
            }),
        )
}

/// A layer over tab `i` that opens its right-click menu: close it, the
/// others or the ones to its right, open the one closed last again,
/// copy its repo's folder. Clicks go through it to the tab.
fn menu_layer(i: usize, cx: &Context<Kopling>) -> impl IntoElement {
    let app = cx.entity().downgrade();
    div()
        .id(("tab-menu", i))
        .absolute()
        .inset_0()
        .context_menu(move |menu, _, cx| {
            let Some(app) = app.upgrade() else {
                return menu;
            };
            let this = app.read(cx);
            let kinds = this.kinds();
            let len = kinds.len();
            let item =
                |label: &'static str,
                 f: fn(&mut Kopling, usize, &mut Window, &mut Context<Kopling>)| {
                    let app = app.downgrade();
                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        let _ = app.update(cx, |this, cx| f(this, i, window, cx));
                    })
                };
            let mut menu = menu.item(item("New tab", |this, _, w, cx| this.new_tab(w, cx)));
            if logic::closes(&kinds, i) {
                menu = menu.item(item("Close tab", |this, i, w, cx| this.close_tab(i, w, cx)));
            }
            if len > 1 {
                menu = menu.item(item("Close other tabs", |this, i, w, cx| {
                    this.close_tabs(|j| j != i, w, cx)
                }));
            }
            if i + 1 < len {
                menu = menu.item(item("Close tabs to the right", |this, i, w, cx| {
                    this.close_tabs(|j| j > i, w, cx)
                }));
            }
            if !this.tabs_ui.closed.is_empty() {
                menu = menu.item(item("Reopen closed tab", |this, _, w, cx| {
                    this.reopen_tab(w, cx)
                }));
            }
            let folders: Vec<String> = this
                .tabs
                .get(i)
                .and_then(Page::repo)
                .map(|tab| {
                    let model = tab.read(cx).model.read(cx);
                    model.repos.iter().map(|r| r.path.clone()).collect()
                })
                .unwrap_or_default();
            match folders.as_slice() {
                [] => menu,
                [one] => menu
                    .separator()
                    .item(crate::right_click::copy("Copy folder path", one.clone())),
                many => menu.separator().item(crate::right_click::copy(
                    "Copy folder paths",
                    many.join("\n"),
                )),
            }
        })
}

impl Kopling {
    /// Closes the tabs whose place `pick` takes, last first.
    fn close_tabs(
        &mut self,
        pick: impl Fn(usize) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for j in (0..self.tabs.len()).rev().filter(|&j| pick(j)) {
            self.close_tab(j, window, cx);
        }
    }

    /// Moves tab `from` to `to`, as a drag does. The tab in front stays
    /// in front, and the bar doesn't scroll to it.
    pub fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let len = self.tabs.len();
        if from == to || from >= len || to >= len {
            return;
        }
        let page = self.tabs.remove(from);
        self.tabs.insert(to, page);
        self.active = logic::after_move(self.active, from, to);
        self.tabs_ui.shown = (self.active, len);
        cx.notify();
    }

    /// A new tab, as **+** and **Ctrl+T** open it: the start page, after
    /// the last tab. The repos of the tab in front go on top of its
    /// recent list.
    pub fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from = self
            .active()
            .map(|t| t.read(cx).paths(cx))
            .unwrap_or_default();
        let start = self.start_page(from, window, cx);
        self.tabs.push(start);
        self.select(self.tabs.len() - 1, window, cx);
    }

    /// The kinds of the tabs, in order.
    pub(crate) fn kinds(&self) -> Vec<Kind> {
        self.tabs.iter().map(Page::kind).collect()
    }

    /// Closes tab `i`, as its × does. The one in front stays, or the one
    /// to its right comes. The last repo tab leaves a start tab; a start
    /// tab alone stays.
    pub fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let what = logic::close(&self.kinds(), self.active, i);
        if what == Close::Nothing {
            return;
        }
        if let Some(Page::Repo(tab)) = self.tabs.get(i) {
            let model = tab.read(cx).model.read(cx);
            let range = match model.repos.as_slice() {
                [one] => one.range.clone(),
                _ => None,
            };
            let paths = model.repos.iter().map(|r| r.path.clone()).collect();
            self.tabs_ui.closed.push(ClosedTab { paths, range });
        }
        match what {
            Close::Remove { front } => {
                self.tabs.remove(i);
                self.select(front, window, cx);
            }
            Close::ToStart => {
                let start = self.start_page(Vec::new(), window, cx);
                self.tabs = vec![start];
                self.select(0, window, cx);
            }
            Close::Nothing => {}
        }
    }

    /// Shows the next tab, or the one before when `back`. They go round.
    fn step_tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = logic::step(self.active, self.tabs.len(), back) {
            self.show_tab(i, window, cx);
        }
    }

    /// Shows tab `i`. The bar scrolls to it when drawn.
    fn show_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select(i, window, cx);
    }

    /// Opens the tab closed last again, on the range it showed. A tab
    /// that shows its repos already comes to the front.
    fn reopen_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs_ui.closed.pop() {
            self.add_on(tab.paths, tab.range, window, cx);
        }
    }

    /// The file viewed before in the tab in front, or after when not
    /// `back`.
    fn go(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.active() else {
            return;
        };
        // On the Standard view's page, Back goes where the last jump left.
        if back && tab.read(cx).model.read(cx).standard.on {
            let page = tab.read(cx).page();
            if page.update(cx, |p, cx| p.back(cx)) {
                return;
            }
        }
        // A file ⌘+click opened isn't in the files you viewed: Back
        // leaves it first, and Forward opens it again.
        let files = tab.read(cx).files();
        let done = files.update(cx, |p, cx| match back {
            true => p.leave_visit(cx),
            false => p.revisit(cx),
        });
        if done {
            return;
        }
        let model = tab.read(cx).model.clone();
        model.update(cx, |m, cx| match back {
            true => m.view_back(cx),
            false => m.view_forward(cx),
        });
    }
}

/// The window's keys for tabs, and the mouse's back and forward
/// buttons, on its root.
pub fn keys(el: Div, cx: &mut Context<Kopling>) -> Div {
    el.key_context(WINDOW)
        .on_action(cx.listener(|this, _: &NewTab, window, cx| this.new_tab(window, cx)))
        .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
            let i = this.active;
            this.close_tab(i, window, cx)
        }))
        .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step_tab(false, window, cx)))
        .on_action(cx.listener(|this, _: &PreviousTab, window, cx| this.step_tab(true, window, cx)))
        .on_action(cx.listener(|this, e: &PickTab, window, cx| {
            if let Some(i) = logic::pick(e.0, this.tabs.len()) {
                this.show_tab(i, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ReopenTab, window, cx| this.reopen_tab(window, cx)))
        .on_action(cx.listener(|this, _: &GoBack, _, cx| this.go(true, cx)))
        .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go(false, cx)))
        // A Mac's: bound there only. Quit and Hide are the app's, for
        // when no window is open: see `life`.
        .on_action(cx.listener(|_, _: &Minimize, window, _| window.minimize_window()))
        // Before anything under the mouse, which only takes the left
        // button.
        .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, _, cx| {
            if let MouseButton::Navigate(way) = e.button {
                this.go(way == NavigationDirection::Back, cx);
                cx.stop_propagation();
            }
        }))
}

/// Scrolls the row as little as it takes for all of item `i` to show,
/// left of `end`. False when it showed already.
fn reveal(scroll: &ScrollHandle, i: usize, end: Option<Pixels>) -> bool {
    let Some(item) = scroll.bounds_for_item(i) else {
        return false;
    };
    // Items are laid out unscrolled: one at x shows at x + offset.
    let (view, offset) = (scroll.bounds(), scroll.offset());
    let right = end.map_or(view.right(), |end| end.min(view.right()));
    let mut x = offset.x;
    if item.right() + x > right {
        x = right - item.right();
    }
    if item.left() + x < view.left() {
        x = view.left() - item.left();
    }
    // Not past the row's start. Its end is where the item ends: the
    // largest offset it knows may be from before the tab came.
    let x = x.min(px(0.0));
    if (x - offset.x).abs() < px(0.5) {
        return false;
    }
    scroll.set_offset(point(x, offset.y));
    true
}

/// The tab bar: a tab per repo, each with its ×, and **+** right after
/// the last one. When the tabs don't fit, they scroll, and **+** stays
/// at the right end.
pub fn bar(
    this: &mut Kopling,
    pal: Palette,
    window: &mut Window,
    cx: &mut Context<Kopling>,
) -> TabBar {
    // A new tab, or another in front, by a key or `kopling`: into view.
    let shown = (this.active, this.tabs.len());
    let kinds = this.kinds();
    let moved = this.tabs_ui.shown != shown;
    if moved {
        this.tabs_ui.shown = shown;
        this.tabs_ui.reveal.set(3);
    }
    // A new draw: the tabs' places, from the last one, are where they
    // show now. See `drag`.
    this.tabs_ui.drawn.set(this.tabs_ui.drawn.get() + 1);
    let drawn = this.tabs_ui.drawn.clone();
    let tabs = this.tabs.iter().enumerate().map(|(i, page)| {
        let name = page.name(cx);
        let title = drag(
            TabTitle::new().label(name.clone()),
            i,
            name,
            &drawn,
            pal,
            cx,
        )
        .relative()
        .child(menu_layer(i, cx));
        // A start tab alone can't close: it has no ×.
        if !logic::closes(&kinds, i) {
            return title;
        }
        // A click with the wheel closes it, as in a browser.
        let title = title.on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_tab(i, window, cx);
            }),
        );
        title.suffix(spot(
            div()
                .id(("close", i))
                .px_1()
                .text_color(pal.muted)
                .child("×")
                .tooltip(note("Close tab", "close-tab"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(i, window, cx);
                    }),
                ),
            format!("close-tab:{i}"),
        ))
    });
    let plus = spot(
        div()
            .id("add")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .mx_1()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|el| el.bg(pal.surface_2))
            .child(
                svg()
                    .path("icons/plus.svg")
                    .size(px(16.0))
                    .text_color(pal.muted),
            )
            .tooltip(note("New tab", "new-tab"))
            .on_click(cx.listener(|this, _, window, cx| this.new_tab(window, cx))),
        "add-tab",
    );
    let full = this.tabs_ui.full;
    // Did they fit? Known once drawn: draw again if that changed. The
    // tabs' row is as wide with **+** in it as beside it, so it settles.
    let scroll = this.tabs_ui.scroll.clone();
    let me = cx.entity().downgrade();
    window.on_next_frame(move |_, cx| {
        let now = scroll.max_offset().x > px(0.5);
        if now != full {
            let _ = me.update(cx, |this, cx| {
                this.tabs_ui.full = now;
                // The row got narrower or wider.
                this.tabs_ui.reveal.set(3);
                cx.notify();
            });
        }
    });
    // At the bar's end, once the row is laid out: the tab in front into
    // view, left of here. A new tab has its place only once drawn, so
    // it tries for a few draws after a change, and no more, so a scroll
    // by hand stays.
    let (scroll, left, active) = (
        this.tabs_ui.scroll.clone(),
        this.tabs_ui.reveal.clone(),
        this.active,
    );
    let end = canvas(
        move |b, window, _| {
            if left.get() > 0 {
                left.set(left.get() - 1);
                if reveal(&scroll, active, Some(b.left())) {
                    window.refresh();
                }
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    let suffix = div().relative().h_full().flex().items_center().child(end);
    // Settings, then the bell, at the bar's very end.
    let bell = div()
        .flex()
        .items_center()
        .child(crate::settings::gear(pal))
        .child(crate::inbox::bell(pal, cx));
    // On a Mac the bar is the title bar: its empty space moves the
    // window, and its left end makes room for the window's buttons.
    let moving = &this.tabs_ui.moving;
    let space =
        |id: &'static str| crate::titlebar::drag(div().id(id).flex_1().min_w_0().h_full(), moving);
    let inset = crate::titlebar::inset(window);
    TabBar::new("tabs")
        .track_scroll(&this.tabs_ui.scroll)
        .selected_index(this.active)
        .children(tabs)
        .on_click(cx.listener(|this, i: &usize, window, cx| this.select(*i, window, cx)))
        .when(inset > px(0.0), |bar| {
            bar.prefix(space("buttons").flex_none().w(inset))
        })
        .map(|bar| match full {
            true => bar
                .last_empty_space(div())
                .suffix(suffix.child(plus).child(bell)),
            // In the tabs' row, after the last one. The row shows it
            // only with something at the bar's end. The rest of the row
            // after it is empty space.
            false => bar
                .last_empty_space(
                    div()
                        .flex()
                        .flex_1()
                        .h_full()
                        .items_center()
                        .child(plus)
                        .child(space("space")),
                )
                .suffix(suffix.child(bell)),
        })
}
