//! Moving through the rows: going to a row, scrolling, gliding, paging,
//! and flashing the rows you land on.

use super::*;

/// Rows that flash, after a jump to them.
#[derive(Default)]
pub(super) struct Flash {
    /// Which of the diff's rows, and which flash it is.
    pub(super) rows: Option<(Rc<HashSet<usize>>, usize)>,
    /// Counts the flashes, so a second one on the same rows shows.
    count: usize,
    /// Ends it once it faded.
    fading: Option<Task<()>>,
}

/// How far a page scrolls: the list's height, less two rows.
pub(crate) fn page_of(scroll: &UniformListScrollHandle) -> f32 {
    let height = scroll.0.borrow().base_handle.bounds().size.height;
    (height.as_f32() - row_height() * 2.0).max(STEP)
}

/// Keeps the list on the same row when the rows' height changed from
/// `was`, and notes the new one. Call it while drawing.
pub(crate) fn keep_row(scroll: &UniformListScrollHandle, was: &mut f32) {
    let now = row_height();
    if *was == now {
        return;
    }
    let handle = scroll.0.borrow().base_handle.clone();
    let at = handle.offset();
    handle.set_offset(point(at.x, at.y * (now / *was)));
    *was = now;
}

/// A key's scroll of a list, on its way. Any other move of the list,
/// like the wheel or a jump, ends it.
#[derive(Default)]
pub(crate) struct ListGlide {
    /// What is left, when the last frame moved it, and the offset that
    /// frame left.
    now: Option<(crate::key_glide::KeyGlide, Instant, Point<Pixels>)>,
}

impl ListGlide {
    /// Adds `dy` pixels to go, down when more than zero. Pressed again on
    /// the way, it goes on from where the glide was headed.
    pub(crate) fn add(&mut self, scroll: &UniformListScrollHandle, dy: f32) {
        let handle = scroll.0.borrow().base_handle.clone();
        let (at, max) = (handle.offset(), handle.max_offset());
        let (mut glide, last) = match self.now.take() {
            Some((g, last, set)) if at == set => (g, last),
            _ => (crate::key_glide::KeyGlide::default(), Instant::now()),
        };
        glide.add(dy);
        // An offset is zero at the top, and goes down from there.
        glide.keep_within(at.y.as_f32(), (at.y + max.y).as_f32());
        self.now = Some((glide, last, at));
    }

    /// Moves the list on by a frame. Call it while drawing.
    pub(crate) fn frame(&mut self, scroll: &UniformListScrollHandle, window: &mut Window) {
        let Some((mut glide, last, set)) = self.now.take() else {
            return;
        };
        let handle = scroll.0.borrow().base_handle.clone();
        let (at, max) = (handle.offset(), handle.max_offset());
        if at != set {
            return;
        }
        let now = Instant::now();
        let (by, done) = glide.step(now - last);
        let to = point(at.x, (at.y - px(by)).clamp(-max.y, px(0.0)));
        handle.set_offset(to);
        // At an end, or the file got shorter: nowhere left to go.
        if !done && to != at {
            self.now = Some((glide, now, to));
            window.request_animation_frame();
        }
    }

    /// The rows above changed size, and the list went from offset `from`
    /// to `to` to stay on the same row: the glide goes on from there.
    pub(crate) fn shift(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        if let Some((_, _, set)) = &mut self.now
            && *set == from
        {
            *set = to;
        }
    }

    pub(super) fn stop(&mut self) {
        self.now = None;
    }
}

impl DiffPanel {
    /// How many rows the sections take, above the diff's.
    pub(super) fn above(&self) -> usize {
        match &self.embed {
            Some(e) => e.start.get(),
            None => self.sections.items.len(),
        }
    }

    /// The first line of code that shows, at least half of it. `None`
    /// while the sections show at the top: then the list stays where it
    /// is.
    pub(super) fn anchor(&self) -> Option<Anchor> {
        // An offset is zero at the top, and goes down from there.
        let scrolled = -self.scroll.0.borrow().base_handle.offset().y.as_f32();
        let top = ((scrolled + row_height() / 2.0) / row_height())
            .floor()
            .max(0.0) as usize;
        let top = self.lines().row(top.checked_sub(self.above())?);
        self.body.rows.iter().skip(top).find_map(|row| match row {
            Row::Code(code) => Some(Anchor {
                new_no: code.new_no,
                old_no: code.old_no,
            }),
            _ => None,
        })
    }

    /// Scrolls `anchor`'s line to the top, or the first line after it
    /// that the rows have.
    pub(super) fn go_to(&mut self, anchor: Option<Anchor>) {
        let rows = &self.body.rows;
        let Some(anchor) = anchor.filter(|_| !rows.is_empty()) else {
            return;
        };
        let at = rows.iter().position(|row| match row {
            Row::Code(code) => match (anchor.new_no, anchor.old_no) {
                (Some(new_no), _) => code.new_no.is_some_and(|n| n >= new_no),
                (None, Some(old_no)) => code.old_no.is_some_and(|n| n >= old_no),
                (None, None) => true,
            },
            _ => false,
        });
        // Its hunk's header shows too, when the line is the hunk's first.
        let at = match at {
            Some(mut i) => {
                while i > 0 && matches!(rows[i - 1], Row::Hunk { .. } | Row::Move { .. }) {
                    i -= 1;
                }
                i
            }
            None => rows.len() - 1,
        };
        self.scroll
            .scroll_to_item_strict(self.above() + self.lines().of(at), ScrollStrategy::Top);
    }

    /// Scrolls by `dx` and `dy` pixels.
    pub fn scroll_by(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        let (at, max) = (handle.offset(), handle.max_offset());
        // An offset is zero at the top, and goes down from there.
        handle.set_offset(point(
            (at.x - px(dx)).clamp(-max.x, px(0.0)),
            (at.y - px(dy)).clamp(-max.y, px(0.0)),
        ));
        cx.notify();
    }

    /// Scrolls `dy` pixels down, or up when less than zero, gliding
    /// there over a few frames.
    pub(super) fn glide_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        self.glide.add(&self.scroll, dy);
        // The frames go on from the draw this asks for: a frame can only
        // be asked for while drawing.
        cx.notify();
    }

    /// How far a page scrolls.
    pub(super) fn page(&self) -> f32 {
        page_of(&self.scroll)
    }

    pub(crate) fn set_following(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.following != on {
            self.following = on;
            cx.notify();
        }
    }

    /// Scrolls the diff's rows `found` into the middle, and flashes them.
    pub(super) fn flash_rows(&mut self, found: Vec<usize>, cx: &mut Context<Self>) {
        let Some(&first) = found.first() else {
            return;
        };
        let line = self.above() + self.lines().of(first);
        self.scroll
            .scroll_to_item_strict(line, ScrollStrategy::Center);
        self.flash.count += 1;
        self.flash.rows = Some((Rc::new(found.into_iter().collect()), self.flash.count));
        // Gone once faded, so it doesn't flash again when scrolled back
        // into view.
        self.flash.fading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1700))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.flash.rows = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Brightens the quiet hunk under the mouse, or none.
    pub(crate) fn light_hunk(&mut self, hunk: Option<usize>, cx: &mut Context<Self>) {
        if self.lit_hunk != hunk {
            self.lit_hunk = hunk;
            cx.notify();
        }
    }
}
