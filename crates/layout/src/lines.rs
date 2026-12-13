//! Lines for the links, once the cards are placed. Each turns at right
//! angles, goes around the cards in its way, and keeps off lines drawn
//! before it, or shares their path when that's shorter. A port of the
//! UI's `edgeRoutes.ts`, which still redraws lines after a card is moved.
//! The desktop app redraws them with [`route_line`] too.

use serde::{Deserialize, Serialize};

/// How far a line keeps from the cards it passes.
const GAP: f64 = 16.0;
/// How far a line runs straight out of a card before it may turn.
const STUB: f64 = 24.0;
/// What one turn costs, in pixels of length. Fewer turns read easier.
const BEND: f64 = 120.0;
/// How far past its two cards a line looks for a way first.
const REACH: f64 = 600.0;
/// Room between lines that run side by side.
const SPREAD: f64 = 10.0;
/// What running on top of another line costs, per pixel shared.
const SHARE: f64 = 3.0;

/// Directions, turning clockwise; up is 3.
const RIGHT: usize = 0;
const DOWN: usize = 1;
const LEFT: usize = 2;
const STEPS: [(isize, isize); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A card's place and size, from the top left of the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }

    fn grow(&self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }

    fn contains(&self, p: Point) -> bool {
        p.x > self.x && p.x < self.right() && p.y > self.y && p.y < self.bottom()
    }
}

/// Sorted, with values closer than half a pixel merged.
fn axis(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::with_capacity(values.len());
    for (i, &v) in values.iter().enumerate() {
        if i == 0 || v - values[i - 1] >= 0.5 {
            out.push(v);
        }
    }
    out
}

/// The first index in sorted `xs` at or past `v`.
fn index_of(xs: &[f64], v: f64) -> usize {
    xs.partition_point(|&x| x < v - 0.25)
}

/// A min-heap of grid states by cost. Like the UI's, so ties break the
/// same way and both draw the same lines.
#[derive(Default)]
struct Heap {
    items: Vec<(usize, f64)>,
}

impl Heap {
    fn push(&mut self, key: usize, cost: f64) {
        let a = &mut self.items;
        a.push((key, cost));
        let mut i = a.len() - 1;
        while i > 0 {
            let p = (i - 1) / 2;
            if a[p].1 <= a[i].1 {
                break;
            }
            a.swap(p, i);
            i = p;
        }
    }

    fn pop(&mut self) -> Option<(usize, f64)> {
        let a = &mut self.items;
        let top = *a.first()?;
        let last = a.pop()?;
        if !a.is_empty() {
            a[0] = last;
            let mut i = 0;
            loop {
                let (l, r) = (2 * i + 1, 2 * i + 2);
                let mut m = i;
                if l < a.len() && a[l].1 < a[m].1 {
                    m = l;
                }
                if r < a.len() && a[r].1 < a[m].1 {
                    m = r;
                }
                if m == i {
                    break;
                }
                a.swap(m, i);
                i = m;
            }
        }
        Some(top)
    }
}

struct Stretch {
    at: f64,
    from: f64,
    to: f64,
}

/// The straight stretches of lines already drawn, to keep new ones off
/// them. Each list is sorted by where its stretches run, so a search
/// step only looks at the few nearby.
#[derive(Default)]
pub struct Taken {
    level: Vec<Stretch>,
    upright: Vec<Stretch>,
}

impl Taken {
    pub fn add(&mut self, points: &[Point]) {
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (list, stretch) = if a.y == b.y {
                (
                    &mut self.level,
                    Stretch {
                        at: a.y,
                        from: a.x.min(b.x),
                        to: a.x.max(b.x),
                    },
                )
            } else if a.x == b.x {
                (
                    &mut self.upright,
                    Stretch {
                        at: a.x,
                        from: a.y.min(b.y),
                        to: a.y.max(b.y),
                    },
                )
            } else {
                continue;
            };
            let i = list.partition_point(|s| s.at <= stretch.at);
            list.insert(i, stretch);
        }
    }

    /// How much of a level or upright stretch at `at`, from `a` to `b`,
    /// runs on top of a line.
    fn overlap(&self, level: bool, at: f64, a: f64, b: f64) -> f64 {
        let (from, to) = (a.min(b), a.max(b));
        let list = if level { &self.level } else { &self.upright };
        let first = list.partition_point(|s| s.at <= at - SPREAD / 2.0);
        list[first..]
            .iter()
            .take_while(|s| s.at < at + SPREAD / 2.0)
            .map(|s| (to.min(s.to) - from.max(s.from)).max(0.0))
            .sum()
    }
}

/// Straight stretches from `from` to `to` that turn at right angles and
/// keep clear of `blocks`, or none if none can. Only points within
/// `window` count. Leaves `from` heading right and reaches `to` heading
/// right, like the lines ELK draws.
fn search(
    from: Point,
    to: Point,
    blocks: &[Rect],
    window: Rect,
    taken: &Taken,
) -> Option<Vec<Point>> {
    let (right, bottom) = (window.right(), window.bottom());
    let near: Vec<&Rect> = blocks
        .iter()
        .filter(|b| b.x < right && b.right() > window.x && b.y < bottom && b.bottom() > window.y)
        .collect();

    // Lines run along the edges of the blocks, through the middle of the
    // gaps between them, beside each other there, and level with both ends.
    let edges_x = axis(near.iter().flat_map(|b| [b.x, b.right()]).collect());
    let edges_y = axis(near.iter().flat_map(|b| [b.y, b.bottom()]).collect());
    let middles = |vs: &[f64]| -> Vec<f64> {
        vs.windows(2)
            .flat_map(|pair| {
                let m = (pair[0] + pair[1]) / 2.0;
                [-2.0, -1.0, 0.0, 1.0, 2.0]
                    .map(|n| m + n * SPREAD)
                    .into_iter()
                    .filter(move |&x| x > pair[0] && x < pair[1])
            })
            .collect()
    };
    let grid = |edges: &[f64], a: f64, b: f64, lo: f64, hi: f64| {
        let mut vs = edges.to_vec();
        vs.extend(middles(edges));
        vs.extend([a, b, (a + b) / 2.0, lo, hi]);
        axis(vs.into_iter().map(|v| v.clamp(lo, hi)).collect())
    };
    let xs = grid(&edges_x, from.x, to.x, window.x, right);
    let ys = grid(&edges_y, from.y, to.y, window.y, bottom);
    let (w, h) = (xs.len(), ys.len());

    // Which cells, between neighbouring grid lines, a block covers.
    let mut covered = vec![false; w * h];
    for b in &near {
        let (i0, i1) = (index_of(&xs, b.x), index_of(&xs, b.right()));
        let (j0, j1) = (index_of(&ys, b.y), index_of(&ys, b.bottom()));
        for j in j0..j1 {
            for i in i0..i1 {
                covered[j * w + i] = true;
            }
        }
    }
    // Outside the window counts as covered, so a line along its edge
    // can't run through a block that sticks out past it.
    let cell = |i: isize, j: isize| {
        let inside = i >= 0 && j >= 0 && (i as usize) + 1 < w && (j as usize) + 1 < h;
        !inside || covered[j as usize * w + i as usize]
    };
    // A step is blocked when it runs between two covered cells, so lines
    // may follow a block's edge but not cross it.
    let open = |i: usize, j: usize, dir: usize| {
        let (i, j) = (i as isize, j as isize);
        match dir {
            RIGHT => (i as usize) + 1 < w && !(cell(i, j - 1) && cell(i, j)),
            LEFT => i > 0 && !(cell(i - 1, j - 1) && cell(i - 1, j)),
            DOWN => (j as usize) + 1 < h && !(cell(i - 1, j) && cell(i, j)),
            _ => j > 0 && !(cell(i - 1, j - 1) && cell(i, j - 1)),
        }
    };

    let (si, sj) = (index_of(&xs, from.x), index_of(&ys, from.y));
    let (ti, tj) = (index_of(&xs, to.x), index_of(&ys, to.y));
    let key = |i: usize, j: usize, dir: usize| ((j * w + i) << 2) | dir;
    // The length left, and the fewest turns left: it must reach `to`
    // heading right, so a line off its row turns up or down and back,
    // and one heading the wrong way turns at least twice.
    let guess = |i: usize, j: usize, dir: usize| {
        let turns = if j != tj {
            if dir == RIGHT || dir == LEFT {
                2.0
            } else {
                1.0
            }
        } else if dir == RIGHT && i <= ti {
            0.0
        } else if dir == RIGHT || dir == LEFT {
            2.0
        } else {
            1.0
        };
        (xs[i] - xs[ti]).abs() + (ys[j] - ys[tj]).abs() + turns * BEND
    };

    // How much each step between two grid points runs on top of a line,
    // by the point it starts from and the way it goes. Worked out once.
    let mut shared = vec![f64::NAN; w * h * 4];
    let mut cost = vec![f64::INFINITY; w * h * 4];
    let mut back = vec![usize::MAX; w * h * 4];
    let mut heap = Heap::default();
    let start = key(si, sj, RIGHT);
    cost[start] = 0.0;
    heap.push(start, guess(si, sj, RIGHT));
    let mut best = None;
    let mut best_cost = f64::INFINITY;
    while let Some((k, aim)) = heap.pop() {
        let dir = k & 3;
        let at = k >> 2;
        let (i, j) = (at % w, at / w);
        let c = cost[k];
        // A cheaper way here was found after this one was queued.
        if aim > c + guess(i, j, dir) {
            continue;
        }
        if c + guess(i, j, dir) >= best_cost {
            break;
        }
        if i == ti && j == tj && dir != LEFT {
            // It leaves `to` heading right, so arriving any other way is a turn.
            let total = c + if dir == RIGHT { 0.0 } else { BEND };
            if total < best_cost {
                (best, best_cost) = (Some(k), total);
            }
            continue;
        }
        for d in 0..4 {
            if d == (dir + 2) % 4 || !open(i, j, d) {
                continue;
            }
            let ni = (i as isize + STEPS[d].0) as usize;
            let nj = (j as isize + STEPS[d].1) as usize;
            let step = (xs[ni] - xs[i]).abs() + (ys[nj] - ys[j]).abs();
            let on = &mut shared[key(i, j, d)];
            if on.is_nan() {
                *on = if d == RIGHT || d == LEFT {
                    taken.overlap(true, ys[j], xs[i], xs[ni])
                } else {
                    taken.overlap(false, xs[i], ys[j], ys[nj])
                };
            }
            let nc = c + step + SHARE * *on + if d == dir { 0.0 } else { BEND };
            let nk = key(ni, nj, d);
            if nc < cost[nk] {
                cost[nk] = nc;
                back[nk] = k;
                heap.push(nk, nc + guess(ni, nj, d));
            }
        }
    }
    let best = best?;

    // Walk back, keeping the ends and the corners: where the way in and
    // the way out differ.
    let mut points = Vec::new();
    let mut out = None;
    let mut k = best;
    loop {
        let at = k >> 2;
        let prev = back[k];
        if out.is_none() || prev == usize::MAX || Some(k & 3) != out {
            points.push(Point {
                x: xs[at % w],
                y: ys[at / w],
            });
        }
        out = Some(k & 3);
        if prev == usize::MAX {
            break;
        }
        k = prev;
    }
    points.reverse();
    Some(points)
}

/// A line from the right side of `source` to the left side of `target`
/// that turns at right angles and goes around `cards`, as ELK would draw
/// it. None if it finds no way.
pub fn route_line(source: Rect, target: Rect, cards: &[Rect], taken: &Taken) -> Option<Vec<Point>> {
    let start = Point {
        x: source.right(),
        y: source.y + source.height / 2.0,
    };
    let end = Point {
        x: target.x,
        y: target.y + target.height / 2.0,
    };
    let from = Point {
        x: start.x + STUB,
        y: start.y,
    };
    let to = Point {
        x: end.x - STUB,
        y: end.y,
    };
    // A card too close to either end would trap it, so it's left out.
    let others: Vec<Rect> = cards
        .iter()
        .map(|c| c.grow(GAP))
        .filter(|b| !b.contains(from) && !b.contains(to))
        .collect();
    // Its own two cards count too, so a line that loops back goes around
    // them. Its ends start inside their margins, which is fine.
    let mut blocks = vec![source.grow(GAP), target.grow(GAP)];
    blocks.extend(others.iter().copied());

    let nearby = Rect {
        x: from.x.min(to.x),
        y: from.y.min(to.y),
        width: (to.x - from.x).abs(),
        height: (to.y - from.y).abs(),
    }
    .grow(REACH);
    let path = search(from, to, &blocks, nearby, taken).or_else(|| {
        let all = blocks.iter().chain([&nearby]);
        let x = all.clone().map(|b| b.x).fold(f64::INFINITY, f64::min);
        let y = all.clone().map(|b| b.y).fold(f64::INFINITY, f64::min);
        let everywhere = Rect {
            x,
            y,
            width: all
                .clone()
                .map(Rect::right)
                .fold(f64::NEG_INFINITY, f64::max)
                - x,
            height: all.map(Rect::bottom).fold(f64::NEG_INFINITY, f64::max) - y,
        };
        search(from, to, &blocks, everywhere.grow(GAP), taken)
    })?;
    // Drop points in the middle of a straight stretch.
    let mut all = vec![start];
    all.extend(path);
    all.push(end);
    let last = all.len() - 1;
    let points = (0..all.len())
        .filter(|&i| {
            if i == 0 || i == last {
                return true;
            }
            let (a, p, b) = (all[i - 1], all[i], all[i + 1]);
            !((a.x == p.x && p.x == b.x) || (a.y == p.y && p.y == b.y))
        })
        .map(|i| all[i])
        .collect();
    // Sliding a stretch must not take it through its own cards either.
    let mut keep_off = others;
    keep_off.extend([source, target]);
    Some(centred(points, &keep_off, taken))
}

/// Slides each upright stretch to the middle of the gap it runs through,
/// as ELK does, so it doesn't hug one side. The search finds the fewest
/// turns, but any place along the gap is as short as another.
fn centred(mut points: Vec<Point>, blocks: &[Rect], taken: &Taken) -> Vec<Point> {
    let last = points.len() - 1;
    for i in 1..last.saturating_sub(1) {
        let (a, b, c, d) = (points[i - 1], points[i], points[i + 1], points[i + 2]);
        if b.x != c.x || a.y != b.y || c.y != d.y {
            continue;
        }
        // It may slide as far as the stretches either side reach, keeping
        // clear of the stubs out of each card.
        let mut lo = a.x.min(d.x);
        let mut hi = a.x.max(d.x);
        if i - 1 == 0 {
            lo = lo.max(a.x + STUB);
        }
        if i + 2 == last {
            hi = hi.min(d.x - STUB);
        }
        if b.x < lo || b.x > hi {
            continue;
        }
        let (top, bottom) = (b.y.min(c.y), b.y.max(c.y));
        let (mut left, mut right) = (lo, hi);
        for k in blocks {
            if k.y >= bottom || k.bottom() <= top {
                continue;
            }
            if k.right() <= b.x {
                left = left.max(k.right());
            } else if k.x >= b.x {
                right = right.min(k.x);
            }
        }
        // The middle, or the nearest free place beside it.
        let middle = (left + right) / 2.0;
        let x = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0]
            .map(|n| middle + n * SPREAD)
            .into_iter()
            .filter(|&x| x >= left && x <= right)
            .find(|&x| taken.overlap(false, x, top, bottom) == 0.0)
            .unwrap_or(middle);
        let mut moved = points.clone();
        moved[i].x = x;
        moved[i + 1].x = x;
        if !blocks.iter().any(|k| crosses(&moved[i - 1..i + 3], k)) {
            points = moved;
        }
    }
    points
}

/// Whether any stretch of `points` runs through the inside of `r`.
pub fn crosses(points: &[Point], r: &Rect) -> bool {
    points.windows(2).any(|pair| {
        let (a, b) = (pair[0], pair[1]);
        // Clip the stretch to the card's inside (Liang–Barsky).
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let sides = [
            (-dx, a.x - r.x),
            (dx, r.right() - a.x),
            (-dy, a.y - r.y),
            (dy, r.bottom() - a.y),
        ];
        let mut inside = true;
        for (p, q) in sides {
            if p == 0.0 {
                if q <= 0.0 {
                    inside = false;
                }
            } else {
                let t = q / p;
                if p < 0.0 {
                    t0 = t0.max(t);
                } else {
                    t1 = t1.min(t);
                }
            }
        }
        inside && t1 - t0 > 1e-6
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(x: f64, y: f64) -> Rect {
        Rect {
            x,
            y,
            width: 240.0,
            height: 84.0,
        }
    }

    fn square(points: &[Point]) -> bool {
        points
            .windows(2)
            .all(|p| p[0].x == p[1].x || p[0].y == p[1].y)
    }

    fn route(source: Rect, target: Rect, cards: &[Rect], taken: &Taken) -> Vec<Point> {
        route_line(source, target, cards, taken).expect("a way")
    }

    #[test]
    fn runs_straight_between_cards_side_by_side() {
        let points = route(card(0.0, 0.0), card(400.0, 0.0), &[], &Taken::default());
        assert_eq!(
            points,
            [Point { x: 240.0, y: 42.0 }, Point { x: 400.0, y: 42.0 }]
        );
    }

    #[test]
    fn goes_from_the_right_side_of_one_card_to_the_left_side_of_the_other() {
        let points = route(card(0.0, 0.0), card(500.0, 300.0), &[], &Taken::default());
        assert_eq!(points[0], Point { x: 240.0, y: 42.0 });
        assert_eq!(points[points.len() - 1], Point { x: 500.0, y: 342.0 });
        assert!(square(&points), "{points:?}");
    }

    #[test]
    fn goes_around_a_card_in_the_way() {
        let blocker = card(400.0, 0.0);
        let points = route(
            card(0.0, 0.0),
            card(800.0, 0.0),
            &[blocker],
            &Taken::default(),
        );
        assert!(points.len() > 2);
        assert!(square(&points), "{points:?}");
        assert!(!crosses(&points, &blocker), "{points:?}");
    }

    #[test]
    fn goes_around_its_own_cards_when_the_target_is_behind_the_source() {
        let (source, target) = (card(600.0, 0.0), card(0.0, 200.0));
        let points = route(source, target, &[], &Taken::default());
        assert!(square(&points), "{points:?}");
        let inside = |r: Rect| Rect {
            x: r.x + 1.0,
            y: r.y + 1.0,
            width: r.width - 2.0,
            height: r.height - 2.0,
        };
        assert!(!crosses(&points, &inside(source)), "{points:?}");
        assert!(!crosses(&points, &inside(target)), "{points:?}");
    }

    #[test]
    fn keeps_out_of_a_block_that_sticks_out_past_the_window() {
        // Its top edge is the shortest way past, but the block covers it.
        let block = Rect {
            x: 100.0,
            y: -50.0,
            width: 100.0,
            height: 145.0,
        };
        let window = Rect {
            x: 0.0,
            y: 0.0,
            width: 300.0,
            height: 100.0,
        };
        let (from, to) = (Point { x: 0.0, y: 20.0 }, Point { x: 300.0, y: 20.0 });
        let points = search(from, to, &[block], window, &Taken::default()).expect("a way");
        assert!(!crosses(&points, &block), "{points:?}");
    }

    #[test]
    fn lines_beside_others_keep_out_of_their_own_cards() {
        // Regression: sliding a stretch to the middle of its gap took
        // the fourth line through its source.
        let (source, target) = (card(3920.0, 728.0), card(3520.0, 761.0));
        let mut taken = Taken::default();
        for _ in 0..6 {
            let points = route(source, target, &[], &taken);
            assert!(
                !crosses(&points, &source) && !crosses(&points, &target),
                "{points:?}"
            );
            taken.add(&points);
        }
    }

    #[test]
    fn keeps_off_lines_already_drawn() {
        let mut taken = Taken::default();
        let (a, b, between) = (card(0.0, 0.0), card(800.0, 400.0), [card(400.0, 200.0)]);
        let first = route_line(a, b, &between, &taken).expect("a way");
        taken.add(&first);
        let second = route_line(a, b, &between, &taken).expect("a way");
        assert_ne!(first, second);
    }
}
