//! The canvas: a tab's boxes, cards and links, as the model's world has
//! them, with pan and zoom. New layouts glide in. A view of the tab's
//! [`Model`]: a click selects through it.
//!
//! - [`view`]: pan, zoom and fit.
//! - [`hit`]: what is under the pointer.
//! - [`mouse`]: clicks, drags and hover.
//! - [`paint`]: drawing the canvas.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kopling_canvas::{Direction, Grouping, NodeKind};

use crate::cards::face::Face;
use crate::cards::{self, Fonts, Look, Place, Sink};
use crate::diff::DiffPanel;
use crate::diff_view::{self, rows::End, rows::RowLine};
use crate::frames::Frames;
use crate::functions;
use crate::key_glide::KeyGlide;
use crate::keys::{self, Fit, FrameTimes, PanDown, PanLeft, PanRight, PanUp, ZoomIn, ZoomOut};
use crate::lines::{self, Line, paint_lines};
use crate::link_names;
use crate::moving;
use crate::repo::model::Model;
use crate::reveal::{self, PanGlide, ViewGlide};
use crate::right_click;
use crate::theme::Palette;
use crate::world::{BOX_TITLE, Drawn, Rect, World, way};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};

mod hit;
mod mouse;
mod paint;
mod view;

/// How long cards take to glide to a new layout.
const GLIDE: Duration = Duration::from_millis(300);
const MIN_ZOOM: f32 = 0.05;
/// `shot`'s `open:` zooms in to this, so the button it clicks is big
/// enough to see.
const BUTTON_ZOOM: f32 = 0.55;
const MAX_ZOOM: f32 = 4.0;
/// How close a Ctrl+click on a name zooms in, at least: near enough to
/// read the code.
const READ_ZOOM: f32 = 0.9;
/// How many rows above its first change a Diff card shows when the view
/// fits it to read.
const READ_ABOVE: usize = 3;
/// How far one notch of the wheel pans, in screen pixels, when it
/// scrolls rather than zooms.
const WHEEL_LINE: f32 = 50.0;
/// How long the row a follow lands on flashes.
const FLASH: Duration = Duration::from_millis(1600);

/// A Ctrl+click on a name, on its way to the row that defines it.
struct Follow {
    path: String,
    /// `None` when the graph didn't find the line: the card's top.
    line: Option<u32>,
    since: Instant,
}
/// Below this zoom, lines have no arrow heads.
const ARROW_ZOOM: f32 = 0.3;
/// How long the mouse rests on a card before its note shows.
const HOVER_NOTE: Duration = Duration::from_millis(500);
/// How near the mouse must be to a line to point at it, on screen.
const LINE_SLACK: f32 = 6.0;
/// The shortest straight part of a line, on screen, that shows names.
const NAMES_ROOM: f32 = 40.0;
/// How big a line's names are, on screen.
const NAMES_SIZE: f32 = 11.0;
/// A view's pan and zoom.
type ViewAt = (Point<Pixels>, f32);

/// Where cards were when a new layout came, to glide from.
struct Glide {
    from: HashMap<String, Rect>,
    start: Instant,
    /// The pan and zoom to glide from and to, when the new layout fits
    /// the view again, as after a new grouping.
    view: Option<(ViewAt, ViewAt)>,
}

/// The card or box under the mouse.
struct Hover {
    id: String,
    /// What its note says, like its path.
    note: SharedString,
    /// Where the mouse came onto it, in the canvas.
    at: Point<Pixels>,
    since: Instant,
    /// Draws again when the note is due.
    _due: Task<()>,
}

/// `KOPLING_BENCH=SECS`: pans and zooms by itself for that long, prints
/// the frame times, and quits. Each frame moves the view from where the
/// script put it last frame. With `KOPLING_BENCH_PANEL=1`, it scrolls the
/// diff panel instead, down and up and sideways.
struct Bench {
    secs: f32,
    start: Option<Instant>,
    last: (f32, f32, f32),
    panel: bool,
}

impl Bench {
    fn from_env() -> Option<Bench> {
        let secs = std::env::var("KOPLING_BENCH").ok()?.parse().ok()?;
        Some(Bench {
            secs,
            start: None,
            last: (0.0, 0.0, 0.0),
            panel: std::env::var_os("KOPLING_BENCH_PANEL").is_some(),
        })
    }

    /// How far the panel is scrolled, `t` seconds in: down 10,000 pixels
    /// and back every 8 seconds, at up to 4,000 pixels a second, and
    /// sideways a little.
    fn panel_at(t: f32) -> (f32, f32) {
        let wave = |period: f32| 1.0 - (t / period * std::f32::consts::TAU).cos();
        (100.0 * wave(3.0), 5000.0 * wave(8.0))
    }

    /// The pan and the zoom, as a power of 2, `t` seconds in: circles
    /// round, and zooms from a quarter of the fit to 4 times it, so text
    /// hides and shows.
    fn at(t: f32) -> (f32, f32, f32) {
        let wave = |period: f32| (t / period * std::f32::consts::TAU).sin();
        (400.0 * wave(5.0), 250.0 * wave(3.5), 2.0 * wave(6.0))
    }
}

struct Drag {
    start: Point<Pixels>,
    pan: Point<Pixels>,
    moved: bool,
}

/// A card or box held with the lock off. It moves with the mouse, and all
/// it holds with it.
struct Held {
    /// The world it was picked up in.
    world: Arc<World>,
    /// It, and all it holds: indexes into the world's nodes.
    ids: Vec<usize>,
    /// Which nodes move along, by index.
    moving: Vec<bool>,
    /// How far it moved, on the canvas.
    delta: (f32, f32),
    /// Let go: it shows where it was dropped until the new world comes.
    dropped: bool,
}

pub struct CanvasView {
    model: Entity<Model>,
    /// The model's world, as of the last frame. A new one glides in.
    world: Option<Arc<World>>,
    glide: Option<Glide>,
    pan: Point<Pixels>,
    /// A glide of the view to bring the selected card into view.
    pan_glide: Option<(PanGlide, Instant)>,
    /// An arrow key's pan on its way, across and down, and when the last
    /// frame moved it. Presses add to it.
    key_pan: Option<(KeyGlide, KeyGlide, Instant)>,
    /// Tells a smooth mouse wheel from a trackpad on a Mac.
    wheel: crate::wheel::Wheel,
    /// The selected card and the canvas's width when it was last brought
    /// into view. It's checked again when either changes.
    revealed: Option<(String, i32)>,
    /// The selected card and its linked cards, as `reveal::focus_key`,
    /// that the view last fit. A new key fits the view to them.
    focused: Option<String>,
    /// A new key waits a frame to fit, so the canvas has made room for
    /// the panel first.
    fit_due: bool,
    /// A glide of the view, pan and zoom, to fit the focused cards.
    fit_glide: Option<(ViewGlide, Instant)>,
    zoom: f32,
    /// Fit the canvas to the window once its size is known.
    fit: bool,
    /// The view the last fit of the whole canvas left. While the view
    /// is still that, a new canvas size fits it again.
    whole_fit: Option<reveal::View>,
    /// The canvas's size last frame, to see it change.
    seen_size: Option<(f32, f32)>,
    /// The filters' refits seen: a new one fits the next world.
    refits: u64,
    drag: Option<Drag>,
    /// A card or box being moved, with the lock off.
    held: Option<Held>,
    hover: Option<Hover>,
    /// In Diff, the row under the mouse that lines meet, by path: its
    /// lines and the rows at their other ends light up.
    hover_row: Option<(String, usize)>,
    /// In Flow and Folders, the link whose line is under the mouse, by
    /// id: it lights up and shows its names.
    hover_link: Option<String>,
    /// The names labels drawn last frame, in the canvas, with their
    /// link's index: hovering one lists all its names.
    labels: Vec<(Bounds<Pixels>, usize)>,
    /// Ctrl (⌘ on a Mac) is held: names a click follows are underlined.
    following: bool,
    /// A Ctrl+click on a name waiting for its card to show the row that
    /// defines it.
    follow: Option<Follow>,
    /// The row a follow landed on, by path, flashed since then.
    flash: Option<(String, usize, Instant)>,
    /// How wide a character of code is at zoom 1, from the last draw.
    char_w: f32,
    /// Where the mouse is over the canvas, in the window.
    mouse: Option<Point<Pixels>>,
    /// The mouse is on something a click follows: a name while Ctrl is
    /// held, or a dotted line. It shows a hand.
    pointing: bool,
    /// The tab's: a click on the canvas gives it the keys.
    focus: FocusHandle,
    /// The canvas's place in the window, from its last paint.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    frames: Rc<Frames>,
    bench: Option<Bench>,
    /// The diff panel, for `KOPLING_BENCH_PANEL` to scroll.
    panel: WeakEntity<DiffPanel>,
    _model: Subscription,
}

impl CanvasView {
    pub fn new(
        model: Entity<Model>,
        focus: FocusHandle,
        frames: Rc<Frames>,
        panel: WeakEntity<DiffPanel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        CanvasView {
            model,
            world: None,
            glide: None,
            pan: point(px(0.0), px(0.0)),
            pan_glide: None,
            key_pan: None,
            wheel: Default::default(),
            revealed: None,
            focused: None,
            fit_due: false,
            fit_glide: None,
            zoom: 1.0,
            fit: true,
            refits: 0,
            whole_fit: None,
            seen_size: None,
            drag: None,
            held: None,
            hover: None,
            hover_row: None,
            hover_link: None,
            labels: Vec::new(),
            following: false,
            follow: None,
            flash: None,
            char_w: 7.2,
            mouse: None,
            pointing: false,
            focus,
            bounds: Rc::new(Cell::new(None)),
            frames,
            bench: Bench::from_env(),
            panel,
            _model: observe,
        }
    }

    /// Its keys, on the tab's root, where the keys go.
    pub fn keys<E: InteractiveElement>(el: E, this: &Entity<Self>) -> E {
        let step = 80.0;
        let held = this.clone();
        el.on_action(keys::on(this, move |c, _: &PanLeft, _, cx| {
            c.pan_by(step, 0.0, cx)
        }))
        .on_action(keys::on(this, move |c, _: &PanRight, _, cx| {
            c.pan_by(-step, 0.0, cx)
        }))
        .on_action(keys::on(this, move |c, _: &PanUp, _, cx| {
            c.pan_by(0.0, step, cx)
        }))
        .on_action(keys::on(this, move |c, _: &PanDown, _, cx| {
            c.pan_by(0.0, -step, cx)
        }))
        .on_action(keys::on(this, |c, _: &ZoomIn, _, cx| {
            c.nudge(0.0, 0.0, 1.25, cx)
        }))
        .on_action(keys::on(this, |c, _: &ZoomOut, _, cx| {
            c.nudge(0.0, 0.0, 0.8, cx)
        }))
        .on_action(keys::on(this, |c, _: &Fit, _, cx| {
            c.fit_now();
            cx.notify();
        }))
        .on_action(keys::on(this, |c, _: &FrameTimes, _, _| {
            c.frames.total("since the last F12")
        }))
        // Holding Ctrl (⌘ on a Mac) underlines the names a click follows.
        .on_modifiers_changed(move |e, _, cx| {
            let on = e.modifiers.secondary(cx);
            held.update(cx, |c, cx| {
                if c.following != on {
                    c.following = on;
                    c.track_pointing(cx);
                    cx.notify();
                }
            });
        })
    }

    /// Moves the view one frame on in `KOPLING_BENCH`, or quits at the end.
    fn bench_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = &mut self.bench else {
            return;
        };
        let start = *bench.start.get_or_insert_with(|| {
            // Only what the script draws counts.
            self.frames.total("before the bench");
            Instant::now()
        });
        let t = start.elapsed().as_secs_f32();
        if t >= bench.secs {
            self.frames.total(&format!("bench, {} s", bench.secs));
            self.bench = None;
            cx.quit();
            return;
        }
        if bench.panel {
            let (x, y) = Bench::panel_at(t);
            let (lx, ly, _) = std::mem::replace(&mut bench.last, (x, y, 0.0));
            let _ = self
                .panel
                .update(cx, |panel, cx| panel.scroll_by(x - lx, y - ly, cx));
            window.request_animation_frame();
            return;
        }
        let (x, y, z) = Bench::at(t);
        let (lx, ly, lz) = std::mem::replace(&mut bench.last, (x, y, z));
        self.fit_glide = None;
        self.pan += point(px(x - lx), px(y - ly));
        let middle = self.bounds.get().map_or(Point::default(), |b| b.center());
        self.zoom_at(2f32.powf(z - lz), middle);
        window.request_animation_frame();
    }

    /// Takes the model's world, if it is new since the last frame. The
    /// cards glide from where they were.
    fn sync_world(&mut self, cx: &App) {
        let new = self.model.read(cx).world.clone();
        let refits = self.model.read(cx).filters.refits;
        let same = match (&self.world, &new) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if same {
            return;
        }
        // What was held is in the new world, or gone with the old one.
        self.held = None;
        let still = new.as_ref().is_some_and(|w| w.still);
        if still {
            self.glide = None;
        } else if let Some(old) = &self.world {
            let from = old.nodes.iter().map(|n| (n.id.clone(), n.at)).collect();
            // A new grouping or direction fits the view again, gliding there with the
            // cards.
            // So does a world with no card where the view is, as after a
            // live load that took every card away from it.
            let view = new
                .as_ref()
                .filter(|new| {
                    (new.grouping != old.grouping
                        || new.direction != old.direction
                        || refits != self.refits
                        || !self.shows_any(new))
                        && !self.fit
                })
                .and_then(|new| self.fit_for(new))
                .map(|to| ((self.pan, self.zoom), to));
            if view.is_some() {
                self.pan_glide = None;
                self.key_pan = None;
                self.fit_glide = None;
            }
            self.glide = Some(Glide {
                from,
                start: Instant::now(),
                view,
            });
        }
        self.world = new;
        self.refits = refits;
        // The card under the mouse may have moved away.
        if let Some(h) = &self.hover {
            let origin = self.bounds.get().map_or(Point::default(), |b| b.origin);
            if self
                .note_at(h.at + origin, cx)
                .is_none_or(|(id, _)| id != h.id)
            {
                self.hover = None;
            }
        }
    }

    /// The canvas's place in the window, the world it draws, and its
    /// zoom: for the tutorial, to find a card.
    pub fn shown(&self) -> Option<(Bounds<Pixels>, Arc<World>, f32)> {
        Some((self.bounds.get()?, self.world.clone()?, self.zoom))
    }

    /// A box on the canvas, in the window.
    pub fn on_window(&self, r: Rect) -> Bounds<Pixels> {
        let origin = self.bounds.get().map_or(Point::default(), |b| b.origin);
        Bounds::new(
            origin + self.to_screen(r.x, r.y),
            size(px(r.w * self.zoom), px(r.h * self.zoom)),
        )
    }
}

impl Render for CanvasView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        self.canvas_area(window, cx)
            .context_menu(move |menu, window, cx| {
                let at = window.mouse_position();
                match this.upgrade() {
                    Some(this) => this.read(cx).menu_at(menu, at, cx),
                    None => menu,
                }
            })
    }
}
