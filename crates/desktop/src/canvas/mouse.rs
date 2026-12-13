//! Mouse input: down, move and up, hover, drags, and what each click
//! does.

use super::*;

impl CanvasView {
    /// The group of files with the same edit to open or close at a point
    /// in the window: a closed one's card, or an open one's title.
    /// A click on a repo box's title opens that repo's range drawer.
    pub(super) fn click_repo_title(&self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let (x, y) = self.to_world(at);
        let Some(i) = self
            .world
            .as_ref()
            .and_then(|w| crate::repos::title_at(w, x, y))
        else {
            return false;
        };
        self.model
            .update(cx, |m, cx| m.toggle_range_of(i, None, cx));
        true
    }

    pub(super) fn on_down(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.pan_glide = None;
        self.key_pan = None;
        self.stop_view_glide();
        self.drag = Some(Drag {
            start: e.position,
            pan: self.pan,
            moved: false,
        });
        if let Some(held) = self.pick_up(e.position, cx) {
            self.held = Some(held);
        }
    }

    /// With the lock off, the card or box at a point in the window, to
    /// move. Not while the last drop is still on its way.
    pub(super) fn pick_up(&mut self, at: Point<Pixels>, cx: &App) -> Option<Held> {
        if self.model.read(cx).moving.locked || self.held.as_ref().is_some_and(|h| h.dropped) {
            return None;
        }
        let world = self.world.clone()?;
        let (x, y) = self.to_world(at);
        let i = moving::logic::grab_at(&world.nodes, x, y)?;
        let ids = moving::logic::family(&world.nodes, i);
        let mut moving = vec![false; world.nodes.len()];
        ids.iter().for_each(|&j| moving[j] = true);
        Some(Held {
            world,
            ids,
            moving,
            delta: (0.0, 0.0),
            dropped: false,
        })
    }

    /// Follows the mouse over cards and boxes, for their notes.
    pub(super) fn track_hover(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let under = self.note_at(at, cx);
        if under.as_ref().map(|u| &u.0) == self.hover.as_ref().map(|h| &h.id) {
            return;
        }
        self.hover = under.map(|(id, note)| {
            let origin = self.bounds.get().map_or(Point::default(), |b| b.origin);
            let due = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HOVER_NOTE).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            });
            Hover {
                id,
                note,
                at: at - origin,
                since: Instant::now(),
                _due: due,
            }
        });
        cx.notify();
    }

    /// Shows a hand on a name a Ctrl+click follows, or on a dotted line.
    pub(super) fn track_pointing(&mut self, cx: &mut Context<Self>) {
        let on = self.mouse.is_some_and(|at| {
            (self.following && self.definition_at(at, cx).is_some()) || self.on_dotted_line(at)
        });
        if on != self.pointing {
            self.pointing = on;
            cx.notify();
        }
    }

    pub(super) fn track_link(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let link = self.link_at(at);
        if link != self.hover_link {
            self.hover_link = link;
            cx.notify();
        }
    }

    pub(super) fn track_row(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let row = self.row_at(at);
        if row != self.hover_row {
            self.hover_row = row;
            cx.notify();
        }
    }

    pub(super) fn on_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_none_or(|d| !d.moved) {
            self.track_hover(e.position, cx);
            self.track_row(e.position, cx);
            self.track_link(e.position, cx);
            self.mouse = Some(e.position);
            self.track_pointing(cx);
        }
        let Some(drag) = &mut self.drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            if self.held.as_ref().is_some_and(|h| !h.dropped) {
                self.held = None;
                cx.notify();
            }
            return;
        }
        let d = e.position - drag.start;
        if d.x.as_f32().abs() + d.y.as_f32().abs() > 3.0 {
            drag.moved = true;
        }
        if !drag.moved {
            return;
        }
        self.hover = None;
        match &mut self.held {
            Some(held) => {
                let want = (d.x.as_f32() / self.zoom, d.y.as_f32() / self.zoom);
                held.delta = moving::logic::limit(&held.world.nodes, held.ids[0], want);
            }
            None => self.pan = drag.pan + d,
        }
        cx.notify();
    }

    /// A click on a file's functions button opens or closes it; on a
    /// function, opens its file at it. True when it was one of those.
    /// A click on a card's **Whole file** or **Blame** button, in Diff.
    pub(super) fn click_whole(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(world) = self.world.clone() else {
            return false;
        };
        let (x, y) = self.to_world(at);
        let Some((path, button)) = diff_view::button_under(self.model.read(cx), &world, x, y)
        else {
            return false;
        };
        self.model.update(cx, |m, cx| match button {
            diff_view::CardButton::Whole => m.toggle_whole(&path, cx),
            diff_view::CardButton::Blame => m.toggle_blame(&path, cx),
        });
        true
    }

    pub(super) fn click_follow(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.definition_at(at, cx) else {
            return false;
        };
        let Some(world) = self.world.clone() else {
            return false;
        };
        let Some(target) = world.code.get(&d.path) else {
            return false;
        };
        let shown = d.line.and_then(|l| diff_view::rows::row_of(target, l));
        let here = reveal::View {
            pan: (self.pan.x.as_f32(), self.pan.y.as_f32()),
            zoom: self.zoom,
        };
        self.model.update(cx, |m, cx| {
            m.diff_view.trail.push(here);
            if d.line.is_some() && shown.is_none() {
                m.show_whole(&d.path, cx);
            }
        });
        self.follow = Some(Follow {
            path: d.path,
            line: d.line,
            since: Instant::now(),
        });
        cx.notify();
        true
    }

    /// Glides to a follow's row once its card shows it, and back to where
    /// the view was when Back asks.
    pub(super) fn step_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.model.update(cx, |m, _| m.diff_view.back_to.take()) {
            self.follow = None;
            self.glide_view_to(back, window);
        }
        if self
            .flash
            .as_ref()
            .is_some_and(|(_, _, t)| t.elapsed() < FLASH)
        {
            window.request_animation_frame();
        }
        let Some(follow) = &self.follow else { return };
        let Some(world) = self.world.clone() else {
            return;
        };
        // The whole file never came: give up.
        if follow.since.elapsed() > Duration::from_secs(10) {
            self.follow = None;
            return;
        }
        let Some(card) = world
            .nodes
            .iter()
            .find(|n| n.end() == Some(follow.path.as_str()))
        else {
            return;
        };
        let Some(rows) = world.code.get(&follow.path) else {
            return;
        };
        let row = match follow.line {
            Some(line) => match diff_view::rows::row_of(rows, line) {
                Some(row) => Some(row),
                // Still loading the whole file: next draw.
                None => {
                    window.request_animation_frame();
                    return;
                }
            },
            None => None,
        };
        let (x, y) = diff_view::row_middle(card.at, row);
        let Some(bounds) = self.bounds.get() else {
            return;
        };
        let (w, h) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
        let zoom = self.zoom.clamp(READ_ZOOM, MAX_ZOOM);
        let to = reveal::View {
            pan: (w / 2.0 - x * zoom, h / 2.0 - y * zoom),
            zoom,
        };
        if let Some(row) = row {
            self.flash = Some((follow.path.clone(), row, Instant::now()));
        }
        self.follow = None;
        self.glide_view_to(to, window);
    }

    /// A click on a dotted line, in Diff: a line with an end its card
    /// doesn't show. That card shows its whole file, and the line finds
    /// its row.
    pub(super) fn click_hidden_line(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(world) = self.world.clone() else {
            return false;
        };
        if world.grouping != Grouping::Diff {
            return false;
        }
        let (x, y) = self.to_world(at);
        let Some(paths) = diff_view::hidden_line_at(&world, x, y, 6.0 / self.zoom) else {
            return false;
        };
        self.model.update(cx, |m, cx| {
            for path in &paths {
                m.show_whole(path, cx);
            }
        });
        true
    }

    pub(super) fn click_functions(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(world) = self.world.clone() else {
            return false;
        };
        let (x, y) = self.to_world(at);
        let model = self.model.read(cx);
        if let Some((path, _)) = functions::button_under(model, &world, x, y) {
            self.hover = None;
            self.model.update(cx, |m, cx| m.toggle_opened(&path, cx));
            return true;
        }
        match functions::symbol_under(&world, x, y) {
            Some((path, index)) => {
                functions::open_at(&self.model, self.panel.clone(), path, index, cx);
                true
            }
            None => false,
        }
    }

    pub(super) fn on_up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let moved = self.drag.as_ref().is_some_and(|d| d.moved);
        match self.held.take() {
            Some(mut held) if moved && held.delta != (0.0, 0.0) => {
                held.dropped = true;
                let (world, ids, delta) = (held.world.clone(), held.ids.clone(), held.delta);
                self.held = Some(held);
                self.model
                    .update(cx, |m, cx| m.drop_moved(world, ids, delta, cx));
            }
            _ => {}
        }
        if let Some(drag) = self.drag.take()
            && !drag.moved
        {
            if self.click_whole(e.position, cx) {
                return;
            }
            if e.modifiers.secondary(cx) && self.click_follow(e.position, cx) {
                return;
            }
            if self.click_functions(e.position, cx) {
                return;
            }
            let hit = self.card_at(e.position);
            if hit.is_none() && self.click_hidden_line(e.position, cx) {
                return;
            }
            if hit.is_none() && self.click_repo_title(e.position, cx) {
                return;
            }
            if hit.is_none()
                && let Some(key) = self.group_at(e.position)
            {
                self.model.update(cx, |m, cx| m.toggle_group(key, cx));
                return;
            }
            self.model.update(cx, |m, cx| {
                let next = if hit == m.selected { None } else { hit };
                m.select(next, cx)
            });
        }
    }
}
