//! Pick what to compare: the range button in the top bar, and **G**, open
//! a drawer with the branch graph. Click a commit, shift-click a second
//! one, click a branch name, or **Uncommitted changes** at the top. The
//! canvas then loads that range. The drawer's other tab lists the repo's
//! worktrees.
//!
//! - [`lanes`]: the graph's logic, with no GPUI.
//! - [`drawer`]: the drawer.
//! - [`keys`]: moving through the commits with the keys, with no GPUI.

pub mod drawer;
pub mod keys;
pub mod lanes;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::graph::DiffRange;
use crate::keys::{Close, PickChanges};
use crate::repo::model::{Model, Overlay};
use crate::theme::Palette;
use crate::widgets::spot;
use drawer::Drawer;

/// The range picker's part of a tab's model.
#[derive(Default)]
pub struct State {
    /// The drawer, while it shows. Made fresh each time it opens.
    pub drawer: Option<Entity<Drawer>>,
    /// The repo the drawer is for, by its index in the tab.
    pub repo: usize,
    /// The repo chip under the mouse, with several repos.
    pub hovered: Option<usize>,
}

impl Model {
    /// The repo to light on the canvas: the one whose chip is under the
    /// mouse, or whose drawer is open. Its key, with the `/` after it.
    /// The rest of the canvas fades.
    pub fn lit_repo(&self) -> Option<(usize, String)> {
        if !self.several() {
            return None;
        }
        let i = self
            .range
            .hovered
            .or(self.range_open().then_some(self.range.repo))?;
        Some((i, format!("{}/", self.repos.get(i)?.key)))
    }

    /// The mouse went on or off repo `i`'s chip.
    pub fn hover_repo(&mut self, i: usize, on: bool, cx: &mut Context<Self>) {
        let now = if on {
            Some(i)
        } else {
            self.range.hovered.filter(|&h| h != i)
        };
        if now != self.range.hovered {
            self.range.hovered = now;
            cx.notify();
        }
    }

    /// The range that shows, or the one picked and loading: of the
    /// drawer's repo.
    pub fn shown_range(&self) -> Option<&DiffRange> {
        let repo = self.repo_at(self.range.repo);
        repo.asked.as_ref().or(repo.range.as_ref())
    }

    /// Whether the range drawer shows.
    pub fn range_open(&self) -> bool {
        self.overlay == Some(Overlay::Range)
    }

    /// Opens the range drawer, or closes it. `back` gets the focus when
    /// it closes. It opens once the range is known. With several repos,
    /// it is the drawer of the open file's repo.
    pub fn toggle_range(&mut self, back: Option<FocusHandle>, cx: &mut Context<Self>) {
        let repo = self.active_repo();
        self.toggle_range_of(repo, back, cx);
    }

    /// Opens repo `index`'s range drawer, or closes the one that shows.
    pub fn toggle_range_of(
        &mut self,
        index: usize,
        back: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) {
        if self.range_open() {
            let same = self.range.repo == index;
            self.close_range(cx);
            if same {
                return;
            }
        }
        self.range.repo = index.min(self.repos.len() - 1);
        if self.shown_range().is_none() {
            return;
        }
        let model = cx.entity().downgrade();
        let repo = self.repo_at(self.range.repo).path.clone();
        let server = self.server.clone();
        let seen = drawer::graph_key(self);
        self.range.drawer = Some(cx.new(|cx| Drawer::new(model, server, repo, back, seen, cx)));
        self.overlay = Some(Overlay::Range);
        cx.notify();
    }

    /// Closes the range drawer.
    pub fn close_range(&mut self, cx: &mut Context<Self>) {
        if self.range_open() {
            self.overlay = None;
        }
        self.range.drawer = None;
        cx.notify();
    }

    /// Shows `range` on the canvas. It loads at once.
    pub fn pick_range(&mut self, range: DiffRange, cx: &mut Context<Self>) {
        if self.shown_range() == Some(&range) {
            return;
        }
        // The other repos keep the range they show.
        self.keep_ranges();
        let i = self.range.repo.min(self.repos.len() - 1);
        self.repos[i].asked = Some(range);
        self.steps.reset();
        self.reload(cx);
    }

    /// A `kopling` run asked for this repo: show the range it asked for,
    /// which `/api/repo` gives, in place of the one picked here.
    pub fn take_run_range(&mut self, cx: &mut Context<Self>) {
        for r in &mut self.repos {
            r.asked = None;
        }
        self.steps.reset();
        self.reload(cx);
    }
}

/// The range in the top bar, and the orange dot when there are
/// uncommitted changes. A click opens the drawer. It goes after the
/// repo's name.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> impl IntoElement {
    let m = model.read(cx);
    let label = m
        .shown_range()
        .map(|r| r.label())
        .unwrap_or_else(|| "Loading…".into());
    let dirty = m
        .repo_at(m.range.repo)
        .info
        .as_ref()
        .is_some_and(|i| i.dirty);
    let open = m.range_open();
    let model = model.clone();
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .flex_none()
                .text_size(px(18.0))
                .text_color(pal.border)
                .child("/"),
        )
        .child(spot(
            div()
                .id("range")
                .min_w_0()
                .truncate()
                .py(px(2.0))
                .border_b_1()
                .border_dashed()
                .border_color(transparent_black())
                .text_color(if open { pal.text } else { pal.muted })
                .cursor_pointer()
                .hover(|el| el.text_color(pal.text).border_color(pal.muted))
                .child(label)
                .tooltip(crate::widgets::note("Branches and commits", "pick-changes"))
                .on_click(move |_, window, cx| {
                    let back = window.focused(cx);
                    model.update(cx, |m, cx| m.toggle_range(back, cx));
                }),
            "range",
        ))
        .when(dirty, |el| {
            el.child(
                div()
                    .flex_none()
                    .size(px(8.0))
                    .rounded_full()
                    .bg(pal.modified),
            )
        })
}

/// The drawer, over the canvas, when it shows. Its line in `Tab::overlay`.
pub fn overlay(model: &Entity<Model>, cx: &App) -> Option<AnyElement> {
    let drawer = model.read(cx).range.drawer.clone()?;
    // Drawn again only when it changes, not each frame the canvas moves.
    let view = AnyView::from(drawer).cached(StyleRefinement::default().size_full());
    Some(
        div()
            .absolute()
            .top(px(drawer::TOP))
            .left_0()
            .right_0()
            .bottom_0()
            .child(view)
            .into_any_element(),
    )
}

/// The range picker's keys, on the tab's root: **G** opens and closes the
/// drawer. Esc drops a range's start mark before it closes anything.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>, cx: &App) -> E {
    let toggle = model.clone();
    let el = el.on_action(move |_: &PickChanges, window, cx| {
        let back = window.focused(cx);
        toggle.update(cx, |m, cx| m.toggle_range(back, cx));
    });
    let m = model.read(cx);
    // A dialog over the drawer closes first.
    let Some(drawer) = m
        .range
        .drawer
        .clone()
        .filter(|_| m.range_open() && m.dialog.is_none())
    else {
        return el;
    };
    let closing = drawer.clone();
    let el = el.on_action(move |_: &Close, window, cx| {
        closing.update(cx, |d, cx| {
            // A search clears first, then a start mark.
            if !d.clear_search(window, cx) && !d.drop_pending(cx) {
                // Closed here, so the focus goes back from a text field.
                d.close(window, cx);
            }
        })
    });
    // The git menu over the drawer has the keys while it is open.
    if m.git.menu_open {
        return el;
    }
    list_keys(el, drawer)
}

/// The commit list's keys, while the drawer shows its commits: the
/// arrows, Page Up and Down, Home and End move through the rows, Enter
/// picks one, and / or Ctrl+F (Cmd+F) goes to the search box. The arrows
/// and the rest are bound to scroll and pan: taken before those.
fn list_keys<E: InteractiveElement>(el: E, drawer: Entity<Drawer>) -> E {
    use crate::keys::{
        Bottom, FindFile, PageDown, PageUp, PanDown, PanUp, ScrollDown, ScrollUp, Top,
    };
    use gpui_kit::component::input::MoveDown;
    use keys::Move;

    let mut el = el;
    el = capture_move::<ScrollDown, _>(el, &drawer, Move::Down);
    el = capture_move::<PanDown, _>(el, &drawer, Move::Down);
    el = capture_move::<ScrollUp, _>(el, &drawer, Move::Up);
    el = capture_move::<PanUp, _>(el, &drawer, Move::Up);
    el = capture_move::<PageDown, _>(el, &drawer, Move::PageDown);
    el = capture_move::<PageUp, _>(el, &drawer, Move::PageUp);
    el = capture_move::<Top, _>(el, &drawer, Move::Home);
    el = capture_move::<Bottom, _>(el, &drawer, Move::End);
    // Down in the search box goes to the first row.
    let down = drawer.clone();
    let el = el.capture_action(move |_: &MoveDown, window, cx| {
        let d = down.read(cx);
        if !d.on_commits() || !d.search_focused(window, cx) {
            return;
        }
        cx.stop_propagation();
        down.update(cx, |d, cx| d.move_keys(Move::Down, window, cx));
    });
    // / goes to the search, not to the canvas's file search behind.
    let find = drawer.clone();
    let el = el.capture_action(move |_: &FindFile, window, cx| {
        if !find.read(cx).on_commits() {
            return;
        }
        cx.stop_propagation();
        find.update(cx, |d, cx| d.focus_search(window, cx));
    });
    el.capture_key_down(move |e: &KeyDownEvent, window, cx| {
        let d = drawer.read(cx);
        if !d.on_commits() {
            return;
        }
        let k = &e.keystroke;
        let m = &k.modifiers;
        let cmd = if crate::keys::MAC {
            m.platform
        } else {
            m.control
        };
        if cmd && !m.alt && !m.shift && k.key == "f" {
            cx.stop_propagation();
            drawer.update(cx, |d, cx| d.focus_search(window, cx));
            return;
        }
        if m.control || m.alt || m.platform || d.search_focused(window, cx) {
            return;
        }
        if k.key == "enter" {
            if drawer.update(cx, |d, cx| d.pick_cursor(m.shift, window, cx)) {
                cx.stop_propagation();
            }
        } else if let Some(mv) = keys::Move::of(&k.key) {
            cx.stop_propagation();
            drawer.update(cx, |d, cx| d.move_keys(mv, window, cx));
        }
    })
}

/// Takes action `A` before the canvas does, as move `mv` in the list.
fn capture_move<A: Action, E: InteractiveElement>(
    el: E,
    drawer: &Entity<Drawer>,
    mv: keys::Move,
) -> E {
    let drawer = drawer.clone();
    el.capture_action(move |_: &A, window, cx| {
        if !drawer.read(cx).on_commits() {
            return;
        }
        cx.stop_propagation();
        drawer.update(cx, |d, cx| d.move_keys(mv, window, cx));
    })
}
