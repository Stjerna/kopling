//! Pan, zoom and fit: moving the view, by keys, wheel, pinch or a glide.

use super::*;

impl CanvasView {
    /// Pans by `dx`, `dy` pixels, gliding there over a few frames.
    pub(super) fn pan_by(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.pan_glide = None;
        self.stop_view_glide();
        let (mut x, mut y, last) = self
            .key_pan
            .take()
            .unwrap_or_else(|| (KeyGlide::default(), KeyGlide::default(), Instant::now()));
        x.add(dx);
        y.add(dy);
        self.key_pan = Some((x, y, last));
        // The frames go on from the draw this asks for: a frame can only
        // be asked for while drawing.
        cx.notify();
    }

    /// Moves an arrow key's pan on by a frame.
    pub(super) fn step_key_pan(&mut self, window: &mut Window) {
        let Some((mut x, mut y, last)) = self.key_pan.take() else {
            return;
        };
        let now = Instant::now();
        let ((dx, x_done), (dy, y_done)) = (x.step(now - last), y.step(now - last));
        self.pan += point(px(dx), px(dy));
        if !(x_done && y_done) {
            self.key_pan = Some((x, y, now));
            window.request_animation_frame();
        }
    }

    /// Pans by `dx`, `dy` pixels and zooms by `factor` around the middle.
    pub fn nudge(&mut self, dx: f32, dy: f32, factor: f32, cx: &mut Context<Self>) {
        self.stop_view_glide();
        self.pan += point(px(dx), px(dy));
        let middle = self.bounds.get().map_or(Point::default(), |b| b.center());
        self.zoom_at(factor, middle);
        cx.notify();
    }

    /// From the canvas to the window, inside the canvas's bounds.
    pub(super) fn to_screen(&self, x: f32, y: f32) -> Point<Pixels> {
        point(
            self.pan.x + px(x * self.zoom),
            self.pan.y + px(y * self.zoom),
        )
    }

    /// From a point in the window to the canvas.
    pub(super) fn to_world(&self, at: Point<Pixels>) -> (f32, f32) {
        let origin = self.bounds.get().map_or(Point::default(), |b| b.origin);
        let local = at - origin;
        (
            (local.x - self.pan.x).as_f32() / self.zoom,
            (local.y - self.pan.y).as_f32() / self.zoom,
        )
    }

    /// With the panel open, a new selection glides the view to fit the
    /// card and the cards it links to; in Diff, to read the card alone.
    /// After that, it glides just enough that the selected card shows. It
    /// looks again only when the card, its links or the canvas's width
    /// changed, so a card panned away by hand stays away. With
    /// `auto_zoom` off in Settings, it only glides the card into view.
    pub(super) fn keep_selected_in_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let auto_zoom = crate::settings::auto_zoom(cx);
        let model = self.model.read(cx);
        let selected = model.selected.clone();
        // Find-a-file asks for any card, even one with no panel.
        let open = model.selected_file().is_some() || model.find.reveal == selected;
        let (Some(selected), Some(bounds), true) = (selected, self.bounds.get(), open) else {
            self.revealed = None;
            self.focused = None;
            self.fit_due = false;
            return;
        };
        // A file in a closed group of the same edit shows as the group's
        // card: that card, and its links, come into view.
        let selected = model
            .view
            .as_ref()
            .and_then(|v| crate::find::items::closed_group(&v.batches, &model.expanded, &selected))
            .and_then(|key| {
                let nodes = &self.world.as_ref()?.nodes;
                nodes.iter().find_map(|n| match &n.kind {
                    NodeKind::Batch {
                        key: k,
                        open: false,
                        ..
                    } if *k == key => Some(n.id.clone()),
                    _ => None,
                })
            })
            .unwrap_or(selected);
        if auto_zoom && self.fit_to_focus(&selected, bounds.size, window) {
            return;
        }
        let now = (selected.clone(), bounds.size.width.as_f32().round() as i32);
        if self.revealed.as_ref() == Some(&now) {
            return;
        }
        // Not laid out yet, like a file in a group that opens: next draw.
        let Some((dx, dy)) = self.shift_to_show(&selected, bounds.size) else {
            return;
        };
        self.revealed = Some(now);
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let (lx, ly) = self.pan_glide.map_or((0.0, 0.0), |(g, _)| g.left());
        self.pan_glide = Some((PanGlide::new((lx + dx, ly + dy)), Instant::now()));
    }

    /// Fits the view to the selected card and its linked cards when they
    /// are new, a frame after they change. In Diff, the card alone, to
    /// read: see [`Self::read_fit`]. True while that fit is due or
    /// gliding: the pan just into view waits.
    pub(super) fn fit_to_focus(
        &mut self,
        selected: &str,
        size: Size<Pixels>,
        window: &mut Window,
    ) -> bool {
        let Some(world) = self.world.clone() else {
            return false;
        };
        // Not laid out yet, like a file in a group that opens: next draw.
        let Some(card) = world.nodes.iter().find(|n| n.end() == Some(selected)) else {
            return self.fit_due || self.fit_glide.is_some();
        };
        // Links name their cards by id, a closed group's too. In Diff the
        // code matters more than the links: the card alone.
        let diff = world.grouping == Grouping::Diff;
        let links = world
            .links
            .iter()
            .filter(|_| !diff)
            .map(|l| (l.source.as_str(), l.target.as_str()));
        let key = reveal::focus_key(&card.id, links);
        if self.focused.as_ref() != Some(&key) {
            self.focused = Some(key);
            self.fit_due = true;
            self.fit_glide = None;
            window.request_animation_frame();
            return true;
        }
        let size = (size.width.as_f32(), size.height.as_f32());
        // The canvas changed size mid-glide, like when the panel opens a
        // frame late: aim again, from where the view is.
        let aim_again = self.fit_glide.is_some_and(|(g, _)| g.size() != size);
        if !self.fit_due && !aim_again {
            return self.fit_glide.is_some();
        }
        let ids: std::collections::HashSet<&str> = self
            .focused
            .as_deref()
            .into_iter()
            .flat_map(|k| k.split('\n'))
            .collect();
        let rects = world.nodes.iter().filter(|n| ids.contains(n.id.as_str()));
        let Some(all) = reveal::around(rects.map(|n| n.at)) else {
            return true;
        };
        let to = if diff {
            Self::read_fit(&world, card, size)
        } else {
            reveal::fit(all, size, MIN_ZOOM, reveal::FIT_MAX_ZOOM)
        };
        let from = reveal::View {
            pan: (self.pan.x.as_f32(), self.pan.y.as_f32()),
            zoom: self.zoom,
        };
        self.fit_due = false;
        self.pan_glide = None;
        self.key_pan = None;
        if let Some(glide) = &mut self.glide {
            glide.view = None;
        }
        self.fit_glide = Some((ViewGlide::new(from, to, size), Instant::now()));
        // Shown: the pan just into view starts from here.
        self.revealed = Some((selected.to_string(), size.0.round() as i32));
        true
    }

    /// The view that reads a Diff card: its code fills the width, and a
    /// tall card shows from a few rows above its first change.
    pub(super) fn read_fit(world: &World, card: &Drawn, size: (f32, f32)) -> reveal::View {
        let first = card
            .end()
            .and_then(|path| world.code.get(path))
            .and_then(|rows| diff_view::rows::first_change(rows));
        // A change near the top shows from the card's title.
        let top = match first {
            Some(row) if row > READ_ABOVE => {
                diff_view::row_middle(card.at, Some(row - READ_ABOVE)).1
            }
            _ => card.at.y,
        };
        reveal::fit_read(card.at, top, size, MIN_ZOOM, reveal::READ_MAX_ZOOM)
    }

    /// The canvas changed size, like when a side panel opened or closed,
    /// with no file open: a view still fit to the whole canvas glides to
    /// fit it again, and one moved by hand keeps its middle in the
    /// middle. With a file open, [`Self::keep_selected_in_view`] aims.
    pub(super) fn follow_resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = self.bounds.get() else {
            return;
        };
        let now = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
        let Some(before) = self.seen_size.replace(now) else {
            return;
        };
        if before == now || self.model.read(cx).selected_file().is_some() {
            return;
        }
        let view = reveal::View {
            pan: (self.pan.x.as_f32(), self.pan.y.as_f32()),
            zoom: self.zoom,
        };
        // Mid-glide to the whole fit counts as fit.
        let aiming = self
            .fit_glide
            .is_some_and(|(g, _)| Some(g.to()) == self.whole_fit);
        let fitted = if aiming { Some(view) } else { self.whole_fit };
        match reveal::on_resize(view, fitted, before, now) {
            reveal::Resize::Refit => {
                let Some((pan, zoom)) = self.world.as_ref().and_then(|w| self.fit_for(w)) else {
                    return;
                };
                let to = reveal::View {
                    pan: (pan.x.as_f32(), pan.y.as_f32()),
                    zoom,
                };
                self.whole_fit = Some(to);
                self.pan_glide = None;
                self.key_pan = None;
                self.fit_glide = Some((ViewGlide::new(view, to, now), Instant::now()));
                window.request_animation_frame();
            }
            reveal::Resize::Shift(dx, dy) => {
                self.pan += point(px(dx), px(dy));
                if let Some((g, _)) = self.fit_glide.take() {
                    let to = g.to();
                    let to = reveal::View {
                        pan: (to.pan.0 + dx, to.pan.1 + dy),
                        zoom: to.zoom,
                    };
                    let from = reveal::View {
                        pan: (self.pan.x.as_f32(), self.pan.y.as_f32()),
                        zoom: self.zoom,
                    };
                    self.fit_glide = Some((ViewGlide::new(from, to, now), Instant::now()));
                }
            }
        }
    }

    /// Moves the view on with its glide to fit the focused cards.
    pub(super) fn step_fit_glide(&mut self, window: &mut Window) {
        let Some((glide, start)) = &self.fit_glide else {
            return;
        };
        let (view, over) = glide.step(start.elapsed());
        self.pan = point(px(view.pan.0), px(view.pan.1));
        self.zoom = view.zoom;
        if over {
            self.fit_glide = None;
        } else {
            window.request_animation_frame();
        }
    }

    /// How far to pan, once any glide is over, for the card whose `end`
    /// is `end` to show in a canvas `size` big.
    pub(super) fn shift_to_show(&self, end: &str, size: Size<Pixels>) -> Option<(f32, f32)> {
        let world = self.world.as_ref()?;
        let r = world.nodes.iter().find(|n| n.end() == Some(end))?.at;
        let (lx, ly) = self.pan_glide.map_or((0.0, 0.0), |(g, _)| g.left());
        let p = self.to_screen(r.x, r.y);
        let (x, y) = (p.x.as_f32() + lx, p.y.as_f32() + ly);
        let (w, h) = (r.w * self.zoom, r.h * self.zoom);
        Some((
            reveal::shift(x, x + w, size.width.as_f32(), reveal::MARGIN),
            reveal::shift(y, y + h, size.height.as_f32(), reveal::MARGIN),
        ))
    }

    /// Moves the view on with its glide to the selected card.
    pub(super) fn step_pan_glide(&mut self, window: &mut Window) {
        let Some((glide, start)) = &mut self.pan_glide else {
            return;
        };
        let ((dx, dy), over) = glide.step(start.elapsed());
        self.pan += point(px(dx), px(dy));
        if over {
            self.pan_glide = None;
            self.key_pan = None;
        } else {
            window.request_animation_frame();
        }
    }

    /// Zooms by `factor`, keeping the point under `at` still.
    pub(super) fn zoom_at(&mut self, factor: f32, at: Point<Pixels>) {
        let origin = self.bounds.get().map_or(Point::default(), |b| b.origin);
        let local = at - origin;
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let k = zoom / self.zoom;
        self.pan = point(
            local.x - (local.x - self.pan.x) * k,
            local.y - (local.y - self.pan.y) * k,
        );
        self.zoom = zoom;
    }

    /// The pan and zoom that fit `world` in the canvas.
    pub(super) fn fit_for(&self, world: &World) -> Option<(Point<Pixels>, f32)> {
        let bounds = self.bounds.get()?;
        let b = world.bounds;
        let (w, h) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
        if b.w <= 0.0 || b.h <= 0.0 {
            return None;
        }
        let zoom = (w / b.w).min(h / b.h).min(1.0).clamp(MIN_ZOOM, MAX_ZOOM) * 0.9;
        let pan = point(
            px((w - b.w * zoom) / 2.0 - b.x * zoom),
            px((h - b.h * zoom) / 2.0 - b.y * zoom),
        );
        Some((pan, zoom))
    }

    /// Whether any card or box of `world` would be in view, with the
    /// view as it is.
    pub(super) fn shows_any(&self, world: &World) -> bool {
        let Some(bounds) = self.bounds.get() else {
            return true;
        };
        let (x, y) = (
            -self.pan.x.as_f32() / self.zoom,
            -self.pan.y.as_f32() / self.zoom,
        );
        let shown = Rect {
            x,
            y,
            w: bounds.size.width.as_f32() / self.zoom,
            h: bounds.size.height.as_f32() / self.zoom,
        };
        world.nodes.is_empty() || world.nodes.iter().any(|n| n.at.overlaps(&shown))
    }

    pub(super) fn fit_now(&mut self) {
        let Some((pan, zoom)) = self.world.as_ref().and_then(|w| self.fit_for(w)) else {
            return;
        };
        (self.pan, self.zoom) = (pan, zoom);
        self.whole_fit = Some(reveal::View {
            pan: (pan.x.as_f32(), pan.y.as_f32()),
            zoom,
        });
        self.fit = false;
        self.pan_glide = None;
        self.key_pan = None;
        self.fit_glide = None;
        if let Some(glide) = &mut self.glide {
            glide.view = None;
        }
    }

    /// Fits the whole canvas in view, as the tutorial asks.
    pub fn fit_view(&mut self, cx: &mut Context<Self>) {
        self.fit_now();
        cx.notify();
    }

    /// Glides the view to `to`, from where it is.
    pub(super) fn glide_view_to(&mut self, to: reveal::View, window: &mut Window) {
        let Some(bounds) = self.bounds.get() else {
            return;
        };
        let size = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
        let from = reveal::View {
            pan: (self.pan.x.as_f32(), self.pan.y.as_f32()),
            zoom: self.zoom,
        };
        self.stop_view_glide();
        self.pan_glide = None;
        self.key_pan = None;
        self.fit_glide = Some((ViewGlide::new(from, to, size), Instant::now()));
        window.request_animation_frame();
    }

    /// A hand on the view stops its glide to a new fit, or to the
    /// selected cards.
    pub(super) fn stop_view_glide(&mut self) {
        self.fit_glide = None;
        self.fit_due = false;
        if let Some(glide) = &mut self.glide {
            glide.view = None;
        }
    }

    pub(super) fn on_scroll(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pan_glide = None;
        self.key_pan = None;
        self.hover = None;
        self.stop_view_glide();
        // Told of every scroll of pixels, also those with a key held, so it
        // never misses the end of a gesture.
        let trackpad = match e.delta {
            ScrollDelta::Pixels(d) => {
                let moved = d.x != px(0.0) || d.y != px(0.0);
                self.wheel.trackpad(e.touch_phase, moved, Instant::now())
            }
            ScrollDelta::Lines(_) => false,
        };
        match e.delta {
            // Ctrl and the wheel on a Mac scroll up and down, as in a page;
            // ⌘ and the wheel still zoom.
            delta if crate::keys::MAC && e.modifiers.control && !e.modifiers.platform => {
                self.pan += delta.pixel_delta(px(WHEEL_LINE));
            }
            // A mouse wheel zooms.
            ScrollDelta::Lines(d) => self.zoom_at(1.15_f32.powf(d.y), e.position),
            // Ctrl (or Cmd) and a trackpad zooms, as browsers do for a pinch.
            ScrollDelta::Pixels(d) if e.modifiers.control || e.modifiers.platform => {
                self.zoom_at((d.y.as_f32() / 200.0).exp(), e.position)
            }
            // A smooth mouse wheel on a Mac sends pixels too: it zooms.
            ScrollDelta::Pixels(d) if crate::keys::MAC && !trackpad => {
                self.zoom_at((d.y.as_f32() / 200.0).exp(), e.position)
            }
            // A trackpad pans.
            ScrollDelta::Pixels(d) => self.pan += d,
        }
        cx.notify();
    }

    pub(super) fn on_pinch(&mut self, e: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pan_glide = None;
        self.key_pan = None;
        self.hover = None;
        self.stop_view_glide();
        self.zoom_at(1.0 + e.delta, e.position);
        cx.notify();
    }
}
