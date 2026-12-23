//! A repo's tab, laid out: the top bar, the canvas, the side panels on
//! its right, each with an edge to drag, and over them a dialog, an
//! overlay and toasts. The keys of the whole tab come here, to its root.
//!
//! Each slot has a list, and a feature adds one line to it: its panel in
//! [`Tab::side_panels`], its dialog in [`Tab::dialog`], its overlay in
//! [`Tab::overlay`], its toast in [`Tab::toasts`], its keys in
//! [`Tab::render`]'s list.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::canvas::CanvasView;
use crate::decor::{DecorView, Part};
use crate::diff::DiffPanel;
use crate::frames::Frames;
use crate::keys::{self, Close, Refresh, Shortcuts};
use crate::repo::model::{Dialog, Model, Overlay};
use crate::repo::top_bar::top_bar;
use crate::saved_view;
use crate::server::Server;
use crate::theme::Palette;
use crate::themes::logic::Decor;
use crate::widgets::{spot, toast};

/// A side panel is at least this wide, and at most this.
const PANEL_MIN: f32 = 320.0;
const PANEL_MAX: f32 = 1600.0;
/// Room the canvas keeps, however wide the panels get.
const CANVAS_MIN: f32 = 240.0;

/// A side panel that shows.
struct Side {
    /// Its name in the saved view's widths.
    name: &'static str,
    view: AnyView,
    /// Its width before it was dragged.
    start: f32,
    /// Left of the canvas, with its edge to drag on its right.
    left: bool,
}

/// A drag of a side panel's inner edge.
struct Resize {
    name: &'static str,
    start: Pixels,
    width: f32,
    /// The panel is left of the canvas: dragging right widens it.
    left: bool,
}

pub struct Tab {
    pub model: Entity<Model>,
    canvas: Entity<CanvasView>,
    /// The diff panel: `files` in the saved view.
    files: Entity<DiffPanel>,
    comments: Entity<crate::comments::panel::CommentsPanel>,
    /// The filter panel: `filters` in the saved view.
    filters: Entity<crate::filters::FilterPanel>,
    history: Entity<crate::live::panel::HistoryPanel>,
    summary: Entity<crate::summary::panel::SummaryPanel>,
    /// The Standard view's page, in the canvas's place while it shows.
    page: Entity<crate::standard::page::Page>,
    /// The theme's strip under the top bar, and what is behind the canvas.
    trim: Entity<DecorView>,
    sky: Entity<DecorView>,
    focus: FocusHandle,
    resize: Option<Resize>,
    _model: Subscription,
}

impl Tab {
    /// A tab on `repos`: one, or several on one canvas. `asked` is the
    /// range to show, or `None` for the repo's own.
    pub fn new(
        server: Server,
        repos: Vec<String>,
        asked: Option<crate::graph::DiffRange>,
        frames: Rc<Frames>,
        cx: &mut Context<Self>,
    ) -> Self {
        let sources = repos.into_iter().map(|r| (r, asked.clone())).collect();
        Self::with_sources(server, sources, frames, cx)
    }

    /// A tab on `sources`, each a repo's path and its own range, or
    /// `None` for the repo's own: like several pull requests from
    /// different repos on one canvas.
    pub fn with_sources(
        server: Server,
        sources: Vec<(String, Option<crate::graph::DiffRange>)>,
        frames: Rc<Frames>,
        cx: &mut Context<Self>,
    ) -> Self {
        let grouping = saved_view::saved(cx).group_by.unwrap_or_default();
        let model = cx.new(|cx| Model::new(server, sources, grouping, cx));
        let focus = cx.focus_handle();
        let files = cx.new(|cx| DiffPanel::new(model.clone(), cx));
        crate::filters::start_open(&model, cx);
        let filters = cx.new(|cx| crate::filters::FilterPanel::new(model.clone(), cx));
        let history = cx.new(|cx| crate::live::panel::HistoryPanel::new(model.clone(), cx));
        let canvas = cx
            .new(|cx| CanvasView::new(model.clone(), focus.clone(), frames, files.downgrade(), cx));
        let comments = cx.new(|cx| {
            crate::comments::panel::CommentsPanel::new(model.clone(), files.downgrade(), cx)
        });
        let summary = cx.new(|cx| {
            crate::summary::panel::SummaryPanel::new(model.clone(), files.downgrade(), cx)
        });
        let page = cx.new(|cx| crate::standard::page::Page::new(model.clone(), cx));
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        model.update(cx, |m, cx| m.load_editors(cx));
        Tab {
            model,
            canvas,
            files,
            comments,
            filters,
            history,
            summary,
            page,
            trim: cx.new(|_| DecorView::new(Part::Trim)),
            sky: cx.new(|_| DecorView::new(Part::Sky)),
            focus,
            resize: None,
            _model: observe,
        }
    }

    /// The repos' folders, as they were opened.
    pub fn paths(&self, cx: &App) -> Vec<String> {
        self.model
            .read(cx)
            .repos
            .iter()
            .map(|r| r.path.clone())
            .collect()
    }

    pub fn name(&self, cx: &App) -> SharedString {
        self.model.read(cx).tab_name()
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// The canvas, for `shot`.
    pub fn canvas(&self) -> Entity<CanvasView> {
        self.canvas.clone()
    }

    /// The file panel, for `shot`.
    pub fn files(&self) -> Entity<DiffPanel> {
        self.files.clone()
    }

    /// The Standard view's page.
    pub fn page(&self) -> Entity<crate::standard::page::Page> {
        self.page.clone()
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| m.reload(cx));
    }

    /// The side panels that show, left to right. One line per panel.
    /// The Summary panel sits left of the canvas, with its steps; the
    /// others right of it. The range drawer opens over them all.
    fn side_panels(&self, window: &Window, cx: &App) -> Vec<Side> {
        let wide = window.viewport_size().width.as_f32();
        let mut sides = Vec::new();
        if self.model.read(cx).summary.open {
            sides.push(Side {
                name: "summary",
                view: self.summary.clone().into(),
                start: 360.0,
                left: true,
            });
        }
        // In Diff the cards show the code, and the Standard view's page
        // shows every file: no file panel.
        let m = self.model.read(cx);
        let diff = m.options.grouping == kopling_canvas::Grouping::Diff || m.standard.on;
        if self.files.read(cx).is_open() && !diff {
            // About half the window. In close-up, about two thirds, with
            // its own width kept.
            let (name, start) = match self.model.read(cx).close_up() {
                true => ("close-up", (wide * 0.66).round()),
                false => ("files", (wide * 0.48).min(820.0).round()),
            };
            sides.push(Side {
                name,
                view: self.files.clone().into(),
                start,
                left: false,
            });
        }
        if self.model.read(cx).filters.open {
            sides.push(Side {
                name: "filters",
                view: self.filters.clone().into(),
                start: 248.0,
                left: false,
            });
        }
        if self.model.read(cx).comments.open {
            sides.push(Side {
                name: "comments",
                view: self.comments.clone().into(),
                start: 300.0,
                left: false,
            });
        }
        if self.model.read(cx).live.history_open {
            sides.push(Side {
                name: "history",
                view: self.history.clone().into(),
                start: 280.0,
                left: false,
            });
        }
        sides
    }

    /// Esc: the dialog or the overlay first, then one side panel each
    /// time, the leftmost first, then the selection, then the picked
    /// step of the summary.
    fn close_next(&mut self, window: &Window, cx: &mut Context<Self>) {
        let m = self.model.read(cx);
        let on_top = m.dialog.is_some() || m.overlay.is_some();
        let step = m.picked_step().is_some() && m.selected.is_none();
        let first = self.side_panels(window, cx).first().map(|s| s.name);
        self.model.update(cx, |m, cx| match first {
            _ if on_top => m.close_top(cx),
            None if step => {
                m.pick_step(None, cx);
            }
            Some("filters") => m.toggle_filters(cx),
            Some("comments") => m.toggle_comments(cx),
            Some("summary") => m.toggle_summary(cx),
            Some("history") => m.toggle_history(cx),
            // The file panel closes with its file let go.
            _ => m.close_top(cx),
        });
    }

    /// The dialog that shows, if any. One line per kind.
    fn dialog(&self, pal: Palette, cx: &App) -> Option<AnyElement> {
        let model = self.model.clone();
        let close =
            Box::new(move |_: &mut Window, cx: &mut App| model.update(cx, |m, cx| m.close_top(cx)));
        Some(match self.model.read(cx).dialog? {
            Dialog::OpenRepo => crate::home::dialog(&self.model, pal, close, cx)?,
            Dialog::Sent => crate::comments::sent::dialog_of(&self.model, pal, close, cx)?,
            Dialog::Git => crate::git::dialog_of(&self.model, pal, cx)?,
            Dialog::Editor => crate::editor::dialog_of(&self.model, pal, close, cx)?,
            Dialog::Settings => crate::settings::dialog_of(&self.model, cx)?,
            Dialog::Review => crate::github::review::dialog_of(&self.model, pal, close, cx)?,
            Dialog::Agents => crate::agents::picker::dialog_of(&self.model, pal, close, cx)?,
        })
    }

    /// The overlay that shows, if any. One line per kind.
    fn overlay(&self, cx: &App) -> Option<AnyElement> {
        match self.model.read(cx).overlay? {
            Overlay::Range => crate::range::overlay(&self.model, cx),
            Overlay::Find => crate::find::overlay(&self.model, cx),
        }
    }

    /// The toasts that show, bottom up. One line per toast.
    fn toasts(&self, pal: Palette, cx: &App) -> Vec<AnyElement> {
        let m = self.model.read(cx);
        let mut toasts = Vec::new();
        if let (Some(e), Some(_)) = (&m.error, &m.world) {
            let model = self.model.clone();
            let close = Box::new(move |_: &mut Window, cx: &mut App| {
                model.update(cx, |m, cx| m.dismiss_error(cx))
            });
            let note = format!("Couldn't reload: {e}");
            toasts
                .push(toast("close-reload-note", pal.removed, pal, close, note).into_any_element());
        }
        toasts.extend(crate::live::toast_of(&self.model, pal, cx));
        toasts.extend(crate::git::toast_of(&self.model, pal, cx));
        toasts.extend(crate::editor::toast_of(&self.model, pal, cx));
        toasts
    }

    /// How wide `side` is, in a window `wide` pixels wide.
    fn width_of(side: &Side, wide: f32, cx: &App) -> f32 {
        let width = saved_view::width(side.name, cx).unwrap_or(side.start);
        clamp(side.name, width, wide)
    }

    /// Drags a side panel's inner edge, which makes it wider toward the
    /// canvas.
    fn on_resize(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(resize) = &self.resize else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.end_resize(cx);
            return;
        }
        let moved = (resize.start - e.position.x).as_f32();
        let width = resize.width + if resize.left { -moved } else { moved };
        // Kept inside its limits, so dragging back takes hold at once.
        let width = clamp(resize.name, width, window.viewport_size().width.as_f32());
        saved_view::set_width(resize.name, width, cx);
        cx.notify();
    }

    /// Ends a drag of a panel's edge, and saves the width it left.
    fn end_resize(&mut self, cx: &mut Context<Self>) {
        if let Some(resize) = self.resize.take() {
            let server = self.model.read(cx).server.clone();
            saved_view::save_width(&server, resize.name, cx);
            cx.notify();
        }
    }

    /// A side panel, with its edge to drag.
    fn side(&self, side: Side, width: f32, pal: Palette, cx: &mut Context<Self>) -> Div {
        let name = side.name;
        let left = side.left;
        let dragging = self.resize.as_ref().is_some_and(|r| r.name == name);
        let edge = div()
            .id(name)
            .absolute()
            .map(|el| {
                if left {
                    el.right(px(-3.0))
                } else {
                    el.left(px(-3.0))
                }
            })
            .top_0()
            .bottom_0()
            .w(px(6.0))
            .cursor_col_resize()
            .hover(|el| el.bg(pal.accent.opacity(0.6)))
            .when(dragging, |el| el.bg(pal.accent.opacity(0.6)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    // A double-click puts the panel back to its first
                    // width.
                    if e.click_count == 2 {
                        this.resize = None;
                        let server = this.model.read(cx).server.clone();
                        saved_view::reset_width(&server, name, cx);
                        cx.notify();
                        return;
                    }
                    this.resize = Some(Resize {
                        name,
                        start: e.position.x,
                        width,
                        left,
                    });
                    cx.notify();
                }),
            )
            .tooltip(crate::widgets::note(
                "Drag to resize. Double-click to reset.",
                "",
            ));
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h_full()
            .map(|el| {
                if left {
                    el.border_r_1()
                } else {
                    el.border_l_1()
                }
            })
            .border_color(pal.border)
            // Drawn again only when the panel changes, not each frame the
            // canvas moves.
            .child(side.view.cached(StyleRefinement::default().size_full()))
            .child(edge)
            // The file panel is the same spot, wide or not: the tutorial
            // points at it.
            .map(|el| match name {
                "close-up" => spot(el, "side:files"),
                _ => spot(el, format!("side:{name}")),
            })
    }
}

/// A panel's width kept inside its limits, in a window `wide` wide.
fn clamp(name: &str, width: f32, wide: f32) -> f32 {
    let (min, max) = limits(name);
    let room = (wide - CANVAS_MIN).clamp(0.0, max);
    width.min(room).max(min.min(room))
}

/// How narrow and how wide a panel can be, for a panel that isn't the
/// default.
fn limits(name: &str) -> (f32, f32) {
    match name {
        "filters" => (200.0, 520.0),
        "summary" => (240.0, 640.0),
        _ => (PANEL_MIN, PANEL_MAX),
    }
}

impl Render for Tab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let wide = window.viewport_size().width.as_f32();
        let (mut lefts, mut sides) = (Vec::new(), Vec::new());
        for side in self.side_panels(window, cx) {
            let width = Self::width_of(&side, wide, cx);
            let left = side.left;
            let el = self.side(side, width, pal, cx);
            if left { lefts.push(el) } else { sides.push(el) }
        }
        let toasts = self.toasts(pal, cx);
        let standard = self.model.read(cx).standard.on;
        // The page, or the canvas: drawn again only when it notifies, as
        // the canvas does each frame it moves, not each frame something
        // else moves, like the language servers' spinner.
        let main: AnyView = match standard {
            true => self.page.clone().into(),
            false => self.canvas.clone().into(),
        };
        div()
            .id("tab")
            // With a dialog open, keys you type and arrows don't reach
            // the canvas behind it, even before a field in it has the
            // focus, as while a review dialog asks GitHub.
            .key_context(if self.model.read(cx).dialog.is_some() {
                KeyContext::parse(&format!("{} {}", keys::TAB, keys::DIALOG)).unwrap_or_default()
            } else {
                KeyContext::parse(keys::TAB).unwrap_or_default()
            })
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            // No background: the window's is behind it. Each layer that
            // fills the window costs the GPU time on every frame.
            // The keys, one line per view that takes some.
            .map(|el| match standard {
                true => crate::standard::page::keys(el, &self.page, cx),
                false => DiffPanel::keys(CanvasView::keys(el, &self.canvas), &self.files, cx),
            })
            .map(|el| crate::standard::keys(el, &self.model))
            .map(|el| crate::range::keys(el, &self.model, cx))
            .map(|el| crate::find::keys(el, &self.model, cx))
            .map(|el| crate::grouping::keys(el, &self.model))
            .map(|el| crate::comments::keys(el, &self.model))
            .map(|el| crate::filters::keys(el, &self.model))
            .map(|el| crate::live::keys(el, &self.model))
            .map(|el| crate::summary::keys(el, &self.model))
            .map(|el| crate::steps::keys(el, &self.model))
            .map(|el| crate::reading::keys(el, &self.model))
            .map(|el| crate::git::keys(el, &self.model, cx))
            .map(|el| crate::lsp::keys(el, &self.model, cx))
            .map(|el| crate::menu::keys(el, &self.model, cx))
            .map(|el| crate::settings::keys(el, &self.model))
            .map(|el| crate::moving::keys(el, &self.model))
            .map(|el| crate::github::review::keys(el, &self.model, cx))
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close_next(window, cx)))
            .on_action(cx.listener(|this, _: &Shortcuts, window, cx| {
                this.model.update(cx, |m, cx| {
                    m.open_settings(crate::settings::Section::Shortcuts, window, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.reload(cx)))
            .on_mouse_move(cx.listener(Self::on_resize))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_resize(cx)),
            )
            .child(top_bar(&self.model, wide, pal, cx))
            .when(pal.decor != Decor::None, |el| {
                el.child(div().flex_none().w_full().child(self.trim.clone()))
            })
            // Bars under the top bar, one line each.
            .children(crate::steps::bar(&self.model, pal, cx).map(|b| spot(b, "steps")))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    // Drawn again only when the canvas notifies, as it
                    // does each frame it moves, not each frame something
                    // else moves, like the language servers' spinner.
                    .children(lefts)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .relative()
                            .when(pal.decor == Decor::Christmas && !standard, |el| {
                                el.child(div().absolute().inset_0().child(self.sky.clone()))
                            })
                            .child(main.cached(StyleRefinement::default().size_full()))
                            .children(crate::progress::top_bar(&self.model, pal, cx)),
                    )
                    .children(sides),
            )
            .children(self.overlay(cx))
            .when(!toasts.is_empty(), |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(24.0))
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .children(toasts),
                )
            })
            .children(self.dialog(pal, cx))
            .children(crate::tutorial::overlay(&self.model, window, cx))
    }
}
