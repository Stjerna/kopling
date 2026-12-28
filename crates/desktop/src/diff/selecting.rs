//! The panel's side of selecting code with the mouse: press, drag, let
//! go, and scrolling while dragging. The selection itself is in
//! [`select`](super::select).

use super::*;

impl DiffPanel {
    /// Whether code is selected: a drag, not a click.
    pub(crate) fn selects(&self) -> bool {
        let p = &self.picked;
        p.selection.is_some_and(|s| !s.is_empty(&p.rows))
    }

    /// The selected code, as a copy takes it.
    pub(crate) fn selected_code(&self) -> String {
        self.picked
            .selection
            .map(|s| select::copied(&self.picked.rows, &s))
            .unwrap_or_default()
    }

    /// Lets go of the selection, as a click elsewhere or Esc does. A
    /// Shift+click can still grow it.
    pub(super) fn unpick(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.picked.selection.take() {
            self.picked.cleared = Some(s);
            self.picked.dragging = false;
            cx.notify();
        }
    }

    /// Where `at`, a point in the window, is in the code: the row under
    /// it, and the letter nearest. Side by side, in the half of `side`.
    /// Shapes that one row only.
    pub(super) fn caret_at(
        &self,
        at: Point<Pixels>,
        side: Option<Side>,
        window: &Window,
    ) -> select::Caret {
        let rows = &self.body.rows;
        let base = self.scroll.0.borrow().base_handle.clone();
        let (bounds, offset) = (base.bounds(), base.offset());
        let y = (at.y - bounds.top() - offset.y).as_f32();
        let lines = self.lines();
        let line = select::row_at(y, row_height(), self.above(), lines.len());
        let row = match side {
            None => lines.row(line),
            Some(side) => match lines.row_on(line, side) {
                Some((row, true)) => row,
                // Under the last code of this half: its end.
                Some((row, false)) => {
                    let col = match rows.get(row) {
                        Some(Row::Code(code)) => code.text.len(),
                        _ => 0,
                    };
                    return select::Caret { row, col };
                }
                None => return select::Caret { row: 0, col: 0 },
            },
        };
        let x = at.x - bounds.left() - offset.x - self.code_left(side);
        let col = match rows.get(row) {
            Some(Row::Code(code)) if x > px(0.0) && !code.text.is_empty() => {
                let font = Font {
                    family: self.picked.mono.clone(),
                    ..window.text_style().font()
                };
                let run = TextRun {
                    len: code.text.len(),
                    font,
                    color: Hsla::default(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(code.text.clone().into(), px(code_size()), &[run], None)
                    .closest_index_for_x(x)
            }
            _ => 0,
        };
        select::Caret { row, col }
    }

    /// How far the code is from the list's left, before it scrolls
    /// sideways: in the half of `side`, side by side.
    fn code_left(&self, side: Option<Side>) -> Pixels {
        match (&self.picked.halves, side) {
            (Some(h), Some(Side::Old)) => h.blame + h.code,
            (Some(h), Some(Side::New)) => h.blame + h.width + h.code,
            _ => self.picked.code_left,
        }
    }

    /// A press on a row of code: starts a selection there, or grows
    /// the one there was with Shift. Not on the line numbers or the
    /// sign, which keep their clicks.
    pub(crate) fn press(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let base = self.scroll.0.borrow().base_handle.clone();
        let from_left = e.position.x - base.bounds().left();
        // The half that was pressed. Its numbers stay in place when the
        // code scrolls sideways.
        let side = self.picked.halves.as_ref().map(|h| {
            if from_left < h.blame + h.width {
                Side::Old
            } else {
                Side::New
            }
        });
        let scrolled = match side {
            Some(_) => px(0.0),
            None => base.offset().x,
        };
        if from_left < scrolled + self.code_left(side) {
            return;
        }
        let at = self.caret_at(e.position, side, window);
        let rows = self.body.rows.clone();
        let earlier = self
            .picked
            .selection
            .or(self.picked.cleared)
            .filter(|_| Rc::ptr_eq(&rows, &self.picked.rows));
        let selection = match earlier {
            Some(s) if e.modifiers.shift && s.side == side => s.drag(&rows, at),
            _ => select::Selection::press(&rows, at, e.click_count).on(side),
        };
        self.picked.selection = Some(selection);
        self.picked.cleared = None;
        self.picked.rows = rows;
        self.picked.dragging = true;
        self.picked.mouse = e.position;
        self.picked._scrolling = Some(self.scroll_while_dragging(window, cx));
        self.sync_picked(cx);
        cx.notify();
    }

    /// The mouse moved to `at` while it drags.
    pub(crate) fn drag_to(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.picked.mouse = at;
        let Some(s) = self.picked.selection else {
            return;
        };
        let moved = s.drag(&self.picked.rows, self.caret_at(at, s.side, window));
        if moved != s {
            self.picked.selection = Some(moved);
            self.sync_picked(cx);
            cx.notify();
        }
    }

    pub(crate) fn let_go(&mut self, cx: &mut Context<Self>) {
        self.picked.dragging = false;
        self.picked._scrolling = None;
        self.sync_picked(cx);
    }

    /// Tells the window's selection whether there is code to copy.
    pub(super) fn sync_picked(&self, cx: &mut App) {
        let on = self.selects();
        if self.picked.handle.has_local_selection(cx) != on {
            self.picked.handle.set_local_selection(on, cx);
        }
    }

    /// Scrolls while the mouse drags near the top or bottom edge, or
    /// past it, and moves the selection's end along.
    pub(super) fn scroll_while_dragging(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                let going = this.update_in(cx, |p, window, cx| {
                    if !p.picked.dragging {
                        return false;
                    }
                    let bounds = p.scroll.0.borrow().base_handle.bounds();
                    let y = p.picked.mouse.y;
                    let by = if y < bounds.top() + px(row_height()) {
                        (y - bounds.top() - px(row_height())).as_f32()
                    } else if y > bounds.bottom() - px(row_height()) {
                        (y - bounds.bottom() + px(row_height())).as_f32()
                    } else {
                        0.0
                    };
                    if by != 0.0 {
                        p.scroll_by(0.0, by.clamp(-row_height() * 2.0, row_height() * 2.0), cx);
                        p.drag_to(p.picked.mouse, window, cx);
                    }
                    true
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        })
    }

    /// Takes part in the window's selection, and follows the mouse while
    /// it drags, wherever it goes: drawn in the panel's body.
    pub(crate) fn picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.picked.handle.clone();
        let dragging = self.picked.dragging;
        let me = cx.entity().downgrade();
        canvas(
            move |_, window, cx| {
                let hitbox = window.insert_hitbox(Bounds::default(), HitboxBehavior::Normal);
                let registration = TextSelectionRegistration::new(hitbox, Bounds::default())
                    .with_rendered_element(&handle, window, cx);
                handle.register(registration, window, cx);
            },
            move |_, (), window, _| {
                if !dragging {
                    return;
                }
                let moves = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = moves.update(cx, |p, cx| p.drag_to(e.position, window, cx));
                    }
                });
                let ups = me.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        let _ = ups.update(cx, |p, cx| p.let_go(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}
