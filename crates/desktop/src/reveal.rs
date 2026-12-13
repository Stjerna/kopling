//! Keeps the selected card in view. A new selection glides the view to
//! fit the card and the cards it links to. When the diff panel then gets
//! wider, the canvas shrinks and the card can end up behind the panel:
//! the canvas glides just far enough to show it again. No GPUI here:
//! plain numbers, so it can be tested.

use std::time::Duration;

use crate::world::Rect;

/// Room left between the card and the canvas's edge.
pub const MARGIN: f32 = 24.0;
/// How long the canvas takes to glide to the card.
pub const GLIDE: Duration = Duration::from_millis(250);

/// How far to move a stretch from `lo` to `hi` so it shows inside `0` to
/// `size`. Zero when it shows already. Otherwise it moves just enough,
/// and leaves `margin` at the edge. A stretch too big to show whole
/// shows its start.
pub fn shift(lo: f32, hi: f32, size: f32, margin: f32) -> f32 {
    if lo >= 0.0 && hi <= size {
        return 0.0;
    }
    if hi - lo + 2.0 * margin > size || lo < 0.0 {
        return margin - lo;
    }
    size - margin - hi
}

/// A move of the canvas spread over [`GLIDE`]. It hands out the move a
/// bit at a time, so it adds up with any other move made meanwhile, like
/// the speed check's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanGlide {
    /// The whole move.
    by: (f32, f32),
    /// How much of it is done, from 0 to 1.
    done: f32,
}

impl PanGlide {
    pub fn new(by: (f32, f32)) -> PanGlide {
        PanGlide { by, done: 0.0 }
    }

    /// What is still to move.
    pub fn left(&self) -> (f32, f32) {
        let rest = 1.0 - self.done;
        (self.by.0 * rest, self.by.1 * rest)
    }

    /// The move to make now, `elapsed` after the start, and whether the
    /// glide is over. It starts fast and slows down at the end.
    pub fn step(&mut self, elapsed: Duration) -> ((f32, f32), bool) {
        let t = (elapsed.as_secs_f32() / GLIDE.as_secs_f32()).min(1.0);
        let done = 1.0 - (1.0 - t).powi(3);
        let k = done - self.done;
        self.done = done;
        ((self.by.0 * k, self.by.1 * k), t >= 1.0)
    }
}

/// Room round the cards a fit shows, as a share of their size.
pub const FIT_PADDING: f32 = 0.2;
/// A fit zooms in no further than this.
pub const FIT_MAX_ZOOM: f32 = 1.2;
/// A read fit zooms in no further than this.
pub const READ_MAX_ZOOM: f32 = 1.6;
/// Screen pixels left above the top of what a read fit shows, when the
/// card is too tall to fit.
pub const READ_TOP: f32 = 48.0;
/// How long the view takes to glide to a fit.
pub const FIT_GLIDE: Duration = Duration::from_millis(300);

/// The selected card and the cards it links to, either way, as a key:
/// their names, sorted, one a line. A live update with the same links
/// makes the same key, so the view stays put. `links` are each link's
/// two ends.
pub fn focus_key<'a>(selected: &str, links: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut set = std::collections::BTreeSet::from([selected]);
    for (from, to) in links {
        if from == selected {
            set.insert(to);
        } else if to == selected {
            set.insert(from);
        }
    }
    set.into_iter().collect::<Vec<_>>().join("\n")
}

/// The smallest rectangle round them all. `None` with none.
pub fn around(rects: impl Iterator<Item = Rect>) -> Option<Rect> {
    rects.fold(None, |all: Option<Rect>, r| {
        let Some(a) = all else { return Some(r) };
        let (x, y) = (a.x.min(r.x), a.y.min(r.y));
        let (right, bottom) = ((a.x + a.w).max(r.x + r.w), (a.y + a.h).max(r.y + r.h));
        Some(Rect {
            x,
            y,
            w: right - x,
            h: bottom - y,
        })
    })
}

/// A pan and a zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub pan: (f32, f32),
    pub zoom: f32,
}

/// The view that shows `r` in the middle of a canvas `size` big, with
/// [`FIT_PADDING`] round it, zoomed in or out but kept from `min` to
/// `max`. As React Flow's `fitView`.
pub fn fit(r: Rect, size: (f32, f32), min: f32, max: f32) -> View {
    let k = 1.0 + FIT_PADDING;
    let zoom = (size.0 / (r.w * k).max(1.0))
        .min(size.1 / (r.h * k).max(1.0))
        .clamp(min, max);
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    View {
        pan: (size.0 / 2.0 - cx * zoom, size.1 / 2.0 - cy * zoom),
        zoom,
    }
}

/// The view that shows one card `r` big enough to read its code: zoomed
/// to fill the canvas `size` by its width, with [`FIT_PADDING`] round
/// it and zoomed from `min` to `max`. A card that fits is in the
/// middle, as in `fit`. A card too tall shows from `top` (kept inside
/// the card) down, `top` [`READ_TOP`] pixels below the canvas's top
/// edge, and never scrolled past the card's end.
pub fn fit_read(r: Rect, top: f32, size: (f32, f32), min: f32, max: f32) -> View {
    let k = 1.0 + FIT_PADDING;
    let zoom = (size.0 / (r.w * k).max(1.0)).clamp(min, max);
    let cx = r.x + r.w / 2.0;
    let pan0 = size.0 / 2.0 - cx * zoom;
    let mut pan1 = size.1 / 2.0 - (r.y + r.h / 2.0) * zoom;
    if r.h * k * zoom > size.1 {
        let t = top.clamp(r.y, r.y + r.h);
        pan1 = READ_TOP - t * zoom;
        let bottom = size.1 - READ_TOP - (r.y + r.h) * zoom;
        if (r.y + r.h) * zoom + pan1 < size.1 - READ_TOP {
            pan1 = bottom;
        }
    }
    View {
        pan: (pan0, pan1),
        zoom,
    }
}

/// A glide of the view, pan and zoom together, over [`FIT_GLIDE`]. The
/// zoom changes by the same factor each moment, and the spot in the
/// middle of the canvas moves straight, so a big zoom in doesn't swing
/// the cards about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewGlide {
    from: View,
    to: View,
    /// The canvas's size it aims in.
    size: (f32, f32),
}

impl ViewGlide {
    pub fn new(from: View, to: View, size: (f32, f32)) -> ViewGlide {
        ViewGlide { from, to, size }
    }

    /// The canvas's size it aims in: a new size needs a new aim.
    pub fn size(&self) -> (f32, f32) {
        self.size
    }

    /// Where it ends.
    pub fn to(&self) -> View {
        self.to
    }

    /// The view `elapsed` after the start, and whether the glide is over.
    /// It starts fast and slows down at the end.
    pub fn step(&self, elapsed: Duration) -> (View, bool) {
        let t = (elapsed.as_secs_f32() / FIT_GLIDE.as_secs_f32()).min(1.0);
        if t >= 1.0 {
            return (self.to, true);
        }
        let e = 1.0 - (1.0 - t).powi(3);
        let (a, b) = (self.from, self.to);
        let zoom = a.zoom * (b.zoom / a.zoom).powf(e);
        let (mx, my) = (self.size.0 / 2.0, self.size.1 / 2.0);
        // The spot in the middle, on the canvas, before and after.
        let mid = |v: View| ((mx - v.pan.0) / v.zoom, (my - v.pan.1) / v.zoom);
        let ((x0, y0), (x1, y1)) = (mid(a), mid(b));
        let (x, y) = (x0 + (x1 - x0) * e, y0 + (y1 - y0) * e);
        let view = View {
            pan: (mx - x * zoom, my - y * zoom),
            zoom,
        };
        (view, false)
    }
}

/// What the view does when the canvas changes size, like when a side
/// panel opens or closes, with no file open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resize {
    /// Fit the whole canvas again: the view still shows it as it was fit.
    Refit,
    /// Pan by this much, so the spot in the middle stays in the middle:
    /// the view was moved by hand.
    Shift(f32, f32),
}

/// What to do as the canvas goes from `before` to `now` big, with the
/// view at `view`. `fitted` is the view the last whole fit left, if any.
pub fn on_resize(view: View, fitted: Option<View>, before: (f32, f32), now: (f32, f32)) -> Resize {
    let same = |a: View, b: View| {
        (a.pan.0 - b.pan.0).abs() < 0.5
            && (a.pan.1 - b.pan.1).abs() < 0.5
            && (a.zoom - b.zoom).abs() < 1e-4
    };
    if fitted.is_some_and(|f| same(f, view)) {
        return Resize::Refit;
    }
    Resize::Shift((now.0 - before.0) / 2.0, (now.1 - before.1) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_key_is_the_card_and_its_links_either_way_sorted() {
        let links = [("b", "a"), ("a", "c"), ("x", "y"), ("c", "a")];
        let key = focus_key("a", links.iter().map(|&(f, t)| (f, t)));
        assert_eq!(key, "a\nb\nc");
        assert_eq!(focus_key("z", links.iter().map(|&(f, t)| (f, t))), "z");
    }

    #[test]
    fn around_holds_every_rect() {
        assert_eq!(around(std::iter::empty()), None);
        let all = around([rect(0.0, 10.0, 50.0, 20.0), rect(-30.0, 40.0, 10.0, 10.0)].into_iter());
        assert_eq!(all, Some(rect(-30.0, 10.0, 80.0, 40.0)));
    }

    #[test]
    fn a_fit_puts_the_cards_in_the_middle_with_room_round_them() {
        // 1,000 wide and 100 high in a canvas 600 by 600: the width
        // decides, with a fifth more room.
        let v = fit(rect(0.0, 0.0, 1000.0, 100.0), (600.0, 600.0), 0.05, 1.2);
        assert!((v.zoom - 0.5).abs() < 1e-5, "{v:?}");
        assert!((v.pan.0 - 50.0).abs() < 1e-3 && (v.pan.1 - 275.0).abs() < 1e-3);
    }

    #[test]
    fn a_fit_zooms_in_no_further_than_its_most() {
        let v = fit(
            rect(100.0, 100.0, 200.0, 50.0),
            (1200.0, 800.0),
            0.05,
            FIT_MAX_ZOOM,
        );
        assert_eq!(v.zoom, FIT_MAX_ZOOM);
        // The cards' middle, (200, 125), is in the canvas's middle.
        assert!((v.pan.0 + 200.0 * 1.2 - 600.0).abs() < 1e-3);
        assert!((v.pan.1 + 125.0 * 1.2 - 400.0).abs() < 1e-3);
    }

    #[test]
    fn a_fit_zooms_out_no_further_than_its_least() {
        let v = fit(rect(0.0, 0.0, 1e6, 1e6), (800.0, 600.0), 0.05, 1.2);
        assert_eq!(v.zoom, 0.05);
    }

    #[test]
    fn a_read_fit_of_a_short_card_stops_at_its_most_and_is_in_the_middle() {
        let v = fit_read(
            rect(0.0, 0.0, 400.0, 200.0),
            0.0,
            (1000.0, 800.0),
            0.05,
            READ_MAX_ZOOM,
        );
        assert_eq!(v.zoom, READ_MAX_ZOOM);
        // The card's middle, (200, 100), is in the canvas's middle.
        assert!((v.pan.0 + 200.0 * 1.6 - 500.0).abs() < 1e-3, "{v:?}");
        assert!((v.pan.1 + 100.0 * 1.6 - 400.0).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn a_read_fit_of_a_tall_card_shows_the_top_chosen_below_the_edge() {
        let v = fit_read(
            rect(0.0, 0.0, 1000.0, 5000.0),
            1000.0,
            (600.0, 600.0),
            0.05,
            1.6,
        );
        assert!((v.zoom - 0.5).abs() < 1e-5, "{v:?}");
        // 1000 lands at screen height 48.
        assert!((1000.0 * v.zoom + v.pan.1 - 48.0).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn a_read_fit_stops_at_the_card_end() {
        let v = fit_read(
            rect(0.0, 0.0, 1000.0, 5000.0),
            4950.0,
            (600.0, 600.0),
            0.05,
            1.6,
        );
        // The card's end is at the canvas's bottom edge less READ_TOP.
        assert!(
            (5000.0 * v.zoom + v.pan.1 - (600.0 - 48.0)).abs() < 1e-3,
            "{v:?}"
        );
    }

    #[test]
    fn a_read_fit_keeps_a_top_above_the_card_at_its_top() {
        let v = fit_read(
            rect(0.0, 0.0, 1000.0, 5000.0),
            -500.0,
            (600.0, 600.0),
            0.05,
            1.6,
        );
        // The card's top, 0, lands at screen height 48.
        assert!((0.0 * v.zoom + v.pan.1 - 48.0).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn a_view_glide_lands_where_it_aims_and_starts_where_it_was() {
        let from = View {
            pan: (10.0, 20.0),
            zoom: 0.05,
        };
        let to = View {
            pan: (-900.0, -300.0),
            zoom: 1.2,
        };
        let glide = ViewGlide::new(from, to, (800.0, 600.0));
        let (start, over) = glide.step(Duration::ZERO);
        assert!(!over);
        assert!((start.pan.0 - 10.0).abs() < 1e-3 && (start.pan.1 - 20.0).abs() < 1e-3);
        assert!((start.zoom - 0.05).abs() < 1e-6);
        assert_eq!(glide.step(FIT_GLIDE), (to, true));
        assert_eq!(glide.step(FIT_GLIDE * 2), (to, true));
    }

    #[test]
    fn a_view_glide_zooms_by_the_same_factor_and_slows_down() {
        let from = View {
            pan: (0.0, 0.0),
            zoom: 0.1,
        };
        let to = View {
            pan: (0.0, 0.0),
            zoom: 1.0,
        };
        let glide = ViewGlide::new(from, to, (800.0, 600.0));
        let zoom = |ms| glide.step(Duration::from_millis(ms)).0.zoom;
        // Fast at first, slow at the end, in steps of factor.
        let (a, b, c, d) = (zoom(0), zoom(75), zoom(150), zoom(225));
        assert!(b / a > c / b && c / b > d / c, "{a} {b} {c} {d}");
        assert!(zoom(299) < 1.0 && zoom(299) > 0.99);
    }

    #[test]
    fn a_card_that_shows_stays_put() {
        assert_eq!(shift(0.0, 100.0, 500.0, MARGIN), 0.0);
        assert_eq!(shift(10.0, 490.0, 500.0, MARGIN), 0.0);
        assert_eq!(shift(400.0, 500.0, 500.0, MARGIN), 0.0);
    }

    #[test]
    fn a_card_behind_the_right_edge_moves_just_into_view() {
        // From 450 to 550 in a room 500 wide: 74 to the left.
        assert_eq!(shift(450.0, 550.0, 500.0, 24.0), -74.0);
        // All the way out to the right.
        assert_eq!(shift(900.0, 1000.0, 500.0, 24.0), -524.0);
    }

    #[test]
    fn a_card_past_the_left_edge_moves_right() {
        assert_eq!(shift(-30.0, 70.0, 500.0, 24.0), 54.0);
    }

    #[test]
    fn a_card_too_big_for_the_room_shows_its_start() {
        assert_eq!(shift(300.0, 800.0, 400.0, 24.0), -276.0);
        assert_eq!(shift(-100.0, 400.0, 400.0, 24.0), 124.0);
    }

    #[test]
    fn a_glide_hands_out_the_whole_move_once() {
        let mut glide = PanGlide::new((-300.0, 40.0));
        let mut moved = (0.0, 0.0);
        let mut over = false;
        for ms in [16, 40, 100, 180, 260, 400] {
            let ((dx, dy), end) = glide.step(Duration::from_millis(ms));
            moved = (moved.0 + dx, moved.1 + dy);
            over = end;
        }
        assert!(over);
        assert!((moved.0 + 300.0).abs() < 1e-3 && (moved.1 - 40.0).abs() < 1e-3);
        assert_eq!(glide.left(), (0.0, 0.0));
    }

    #[test]
    fn a_glide_starts_fast_and_slows_down() {
        let mut glide = PanGlide::new((100.0, 0.0));
        let ((first, _), _) = glide.step(GLIDE / 4);
        let ((second, _), _) = glide.step(GLIDE / 2);
        let ((third, _), _) = glide.step(GLIDE * 3 / 4);
        assert!(first > second && second > third, "{first} {second} {third}");
        assert!(!glide.step(GLIDE * 9 / 10).1);
        assert!((glide.left().0 - 100.0 * 0.001).abs() < 1e-3);
    }

    #[test]
    fn a_view_as_it_was_fit_fits_again_when_the_canvas_changes_size() {
        let v = View {
            pan: (10.0, 20.0),
            zoom: 0.5,
        };
        assert_eq!(
            on_resize(v, Some(v), (1000.0, 800.0), (600.0, 800.0)),
            Resize::Refit
        );
    }

    #[test]
    fn a_view_moved_by_hand_keeps_its_middle_when_the_canvas_changes_size() {
        let fitted = View {
            pan: (10.0, 20.0),
            zoom: 0.5,
        };
        let moved = View {
            pan: (90.0, 20.0),
            zoom: 0.5,
        };
        assert_eq!(
            on_resize(moved, Some(fitted), (1000.0, 800.0), (600.0, 800.0)),
            Resize::Shift(-200.0, 0.0)
        );
        assert_eq!(
            on_resize(moved, None, (600.0, 800.0), (1000.0, 700.0)),
            Resize::Shift(200.0, -50.0)
        );
    }
}
