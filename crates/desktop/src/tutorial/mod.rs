//! The tutorial: a guided tour of the canvas, on a demo project.
//!
//! - [`steps`]: each step's words and what it points at, and where the
//!   box goes (no GPUI).
//! - [`offer`]: "New to kopling?", once, on a fresh install.
//! - [`panel`]: Settings › Tutorial.
//!
//! A tour runs in one tab ([`State`]). Each step points at a part of the
//! tab: a spot a view named with `widgets::spot`, or a card on the
//! canvas. While a tour runs, `widgets::spot` keeps where the spots in
//! [`steps::SPOTS`] were drawn; else it keeps nothing.
//!
//! [`StartTour`] builds a demo on the server (`/api/tutorial/start`) and
//! opens it: part 1 in a new tab, part 2 in place of the tab in front.
//! The window takes it, in `app.rs`.

pub mod offer;
pub mod panel;
pub mod steps;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use kopling_canvas::{Grouping, NodeKind};

use crate::api;
use crate::app::Kopling;
use crate::canvas::CanvasView;
use crate::graph::DiffRange;
use crate::keys::{DIALOG, TEXT_FIELD};
use crate::repo::model::Model;
use crate::repo::tab::Tab;
use crate::settings::look::{self, Look};
use crate::theme::Palette;
use crate::widgets::spot;
use steps::{Rect, Setup, Step, Target};

/// Starts a part of the tour: 1 on the recipes demo, in a new tab; 2 on
/// the contracts demo, in place of the tab in front.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = kopling, no_json)]
pub struct StartTour(pub u8);

/// The box is this wide, as `.tour-box`.
const BOX_WIDE: f32 = 340.0;

thread_local! {
    /// How many tours run, in every tab.
    static RUNNING: Cell<usize> = const { Cell::new(0) };
    /// Counts the tab's draws while a tour shows.
    static FRAME: Cell<u64> = const { Cell::new(0) };
    /// Where each spot a step points at was drawn, and in which draw.
    static SEEN: RefCell<HashMap<&'static str, (Bounds<Pixels>, u64)>> =
        RefCell::new(HashMap::new());
}

/// Whether `widgets::spot` should keep where `name` is: a tour runs, and
/// a step points at it.
pub fn wants(name: &str) -> bool {
    RUNNING.with(|r| r.get() > 0) && steps::SPOTS.contains(&name)
}

/// `widgets::spot` drew `name` at `bounds`.
pub fn seen(name: &str, bounds: Bounds<Pixels>) {
    if let Some(name) = steps::SPOTS.iter().find(|s| **s == name) {
        let frame = FRAME.with(Cell::get);
        SEEN.with(|s| s.borrow_mut().insert(name, (bounds, frame)));
    }
}

/// Counts a running tour while it lives.
struct Running;

impl Running {
    fn new() -> Self {
        RUNNING.with(|r| r.set(r.get() + 1));
        Running
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.with(|r| r.set(r.get().saturating_sub(1)));
        if RUNNING.with(Cell::get) == 0 {
            SEEN.with(|s| s.borrow_mut().clear());
        }
    }
}

/// The tab's part: its tour, while it shows.
#[derive(Default)]
pub struct State {
    pub tour: Option<Tour>,
}

pub struct Tour {
    /// 1 or 2.
    pub part: u8,
    pub steps: Vec<Step>,
    pub index: usize,
    canvas: WeakEntity<CanvasView>,
    /// The ring, in the tab, as of the last draw. `None`: no target.
    ring: Rc<Cell<Option<Rect>>>,
    /// The tab's place in the window, as of the last draw.
    area: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// How tall the box was drawn.
    tall: Rc<Cell<f32>>,
    /// The live step's change to a demo file, waiting.
    touch: Option<Task<()>>,
    _running: Running,
    _keys: Subscription,
}

impl Tour {
    pub fn step(&self) -> &Step {
        &self.steps[self.index.min(self.steps.len() - 1)]
    }
}

/// Starts the tour in `tab`, at its first step.
pub fn begin(tab: &Entity<Tab>, part: u8, github: bool, cx: &mut App) {
    let t = tab.read(cx);
    let (model, canvas, focus) = (t.model.clone(), t.canvas().downgrade(), t.focus_handle());
    let keys = keys(model.downgrade(), focus, cx);
    model.update(cx, |m, cx| {
        m.tutorial.tour = Some(Tour {
            part,
            steps: steps::steps(part, github),
            index: 0,
            canvas,
            ring: Rc::new(Cell::new(None)),
            area: Rc::new(Cell::new(None)),
            tall: Rc::new(Cell::new(180.0)),
            touch: None,
            _running: Running::new(),
            _keys: keys,
        });
        m.enter_step(cx);
    });
}

/// Builds a demo and opens it with the tour on. The window's handler of
/// [`StartTour`]. Until it is ready, and if it fails, the offer's corner
/// says so.
pub fn start(k: &mut Kopling, part: u8, window: &mut Window, cx: &mut Context<Kopling>) {
    let Some(server) = k.server().cloned() else {
        return;
    };
    let github = crate::github::hub(cx).and_then(|h| h.read(cx).enabled) == Some(true);
    let offer = k.offer();
    if let Some(o) = &offer {
        o.update(cx, |o, cx| o.note(Some(offer::Note::Starting), cx));
    }
    let demo = if part == 2 { "contracts" } else { "recipes" };
    let work = cx.background_spawn(async move { api::tutorial::start(&server, demo) });
    cx.spawn_in(window, async move |this, cx| {
        let built = work.await;
        let _ = this.update_in(cx, |k, window, cx| {
            let note = match built {
                Ok(repos) => {
                    let asked = match part {
                        2 => DiffRange::Uncommitted,
                        _ => DiffRange::Branch {
                            base: steps::BASE.to_string(),
                        },
                    };
                    if let Some(tab) = k.open_tour_tab(repos, asked, part == 2, window, cx) {
                        begin(&tab, part, github, cx);
                    }
                    None
                }
                Err(e) => Some(offer::Note::Failed(match part {
                    2 => format!("Could not start part 2: {e:#}"),
                    _ => format!("Could not start the tutorial: {e:#}"),
                })),
            };
            if let Some(o) = &offer {
                o.update(cx, |o, cx| o.note(note, cx));
            }
        });
    })
    .detach();
}

/// Enter or → goes on, ← goes back, Esc ends it, while the tab has the
/// focus and no text field or dialog does. Other keys do nothing then,
/// so they don't act on the canvas behind it. Keys with Ctrl, Alt or Cmd go
/// through.
fn keys(model: WeakEntity<Model>, focus: FocusHandle, cx: &mut App) -> Subscription {
    cx.intercept_keystrokes(move |e, window, cx| {
        if !focus.contains_focused(window, cx) {
            return;
        }
        let typing = window
            .context_stack()
            .iter()
            .any(|c| c.contains(TEXT_FIELD) || c.contains(DIALOG));
        let Some(model) = model.upgrade() else {
            return;
        };
        if typing || model.read(cx).tutorial.tour.is_none() {
            return;
        }
        let k = &e.keystroke;
        let m = &k.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        match k.key.as_str() {
            "enter" | "right" if !m.shift => primary(&model, window, cx),
            "left" if !m.shift => model.update(cx, |m, cx| m.tour_back(cx)),
            "escape" => model.update(cx, |m, cx| m.end_tour(cx)),
            "tab" | "space" => return,
            _ => {}
        }
        cx.stop_propagation();
    })
}

/// The main button: Next, Done, or Show me, which starts part 2.
fn primary(model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let part2 = model
        .read(cx)
        .tutorial
        .tour
        .as_ref()
        .is_some_and(|t| t.step().offers_part2);
    if part2 {
        window.dispatch_action(Box::new(StartTour(2)), cx);
    } else {
        model.update(cx, |m, cx| m.tour_next(cx));
    }
}

impl Model {
    /// The next step, or the end after the last.
    pub fn tour_next(&mut self, cx: &mut Context<Self>) {
        let Some(t) = &self.tutorial.tour else {
            return;
        };
        if t.index + 1 >= t.steps.len() {
            return self.end_tour(cx);
        }
        self.leave_step(cx);
        if let Some(t) = &mut self.tutorial.tour {
            t.index += 1;
        }
        self.enter_step(cx);
    }

    pub fn tour_back(&mut self, cx: &mut Context<Self>) {
        if self.tutorial.tour.as_ref().is_none_or(|t| t.index == 0) {
            return;
        }
        self.leave_step(cx);
        if let Some(t) = &mut self.tutorial.tour {
            t.index -= 1;
        }
        self.enter_step(cx);
    }

    pub fn end_tour(&mut self, cx: &mut Context<Self>) {
        self.leave_step(cx);
        self.tutorial.tour = None;
        cx.notify();
    }

    /// Undoes what the step showing asked to undo as it goes.
    fn leave_step(&mut self, cx: &mut Context<Self>) {
        let Some(t) = &mut self.tutorial.tour else {
            return;
        };
        t.touch = None;
        if t.step().setup == Setup::Summary && self.summary.open {
            self.toggle_summary(cx);
        }
    }

    /// Sets the canvas up as the step needs, as its `enter` does.
    fn enter_step(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = self.tutorial.tour.as_ref().map(|t| t.step().setup) else {
            return;
        };
        // The tour shows the canvas: in this tab only, not saved.
        if self.standard.on {
            self.standard.on = false;
        }
        match setup {
            Setup::Nothing => {}
            Setup::Canvas => self.tour_canvas(cx),
            Setup::Open(path) => {
                self.tour_range(false, cx);
                self.show_filters(false, cx);
                self.select(Some(path.to_string()), cx);
            }
            Setup::Summary => {
                self.tour_canvas(cx);
                if !self.summary.open {
                    self.toggle_summary(cx);
                }
            }
            Setup::Filters => {
                self.tour_canvas(cx);
                self.show_filters(true, cx);
            }
            Setup::Functions => {
                self.tour_canvas(cx);
                self.zoom_to_button(cx);
            }
            Setup::Live => {
                self.close_file(cx);
                self.show_filters(false, cx);
                self.set_grouping(Grouping::Folder, cx);
                self.tour_range(true, cx);
                let server = self.server.clone();
                let touch = cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(1500))
                        .await;
                    let _ = cx
                        .background_spawn(async move { api::tutorial::touch(&server) })
                        .await;
                    // The canvas fits the changed file when live mode
                    // loads it.
                    let _ = this.update(cx, |m, cx| m.fit_when_loaded(cx));
                });
                if let Some(t) = &mut self.tutorial.tour {
                    t.touch = Some(touch);
                }
            }
            Setup::CloseFile => self.close_file(cx),
            Setup::Select(path) => self.select(Some(path.to_string()), cx),
            Setup::Server => {
                let first = self
                    .view
                    .as_ref()
                    .and_then(|v| v.servers.first())
                    .map(|s| s.path.clone());
                self.select(first, cx);
            }
        }
        cx.notify();
    }

    /// Part 1's canvas: the branch, nothing open, folders, no filters,
    /// no summary.
    fn tour_canvas(&mut self, cx: &mut Context<Self>) {
        self.tour_range(false, cx);
        self.close_file(cx);
        self.show_filters(false, cx);
        if self.summary.open {
            self.toggle_summary(cx);
        }
        self.set_grouping(Grouping::Folder, cx);
    }

    /// Shows the branch, or uncommitted changes, if a range shows and it
    /// is another.
    fn tour_range(&mut self, uncommitted: bool, cx: &mut Context<Self>) {
        let Some(shown) = self.shown_range() else {
            return;
        };
        let fits = match shown {
            DiffRange::Uncommitted => uncommitted,
            DiffRange::Branch { .. } => !uncommitted,
            _ => false,
        };
        if !fits {
            self.fit_when_loaded(cx);
            self.pick_range(
                match uncommitted {
                    true => DiffRange::Uncommitted,
                    false => DiffRange::Branch {
                        base: steps::BASE.to_string(),
                    },
                },
                cx,
            );
        }
    }

    /// Fits the canvas once a new world with cards shows, as after a
    /// new range: a new world alone keeps the view where it was.
    fn fit_when_loaded(&mut self, cx: &mut Context<Self>) {
        let Some(canvas) = self.tutorial.tour.as_ref().map(|t| t.canvas.clone()) else {
            return;
        };
        let old = self.world.clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..50 {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let Ok(new) = this.read_with(cx, |m, _| {
                    let w = m.world.clone()?;
                    let same = old.as_ref().is_some_and(|o| std::sync::Arc::ptr_eq(o, &w));
                    (!same && !w.nodes.is_empty()).then_some(())
                }) else {
                    return;
                };
                if new.is_some() {
                    // After the cards glide in.
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    let _ = canvas.update(cx, |c, cx| c.fit_view(cx));
                    return;
                }
            }
        })
        .detach();
    }

    /// Zooms in on the first card with a functions button, once the
    /// canvas has fit itself.
    fn zoom_to_button(&mut self, cx: &mut Context<Self>) {
        let Some(canvas) = self.tutorial.tour.as_ref().map(|t| t.canvas.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let path = this.read_with(cx, |m, _| {
                let world = m.world.clone()?;
                world.nodes.iter().find_map(|n| {
                    crate::functions::button_rect(m, n)?;
                    n.kind.path().map(str::to_string)
                })
            });
            if let Ok(Some(path)) = path {
                let _ = canvas.update(cx, |c, cx| {
                    c.spot(&format!("open:{path}"), cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn show_filters(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.filters.open != on {
            self.toggle_filters(cx);
        }
    }

    /// Closes the open file, and fits the canvas once the panel is gone.
    fn close_file(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_none() {
            return;
        }
        self.select(None, cx);
        let Some(canvas) = self.tutorial.tour.as_ref().map(|t| t.canvas.clone()) else {
            return;
        };
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = canvas.update(cx, |c, cx| c.fit_view(cx));
        })
        .detach();
    }
}

/// The tour over the tab: a ring round what the step points at, the
/// rest dimmed, and a box that says what it is. One line in
/// `Tab::render`, last, so it shows over the panels and dialogs.
pub fn overlay(model: &Entity<Model>, window: &Window, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let tour = m.tutorial.tour.as_ref()?;
    FRAME.with(|f| f.set(f.get() + 1));
    let pal = Palette::of(window);
    let screen = window.viewport_size();
    let area = tour.area.get().map_or(screen, |a| a.size);
    let (aw, ah) = (area.width.as_f32(), area.height.as_f32());
    let wide = BOX_WIDE.min(aw - 32.0);
    let (left, top) = steps::place(tour.ring.get(), wide, tour.tall.get(), aw, ah);
    let step = tour.step().clone();
    let (index, count) = (tour.index, tour.steps.len());
    let buttons = steps::buttons(index, count, &step);

    // The ring, worked out as it paints: the spots and the canvas were
    // placed this draw. When it moved, the box follows next frame.
    let ring = tour.ring.clone();
    let area_cell = tour.area.clone();
    let canvas = tour.canvas.clone();
    let target = step.target;
    let weak = model.downgrade();
    let shade = gpui_kit::black().opacity(0.35);
    let accent = pal.accent;
    let ring_layer = gpui_kit::canvas(
        |_, _, _| {},
        move |area, _, window, cx| {
            let found = weak
                .upgrade()
                .and_then(|m| locate(target, m.read(cx), canvas.upgrade(), cx));
            let (aw, ah) = (area.size.width.as_f32(), area.size.height.as_f32());
            let now = found.map(|b| {
                let local = Rect {
                    x: (b.origin.x - area.origin.x).as_f32(),
                    y: (b.origin.y - area.origin.y).as_f32(),
                    w: b.size.width.as_f32(),
                    h: b.size.height.as_f32(),
                };
                steps::ring_of(local, aw, ah)
            });
            if ring.get() != now || area_cell.get() != Some(area) {
                ring.set(now);
                area_cell.set(Some(area));
                window.request_animation_frame();
            }
            let at = |x: f32, y: f32, w: f32, h: f32| {
                Bounds::new(
                    area.origin + point(px(x), px(y)),
                    size(px(w.max(0.0)), px(h.max(0.0))),
                )
            };
            let Some(r) = now else {
                window.paint_quad(fill(area, shade));
                return;
            };
            let (right, bottom) = (r.x + r.w, r.y + r.h);
            window.paint_quad(fill(at(0.0, 0.0, aw, r.y), shade));
            window.paint_quad(fill(at(0.0, bottom, aw, ah - bottom), shade));
            window.paint_quad(fill(at(0.0, r.y, r.x, r.h), shade));
            window.paint_quad(fill(at(right, r.y, aw - right, r.h), shade));
            window.paint_quad(quad(
                at(r.x, r.y, r.w, r.h),
                px(8.0),
                transparent_black(),
                px(2.0),
                accent,
                BorderStyle::Solid,
            ));
        },
    )
    .absolute()
    .inset_0();

    let on_model = |f: fn(&mut Model, &mut Context<Model>)| {
        let model = model.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| model.update(cx, f)
    };
    let next = model.clone();
    let primary_button = look::button("tour-next", buttons.primary, Look::Primary, true, pal)
        .on_click(move |_, window, cx| primary(&next, window, cx));
    let skip = buttons.skip.then(|| {
        spot(
            div()
                .id("tour-skip")
                .text_color(pal.muted)
                .cursor_pointer()
                .hover(|el| el.text_color(pal.text).underline())
                .child("Skip tour")
                .on_click(on_model(Model::end_tour)),
            "tour-skip",
        )
    });
    let back = buttons.back.then(|| {
        look::button("tour-back", "Back", Look::Plain, true, pal)
            .on_click(on_model(Model::tour_back))
    });
    let finish = buttons.finish.then(|| {
        look::button("tour-finish", "Finish here", Look::Plain, true, pal)
            .on_click(on_model(Model::tour_next))
    });
    // With no Skip tour, Back takes its place on the left, on the step
    // that offers part 2.
    let (left_side, back_right) = match (skip, buttons.finish) {
        (Some(skip), _) => (Some(skip.into_any_element()), back),
        (None, true) => (back.map(IntoElement::into_any_element), None),
        (None, false) => (None, back),
    };
    let row = div()
        .flex()
        .items_center()
        .gap_2()
        .mt(px(14.0))
        .children(left_side)
        .child(div().flex_1())
        .children(back_right)
        .children(finish)
        .child(primary_button);
    let tall = tour.tall.clone();
    let measure = gpui_kit::canvas(
        move |b, window, _| {
            let h = b.size.height.as_f32();
            if (tall.get() - h).abs() > 0.5 {
                tall.set(h);
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    let tour_box = div()
        .id("tour-box")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(wide))
        .px(px(16.0))
        .pt(px(14.0))
        .pb(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .text_color(pal.text)
        .text_size(px(14.0))
        .line_height(relative(1.45))
        .shadow_lg()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .mb_1()
                .text_size(px(12.0))
                .text_color(pal.muted)
                .child(format!("{} of {count}", index + 1)),
        )
        .child(
            div()
                .mb(px(6.0))
                .text_size(px(16.0))
                .font_weight(FontWeight::BOLD)
                .child(step.title),
        )
        .child(div().child(step.text))
        .child(row)
        .child(measure);
    Some(
        div()
            .absolute()
            .inset_0()
            .child(ring_layer)
            .child(tour_box)
            .into_any_element(),
    )
}

/// Where `target` shows in the window, if it does.
fn locate(
    target: Target,
    model: &Model,
    canvas: Option<Entity<CanvasView>>,
    cx: &App,
) -> Option<Bounds<Pixels>> {
    let card = |n: &crate::world::Drawn| -> Option<crate::world::Rect> {
        match (target, &n.kind) {
            (Target::FileCard, NodeKind::File { .. })
            | (Target::DirBox, NodeKind::Dir { .. })
            | (Target::OutsideCard, NodeKind::Ghost { .. }) => Some(n.at),
            (Target::Card(path), kind) if kind.path() == Some(path) => Some(n.at),
            (Target::Functions, _) => crate::functions::button_rect(model, n)
                .map(|(x, y, w, h)| crate::world::Rect { x, y, w, h }),
            _ => None,
        }
    };
    match target {
        Target::Nothing => None,
        Target::Spot(name) => {
            let frame = FRAME.with(Cell::get);
            // The reviewed box is drawn in the file panel, which draws
            // again only when it changes: it stays while a file is open.
            let lasts = name == "reviewed" && model.selected_file().is_some();
            SEEN.with(|s| s.borrow().get(name).copied())
                .filter(|(_, f)| *f == frame || lasts)
                .map(|(b, _)| b)
        }
        _ => {
            let canvas = canvas?;
            let c = canvas.read(cx);
            let (bounds, world, _) = c.shown()?;
            if target == Target::Canvas {
                return Some(bounds);
            }
            let found: Vec<Rect> = world
                .nodes
                .iter()
                .filter_map(card)
                .map(|r| to_rect(c.on_window(r)))
                .collect();
            let at = steps::pick(&found, to_rect(bounds))?;
            Some(Bounds::new(
                point(px(at.x), px(at.y)),
                size(px(at.w), px(at.h)),
            ))
        }
    }
}

fn to_rect(b: Bounds<Pixels>) -> Rect {
    Rect {
        x: b.origin.x.as_f32(),
        y: b.origin.y.as_f32(),
        w: b.size.width.as_f32(),
        h: b.size.height.as_f32(),
    }
}
