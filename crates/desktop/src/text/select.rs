//! Text you can select and copy, with its colors, bold and code: a
//! `StyledText` that takes part in the window's selection, as
//! gpui-base's `SelectableText` does for plain text.
//!
//! Drag over it to select, double-click for a word, triple-click for a
//! line. The window's `TextSelectionLayer` (gpui-base's `Root` mounts
//! it) does the dragging; Ctrl+C copies (`app.rs`).
//!
//! Its links still work: a click that doesn't drag opens one. A drag
//! that starts on a link selects.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{
    TextSelection, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// A click on one of the ranges: its index in them.
type OnClick = Rc<dyn Fn(usize, &mut Window, &mut App)>;
/// The mouse is over the text at a byte, or left it.
type OnHover = Rc<dyn Fn(Option<usize>, &mut Window, &mut App)>;

/// How far the mouse may move between press and release for a click.
/// Further, it was a drag that selected.
const CLICK_SLOP: f32 = 4.0;

/// Where text that takes part in a selection sits in reading order, so
/// a drag from one text to the next selects both, and copies them in
/// order. Each place has its own band; `at` counts within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The summary panel, flags and notes.
    Summary,
    /// The comments panel.
    Comments,
    /// The line comments in the diff panel, by row.
    DiffComments,
    /// Anywhere else: a dialog, What's new, an agent's answer.
    Other,
}

/// `place`'s band, and `at` in it, as one number. Text in two places
/// never falls between the ends of a drag in one of them.
pub fn order(place: Place, at: u64) -> u64 {
    let band: u64 = match place {
        Place::Other => 1,
        Place::Summary => 2,
        Place::Comments => 3,
        Place::DiffComments => 4,
    };
    (band << 40) | (at & ((1 << 40) - 1))
}

/// Whether the mouse just selected text: a click that ends a drag over
/// text, on a row that does something when clicked, does nothing.
pub fn dragged(window: &mut Window, cx: &mut App) -> bool {
    !TextSelection::selected_text(window, cx).is_empty()
}

pub struct Selectable {
    id: ElementId,
    text: SharedString,
    styled: StyledText,
    order: u64,
    clicks: Option<(Vec<Range<usize>>, OnClick)>,
    hover: Option<OnHover>,
}

impl Selectable {
    /// `text` in `runs`. `id` must be unique among its siblings: the
    /// text keeps its selection under it from frame to frame.
    pub fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        runs: Vec<TextRun>,
    ) -> Self {
        let text = text.into();
        Selectable {
            id: id.into(),
            styled: StyledText::new(text.clone()).with_runs(runs),
            text,
            order: order(Place::Other, 0),
            clicks: None,
            hover: None,
        }
    }

    /// Where it is in reading order: see [`order`].
    pub fn order(mut self, order: u64) -> Self {
        self.order = order;
        self
    }

    /// Calls `f` with the index of the range clicked, as
    /// `InteractiveText::on_click`. Only a click that doesn't drag.
    pub fn on_click(
        mut self,
        ranges: Vec<Range<usize>>,
        f: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.clicks = Some((ranges, Rc::new(f)));
        self
    }

    /// Calls `f` with the byte the mouse is over, as it moves on the
    /// text, and `None` when it leaves.
    pub fn on_hover(mut self, f: impl Fn(Option<usize>, &mut Window, &mut App) + 'static) -> Self {
        self.hover = Some(Rc::new(f));
        self
    }
}

/// A press on a link: its range's index, and where.
type Press = (usize, Point<Pixels>);

/// What a text keeps from frame to frame.
#[derive(Clone)]
#[doc(hidden)]
pub struct Kept {
    handle: TextSelectionHandle,
    /// Where a press on a link was: its range's index and the point.
    down: Rc<Cell<Option<Press>>>,
    hovered: Rc<Cell<Option<usize>>>,
}

impl IntoElement for Selectable {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Selectable {
    type RequestLayoutState = Kept;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Kept) {
        let kept = window.with_element_state(
            global_id.expect("Selectable has an id"),
            |kept: Option<Kept>, _| {
                let kept = kept.unwrap_or_else(|| Kept {
                    handle: TextSelectionHandle::new(self.text.clone(), cx),
                    down: Rc::default(),
                    hovered: Rc::default(),
                });
                (kept.clone(), kept)
            },
        );
        let (layout, ()) = self.styled.request_layout(None, inspector_id, window, cx);
        (layout, kept)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        kept: &mut Kept,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.styled
            .prepaint(None, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_document_order(self.order)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(&kept.handle, window, cx);
        kept.handle.register(registration, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        kept: &mut Kept,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        let projection = kept.handle.update_runs(
            &[
                TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)
                    .with_document_order(self.order),
            ],
            cx,
        );
        let color = cx.theme().selection;
        for range in projection.ranges().iter().flatten() {
            paint_selection(&layout, range.clone(), color, window);
        }
        self.styled
            .paint(None, inspector_id, bounds, &mut (), &mut (), window, cx);
        self.links(&layout, kept, hitbox, window);
        self.hovers(&layout, kept, hitbox, window);
    }
}

impl Selectable {
    /// A press on a link, and its release on the same link without a
    /// drag, open it.
    fn links(&mut self, layout: &TextLayout, kept: &Kept, hitbox: &Hitbox, window: &mut Window) {
        let Some((ranges, on_click)) = self.clicks.take() else {
            return;
        };
        let ranges = Rc::new(ranges);
        let link_at = {
            let (layout, ranges) = (layout.clone(), ranges.clone());
            move |at: Point<Pixels>| {
                let ix = layout.index_for_position(at).ok()?;
                ranges.iter().position(|r| r.contains(&ix))
            }
        };
        if link_at(window.mouse_position()).is_some() {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        let down = kept.down.clone();
        let h = hitbox.clone();
        let at = link_at.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                let link = h.is_hovered(window).then(|| at(e.position)).flatten();
                down.set(link.map(|l| (l, e.position)));
            }
        });
        let down = kept.down.clone();
        let h = hitbox.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                return;
            }
            let Some((link, from)) = down.take() else {
                return;
            };
            let moved = (e.position - from).magnitude() as f32;
            if moved <= CLICK_SLOP && h.is_hovered(window) && link_at(e.position) == Some(link) {
                on_click(link, window, cx);
            }
        });
    }

    /// Tells `on_hover` what the mouse is over.
    fn hovers(&mut self, layout: &TextLayout, kept: &Kept, hitbox: &Hitbox, window: &mut Window) {
        let Some(on_hover) = self.hover.take() else {
            return;
        };
        let (layout, hovered, h) = (layout.clone(), kept.hovered.clone(), hitbox.clone());
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let now = h
                .is_hovered(window)
                .then(|| layout.index_for_position(e.position).ok())
                .flatten();
            if hovered.get() != now {
                hovered.set(now);
                on_hover(now, window, cx);
            }
        });
    }
}

/// The selected part of `range`, under the text: a box a line.
fn paint_selection(layout: &TextLayout, range: Range<usize>, color: Hsla, window: &mut Window) {
    let (Some(start), Some(end)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return;
    };
    for bounds in boxes(start, end, layout.bounds(), layout.line_height()) {
        window.paint_quad(fill(bounds, color));
    }
}

/// The boxes a selection from `start` to `end` fills, in text laid out
/// in `bounds`: to the right edge on its first line, whole lines in
/// between, and from the left edge on its last.
fn boxes(
    start: Point<Pixels>,
    end: Point<Pixels>,
    bounds: Bounds<Pixels>,
    line: Pixels,
) -> Vec<Bounds<Pixels>> {
    if start.y == end.y {
        return vec![Bounds::from_corners(start, point(end.x, end.y + line))];
    }
    let mut out = vec![Bounds::from_corners(
        start,
        point(bounds.right(), start.y + line),
    )];
    if end.y > start.y + line {
        out.push(Bounds::from_corners(
            point(bounds.left(), start.y + line),
            point(bounds.right(), end.y),
        ));
    }
    out.push(Bounds::from_corners(
        point(bounds.left(), end.y),
        point(end.x, end.y + line),
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::{Place, boxes, order};
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn a_selection_on_one_line_is_one_box() {
        let b = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(60.0)));
        let got = boxes(
            point(px(10.0), px(0.0)),
            point(px(40.0), px(0.0)),
            b,
            px(20.0),
        );
        assert_eq!(
            got,
            vec![Bounds::from_corners(
                point(px(10.0), px(0.0)),
                point(px(40.0), px(20.0))
            )]
        );
    }

    #[test]
    fn a_selection_over_three_lines_fills_the_middle_one() {
        let b = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(60.0)));
        let got = boxes(
            point(px(30.0), px(0.0)),
            point(px(20.0), px(40.0)),
            b,
            px(20.0),
        );
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].right(), px(100.0));
        assert_eq!(got[1].left(), px(0.0));
        assert_eq!(got[1].size.height, px(20.0));
        assert_eq!(got[2].right(), px(20.0));
    }

    #[test]
    fn places_keep_apart() {
        assert!(order(Place::Summary, u32::MAX as u64) < order(Place::Comments, 0));
        assert!(order(Place::Comments, 5) < order(Place::Comments, 6));
    }
}
