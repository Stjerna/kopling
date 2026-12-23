//! Moving through the rows: going to a row, scrolling, gliding, paging,
//! and flashing the rows you land on.

use super::*;

/// Rows that flash, after a jump to them.
#[derive(Default)]
pub(super) struct Flash {
    /// Which rows, by their index in the list, and which flash it is.
    pub(super) rows: Option<(Rc<HashSet<usize>>, usize)>,
    /// Counts the flashes, so a second one on the same rows shows.
    count: usize,
    /// Ends it once it faded.
    fading: Option<Task<()>>,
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
        let top = ((scrolled + ROW / 2.0) / ROW).floor().max(0.0) as usize;
        let top = top.checked_sub(self.above())?;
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
            .scroll_to_item_strict(self.above() + at, ScrollStrategy::Top);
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
    /// there over a few frames. Pressed again on the way, it goes on from
    /// where the glide was headed.
    pub(crate) fn glide_by(&mut self, dy: f32, cx: &mut Context<Self>) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        let (at, max) = (handle.offset(), handle.max_offset());
        let (mut glide, last) = match self.glide.take() {
            Some((g, last, set)) if at == set => (g, last),
            _ => (crate::key_glide::KeyGlide::default(), Instant::now()),
        };
        glide.add(dy);
        // An offset is zero at the top, and goes down from there.
        glide.keep_within(at.y.as_f32(), (at.y + max.y).as_f32());
        self.glide = Some((glide, last, at));
        // The frames go on from the draw this asks for: a frame can only
        // be asked for while drawing.
        cx.notify();
    }

    /// Moves a key's glide on by a frame.
    pub(crate) fn glide_frame(&mut self, window: &mut Window) {
        let Some((mut glide, last, set)) = self.glide.take() else {
            return;
        };
        let handle = self.scroll.0.borrow().base_handle.clone();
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
            self.glide = Some((glide, now, to));
            window.request_animation_frame();
        }
    }

    /// How far a page scrolls: the panel's height, less two rows.
    pub(crate) fn page(&self) -> f32 {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        (height.as_f32() - ROW * 2.0).max(STEP)
    }

    pub(crate) fn set_following(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.following != on {
            self.following = on;
            cx.notify();
        }
    }

    /// Scrolls the diff's rows `found` into the middle, and flashes them.
    pub(super) fn flash_rows(&mut self, found: Vec<usize>, cx: &mut Context<Self>) {
        let above = self.above();
        let Some(&first) = found.first() else {
            return;
        };
        self.scroll
            .scroll_to_item_strict(above + first, ScrollStrategy::Center);
        self.flash.count += 1;
        self.flash.rows = Some((
            Rc::new(found.into_iter().map(|i| above + i).collect()),
            self.flash.count,
        ));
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
