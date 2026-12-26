//! Paints the canvas's lines. A level or upright piece is a thin quad,
//! far cheaper than a stroked path, and the layout's lines are all level
//! or upright. Only a line mid-glide runs slanted, and a line of a card
//! being moved is a curve.

use gpui_kit::*;
use kopling_canvas::Direction;

use crate::world::Rect;

/// A line's points on screen, and whether it's lit, dim or plain.
pub struct Line {
    pub points: Vec<Point<Pixels>>,
    pub color: Hsla,
    pub width: f32,
    /// Arrow heads at the end, and at the start for a two-way link.
    pub two_way: bool,
    /// `points` are a curve's start, its two control points and its end:
    /// see [`curve`].
    pub curve: bool,
    /// Dotted: in Diff, a line with an end its card doesn't show.
    pub dotted: bool,
}

/// Where a line leaves card `s` and comes into card `t`: right side to
/// left, or bottom to top when it runs down.
pub fn ends(way: Direction, s: Rect, t: Rect) -> ((f32, f32), (f32, f32)) {
    match way {
        Direction::Right => ((s.x + s.w, s.y + s.h / 2.0), (t.x, t.y + t.h / 2.0)),
        Direction::Down => ((s.x + s.w / 2.0, s.y + s.h), (t.x + t.w / 2.0, t.y)),
    }
}

/// A curve between two cards' [`ends`], as React Flow's `getBezierPath`
/// draws it: its start, two control points and its end, on the canvas.
pub fn curve(way: Direction, from: (f32, f32), to: (f32, f32)) -> [(f32, f32); 4] {
    let turn = |(x, y): (f32, f32)| (y, x);
    match way {
        Direction::Right => curve_sides(from, 1.0, to, -1.0),
        Direction::Down => curve_sides(turn(from), 1.0, turn(to), -1.0).map(turn),
    }
}

/// A curve that leaves level by the side `out` says, 1.0 for a card's
/// right side and -1.0 for its left, and comes in level by the side
/// `inn` says. Both on one side, as between cards in a column, it loops
/// out and back, wide enough to clear the card's edge.
pub fn curve_sides(from: (f32, f32), out: f32, to: (f32, f32), inn: f32) -> [(f32, f32); 4] {
    let (c1, c2) = if out == inn {
        let reach = 40.0 + ((to.1 - from.1).abs() * 0.15).min(80.0);
        (from.0 + out * reach, to.0 + inn * reach)
    } else {
        // React Flow's reach: half the way ahead, a little when behind.
        let reach = |d: f32| {
            if d >= 0.0 {
                0.5 * d
            } else {
                0.25 * 25.0 * (-d).sqrt()
            }
        };
        (
            from.0 + out * reach(out * (to.0 - from.0)),
            to.0 + inn * reach(inn * (from.0 - to.0)),
        )
    };
    [from, (c1, from.1), (c2, to.1), to]
}

/// Paints the lines that show in `view`.
pub fn paint_lines(lines: Vec<Line>, view: Bounds<Pixels>, arrows: bool, window: &mut Window) {
    for line in lines {
        let pts = &line.points;
        if pts.len() < 2 || !shows(pts, view) {
            continue;
        }
        let w = px(line.width);
        if line.curve && pts.len() == 4 {
            paint_curve(&line, arrows, window);
            continue;
        }
        for (i, pair) in pts.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            if a.x == b.x || a.y == b.y {
                // Each piece also covers the corner at its end, and the
                // next one starts past it, so no corner is painted twice.
                let (lo, hi) = (a.min(&b), a.max(&b));
                let half = w / 2.0;
                let (mut x0, mut y0) = (lo.x - half, lo.y - half);
                let (mut x1, mut y1) = (hi.x + half, hi.y + half);
                if i > 0 {
                    match (b.x > a.x, b.x < a.x, b.y > a.y) {
                        (true, _, _) => x0 += w,
                        (_, true, _) => x1 -= w,
                        (_, _, true) => y0 += w,
                        _ => y1 -= w,
                    }
                }
                if x0 >= x1 || y0 >= y1 {
                    continue;
                }
                window.paint_quad(fill(
                    Bounds::from_corners(point(x0, y0), point(x1, y1)),
                    line.color,
                ));
            } else {
                let mut path = PathBuilder::stroke(w);
                path.move_to(a);
                path.line_to(b);
                if let Ok(path) = path.build() {
                    window.paint_path(path, line.color);
                }
            }
        }
        if arrows {
            let n = pts.len();
            arrow(pts[n - 2], pts[n - 1], line.color, line.width, window);
            if line.two_way {
                arrow(pts[1], pts[0], line.color, line.width, window);
            }
        }
    }
}

/// The dots on a card's side where a line meets a row, in Diff: ringed
/// in the card's color, so they read on the card's edge.
pub fn paint_dots(
    dots: &[(Point<Pixels>, Hsla)],
    view: Bounds<Pixels>,
    zoom: f32,
    pal: &crate::theme::Palette,
    window: &mut Window,
) {
    if zoom < 0.3 {
        return;
    }
    let r = px((3.5 * zoom).clamp(2.0, 5.0));
    for &(at, color) in dots {
        let at = at + view.origin;
        if !view.contains(&at) {
            continue;
        }
        window.paint_quad(
            fill(
                Bounds::new(point(at.x - r, at.y - r), size(r * 2.0, r * 2.0)),
                color,
            )
            .corner_radii(r)
            .border_widths(px(1.5))
            .border_color(pal.surface),
        );
    }
}

/// How many steps a dotted curve is walked in.
const SAMPLES: usize = 160;

/// A line of a card being moved: a curve, with its arrows level,
/// or upright when it runs down.
fn paint_curve(line: &Line, arrows: bool, window: &mut Window) {
    let [a, c1, c2, b] = [
        line.points[0],
        line.points[1],
        line.points[2],
        line.points[3],
    ];
    if line.dotted {
        // Round dots, one every few pixels along the curve.
        let dot = (line.width + 0.75).max(2.0);
        let gap = dot + 4.0;
        let at = |t: f32| {
            let u = 1.0 - t;
            let mix = |p: [f32; 4]| {
                u * u * u * p[0]
                    + 3.0 * u * u * t * p[1]
                    + 3.0 * u * t * t * p[2]
                    + t * t * t * p[3]
            };
            point(
                px(mix([
                    a.x.as_f32(),
                    c1.x.as_f32(),
                    c2.x.as_f32(),
                    b.x.as_f32(),
                ])),
                px(mix([
                    a.y.as_f32(),
                    c1.y.as_f32(),
                    c2.y.as_f32(),
                    b.y.as_f32(),
                ])),
            )
        };
        let mut prev = a;
        let mut walked = gap;
        for i in 0..=SAMPLES {
            let p = at(i as f32 / SAMPLES as f32);
            let step = p - prev;
            walked += (step.x.as_f32().powi(2) + step.y.as_f32().powi(2)).sqrt();
            prev = p;
            if walked >= gap {
                walked = 0.0;
                let r = px(dot / 2.0);
                window.paint_quad(
                    fill(
                        Bounds::new(point(p.x - r, p.y - r), size(r * 2.0, r * 2.0)),
                        line.color,
                    )
                    .corner_radii(r),
                );
            }
        }
    } else {
        let mut path = PathBuilder::stroke(px(line.width));
        path.move_to(a);
        path.cubic_bezier_to(b, c1, c2);
        if let Ok(path) = path.build() {
            window.paint_path(path, line.color);
        }
    }
    if arrows {
        // Arrows come in straight, from the side their curve does.
        let sign = |toward: Pixels, at: Pixels| px(if toward > at { 1.0 } else { -1.0 });
        let back = |c: Point<Pixels>, at: Point<Pixels>| {
            if c.y == at.y {
                point(sign(c.x, at.x), px(0.0))
            } else {
                point(px(0.0), sign(c.y, at.y))
            }
        };
        arrow(b + back(c2, b), b, line.color, line.width, window);
        if line.two_way {
            arrow(a + back(c1, a), a, line.color, line.width, window);
        }
    }
}

/// Whether any of a line's box falls in `view`.
fn shows(pts: &[Point<Pixels>], view: Bounds<Pixels>) -> bool {
    let (mut lo, mut hi) = (pts[0], pts[0]);
    for p in pts {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let pad = px(8.0);
    hi.x + pad >= view.left()
        && hi.y + pad >= view.top()
        && lo.x - pad <= view.right()
        && lo.y - pad <= view.bottom()
}

fn arrow(from: Point<Pixels>, to: Point<Pixels>, color: Hsla, width: f32, window: &mut Window) {
    let (dx, dy) = ((to.x - from.x).as_f32(), (to.y - from.y).as_f32());
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.01 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let size = 4.0 + width * 2.0;
    let back = point(to.x - px(ux * size), to.y - px(uy * size));
    let side = point(px(-uy * size * 0.5), px(ux * size * 0.5));
    let mut path = PathBuilder::fill();
    path.move_to(to);
    path.line_to(back + side);
    path.line_to(back - side);
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use kopling_canvas::Direction;

    use super::{curve, ends};
    use crate::world::Rect;

    #[test]
    fn a_line_down_leaves_by_the_bottom_and_comes_in_by_the_top() {
        let card = |x, y| Rect {
            x,
            y,
            w: 240.0,
            h: 84.0,
        };
        let (from, to) = ends(Direction::Down, card(0.0, 0.0), card(300.0, 200.0));
        assert_eq!((from, to), ((120.0, 84.0), (420.0, 200.0)));
        let [a, c1, c2, b] = curve(Direction::Down, from, to);
        assert_eq!((a, b), (from, to));
        assert_eq!((c1.0, c2.0), (from.0, to.0), "straight out and in");
        assert!(c1.1 > from.1 && c2.1 < to.1);
    }
}
