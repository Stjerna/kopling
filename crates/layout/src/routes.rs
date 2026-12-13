//! Lines along the room the layout left for them, as ELK draws them. A
//! line runs level out of its card, through the point the layout kept for
//! it in each column it passes, and into its target. It only turns in the
//! gaps between columns, where each line that turns gets its own lane,
//! ordered so few lines cross. Lines into the same point share a lane,
//! and so do lines out of the same point.
//!
//! A line that points back leaves its source to the right too, turns
//! back through the room kept for it, and comes into its target from the
//! left. Only a line the layout kept no room for goes to the search in
//! [`lines`](crate::lines).

use std::collections::HashMap;

use crate::layered::Laid;
use crate::lines::{self, Point, Rect, Taken};
use crate::{Line, cycles};

/// Room between lines side by side in a gap.
const LANE: f64 = 10.0;
/// Room kept between the lanes and the cards either side of a gap.
const MARGIN: f64 = 12.0;

/// One box's layout, placed on the canvas.
pub(crate) struct Level {
    pub laid: Laid,
    /// The top left of what the box holds, from the top left of the canvas.
    pub origin: (f64, f64),
}

/// The boxes, and where everything went.
pub(crate) struct Nest<'a> {
    pub parent: &'a [usize],
    /// Each node's place among its box's children.
    pub slot: &'a [usize],
    pub root: usize,
    pub rects: &'a [Rect],
    pub card: &'a [bool],
    /// Each box's layout, by node; the canvas is `root`.
    pub levels: &'a [Option<Level>],
}

impl Nest<'_> {
    fn level(&self, b: usize) -> &Level {
        self.levels[b].as_ref().expect("a box")
    }

    fn depth(&self, mut n: usize) -> usize {
        let mut d = 0;
        while n != self.root {
            n = self.parent[n];
            d += 1;
        }
        d
    }

    /// A gap's left and right.
    fn gap(&self, (b, g, i): Gap) -> (f64, f64) {
        let level = self.level(b);
        let group = &level.laid.groups[g];
        let left = if i == 0 {
            group.left
        } else {
            group.columns[i - 1].1
        };
        let right = if i == group.columns.len() {
            group.right
        } else {
            group.columns[i].0
        };
        (level.origin.0 + left, level.origin.0 + right)
    }

    /// The middle of column `c` of group `g` in box `b`.
    fn column(&self, b: usize, g: usize, c: usize) -> f64 {
        let level = self.level(b);
        let (left, right) = level.laid.groups[g].columns[c];
        level.origin.0 + (left + right) / 2.0
    }
}

/// A gap beside a column: the box, the group in it, and the column right
/// of the gap. The last one is right of the last column.
type Gap = (usize, usize, usize);

/// What a level stretch of line runs through, so lines through the same
/// one can share a lane.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Anchor {
    Card(usize),
    /// A point on a link between two nodes in a box: the box, the two
    /// nodes, the link's key, and which point.
    Link(usize, usize, usize, usize, usize),
    /// A point on a link that points back.
    Back(usize, usize, usize, usize, usize),
    /// A point on the way out of a box's right side, or in its left: the
    /// box, the node, the key, and which point.
    East(usize, usize, usize, usize),
    West(usize, usize, usize, usize),
}

/// A level stretch of a line, and the gap it turns in to get there.
struct Run {
    y: f64,
    /// Somewhere along it, to tell which side of a gap it's on.
    x: f64,
    gap: Option<Gap>,
    anchor: Anchor,
}

/// The level stretches of a line from `s` to `t`, or none if the layout
/// kept no room for it.
fn runs(nest: &Nest, s: usize, t: usize) -> Option<Vec<Run>> {
    let centre = |n: usize| nest.rects[n].y + nest.rects[n].height / 2.0;
    let middle = |n: usize| nest.rects[n].x + nest.rects[n].width / 2.0;
    // The two nodes, side by side in one box, that hold `s` and `t`.
    let (mut a, mut b) = (s, t);
    while nest.depth(a) > nest.depth(b) {
        a = nest.parent[a];
    }
    while nest.depth(b) > nest.depth(a) {
        b = nest.parent[b];
    }
    if a == b {
        return None;
    }
    while nest.parent[a] != nest.parent[b] {
        (a, b) = (nest.parent[a], nest.parent[b]);
    }
    let shared = nest.parent[a];
    let level = nest.level(shared);
    let (sa, sb) = (nest.slot[a], nest.slot[b]);
    let (ca, cb) = (level.laid.layer[sa], level.laid.layer[sb]);
    // Linked, so in one group.
    let g = level.laid.group[sa];

    let mut out = vec![Run {
        y: centre(s),
        x: middle(s),
        gap: None,
        anchor: Anchor::Card(s),
    }];
    // Out of each box around `s`, through its right side.
    let mut n = s;
    while n != a {
        let b = nest.parent[n];
        let level = nest.level(b);
        let c = level.laid.layer[nest.slot[n]];
        let g = level.laid.group[nest.slot[n]];
        // Lines out of one card share their way out.
        for (k, &y) in level.laid.east.get(&(nest.slot[n], s))?.iter().enumerate() {
            let anchor = Anchor::East(b, nest.slot[n], s, k);
            let x = nest.column(b, g, c + 1 + k);
            out.push(Run {
                y: level.origin.1 + y,
                x,
                gap: Some((b, g, c + 1 + k)),
                anchor,
            });
        }
        n = b;
    }
    // Across the box that holds both: right through the columns between,
    // or out to the right and back through the columns from `a`'s to `b`'s.
    // Lines into one card share their way there.
    if let Some(between) = level.laid.links.get(&(sa, sb, t)) {
        for (k, &y) in between.iter().enumerate() {
            let anchor = Anchor::Link(shared, sa, sb, t, k);
            let x = nest.column(shared, g, ca + 1 + k);
            out.push(Run {
                y: level.origin.1 + y,
                x,
                gap: Some((shared, g, ca + 1 + k)),
                anchor,
            });
        }
    } else {
        // The first point is beside `a`, in its column, and the line
        // turns back to it right of that column.
        for (k, &y) in level.laid.back.get(&(sa, sb, t))?.iter().enumerate() {
            let anchor = Anchor::Back(shared, sa, sb, t, k);
            let gap = if k == 0 { ca + 1 } else { ca + 1 - k };
            let x = nest.column(shared, g, ca - k);
            out.push(Run {
                y: level.origin.1 + y,
                x,
                gap: Some((shared, g, gap)),
                anchor,
            });
        }
    }
    let mut gap = (shared, g, cb);
    // Into each box around `t`, through its left side.
    let mut path = vec![t];
    let mut at = t;
    while at != b {
        at = nest.parent[at];
        path.push(at);
    }
    path.reverse();
    for pair in path.windows(2) {
        let (n, child) = (pair[0], pair[1]);
        let level = nest.level(n);
        let g = level.laid.group[nest.slot[child]];
        for (k, &y) in level
            .laid
            .west
            .get(&(nest.slot[child], t))?
            .iter()
            .enumerate()
        {
            let anchor = Anchor::West(n, nest.slot[child], t, k);
            out.push(Run {
                y: level.origin.1 + y,
                x: nest.column(n, g, k),
                gap: Some(gap),
                anchor,
            });
            gap = (n, g, k + 1);
        }
    }
    out.push(Run {
        y: centre(t),
        x: middle(t),
        gap: Some(gap),
        anchor: Anchor::Card(t),
    });
    Some(out)
}

/// Where a line turns in a gap: from the height it comes in at to the
/// height it leaves at, and which side of the gap each is on.
struct Turn {
    line: usize,
    /// Which of the line's runs it leads to.
    run: usize,
    from: (f64, bool),
    to: (f64, bool),
    into: Anchor,
    out_of: Anchor,
}

/// Turns that share a lane.
#[derive(Default)]
struct Lane {
    turns: Vec<usize>,
    top: f64,
    bottom: f64,
    /// Heights where lines join it from the left, and from the right.
    lefts: Vec<f64>,
    rights: Vec<f64>,
}

/// The x of each turn in one gap.
fn lanes(turns: &[Turn], ids: &[usize], (left, right): (f64, f64)) -> Vec<(usize, f64)> {
    // Turns into the same point share a lane, and so do turns out of
    // the same point that share with nothing else.
    let mut group: Vec<usize> = (0..ids.len()).collect();
    let mut by_target: HashMap<Anchor, usize> = HashMap::new();
    for (i, &id) in ids.iter().enumerate() {
        group[i] = *by_target.entry(turns[id].into).or_insert(i);
    }
    let mut size = vec![0; ids.len()];
    for &g in &group {
        size[g] += 1;
    }
    let mut by_source: HashMap<Anchor, usize> = HashMap::new();
    for i in 0..ids.len() {
        if size[group[i]] == 1 {
            group[i] = *by_source.entry(turns[ids[i]].out_of).or_insert(i);
        }
    }
    let mut lanes: Vec<Lane> = Vec::new();
    let mut lane_of: HashMap<usize, usize> = HashMap::new();
    for (i, &id) in ids.iter().enumerate() {
        let l = *lane_of.entry(group[i]).or_insert_with(|| {
            lanes.push(Lane {
                top: f64::INFINITY,
                bottom: f64::NEG_INFINITY,
                ..Lane::default()
            });
            lanes.len() - 1
        });
        let (turn, lane) = (&turns[id], &mut lanes[l]);
        lane.turns.push(id);
        for (y, left) in [turn.from, turn.to] {
            lane.top = lane.top.min(y);
            lane.bottom = lane.bottom.max(y);
            if left {
                lane.lefts.push(y)
            } else {
                lane.rights.push(y)
            }
        }
    }

    // Two lanes that overlap can't share an x. One left of the other
    // crosses the lines that join the right one from the left, and the
    // lines that join the left one from the right.
    let inside = |y: f64, l: &Lane| y > l.top + 0.5 && y < l.bottom - 0.5;
    let crossings = |a: &Lane, b: &Lane| {
        (b.lefts.iter().filter(|&&y| inside(y, a)).count()
            + a.rights.iter().filter(|&&y| inside(y, b)).count()) as f64
    };
    let mut order: Vec<(usize, usize, f64)> = Vec::new();
    for i in 0..lanes.len() {
        for j in i + 1..lanes.len() {
            let (a, b) = (&lanes[i], &lanes[j]);
            if a.top >= b.bottom + LANE / 2.0 || b.top >= a.bottom + LANE / 2.0 {
                continue;
            }
            let (ab, ba) = (crossings(a, b), crossings(b, a));
            // Even ties need an order; tiny weights let real ones win.
            if ab <= ba {
                order.push((i, j, ba - ab + 0.001));
            } else {
                order.push((j, i, ab - ba));
            }
        }
    }
    let dag = cycles::acyclic(lanes.len(), &order);
    // Each lane as far left as the lanes before it allow.
    let mut column = vec![0usize; lanes.len()];
    let mut waiting = vec![0usize; lanes.len()];
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); lanes.len()];
    for &(u, v, _) in &dag {
        after[u].push(v);
        waiting[v] += 1;
    }
    let mut ready: Vec<usize> = (0..lanes.len()).filter(|&v| waiting[v] == 0).collect();
    while let Some(u) = ready.pop() {
        for &v in &after[u] {
            column[v] = column[v].max(column[u] + 1);
            waiting[v] -= 1;
            if waiting[v] == 0 {
                ready.push(v);
            }
        }
    }
    let count = column.iter().max().map_or(0, |m| m + 1);
    let room = (right - left - 2.0 * MARGIN).max(0.0);
    let step = if count > 1 {
        LANE.min(room / (count - 1) as f64)
    } else {
        0.0
    };
    let middle = (left + right) / 2.0;
    let mut out = Vec::new();
    for (l, lane) in lanes.iter().enumerate() {
        let x = middle + (column[l] as f64 - (count as f64 - 1.0) / 2.0) * step;
        out.extend(lane.turns.iter().map(|&id| (id, x)));
    }
    out
}

/// A line for each link that isn't hidden, in the links' order: `edges`
/// as (id, source, target, hidden).
pub(crate) fn draw(nest: &Nest, edges: &[(&str, usize, usize, bool)]) -> Vec<Line> {
    let shown: Vec<&(&str, usize, usize, bool)> = edges.iter().filter(|e| !e.3).collect();
    let all_runs: Vec<Option<Vec<Run>>> = shown
        .iter()
        .map(|&&(_, s, t, _)| runs(nest, s, t))
        .collect();

    // Every turn, by the gap it's in.
    let mut turns: Vec<Turn> = Vec::new();
    let mut by_gap: HashMap<Gap, Vec<usize>> = HashMap::new();
    for (line, runs) in all_runs.iter().enumerate() {
        for (i, pair) in runs
            .iter()
            .flatten()
            .collect::<Vec<_>>()
            .windows(2)
            .enumerate()
        {
            let (before, run) = (pair[0], pair[1]);
            let gap = run.gap.expect("a gap");
            // A line that turns back needs a lane even when level.
            let (left, _) = nest.gap(gap);
            let (from_left, to_left) = (before.x < left, run.x < left);
            if (before.y - run.y).abs() < 0.5 && from_left != to_left {
                continue;
            }
            by_gap.entry(gap).or_default().push(turns.len());
            turns.push(Turn {
                line,
                run: i + 1,
                from: (before.y, from_left),
                to: (run.y, to_left),
                into: run.anchor,
                out_of: before.anchor,
            });
        }
    }
    let mut x_of: HashMap<(usize, usize), f64> = HashMap::new();
    for (&gap, ids) in &by_gap {
        for (id, x) in lanes(&turns, ids, nest.gap(gap)) {
            x_of.insert((turns[id].line, turns[id].run), x);
        }
    }

    let mut lines: Vec<Option<Line>> = Vec::with_capacity(shown.len());
    let mut taken = Taken::default();
    for (line, (&&(id, s, t, _), runs)) in shown.iter().zip(&all_runs).enumerate() {
        let Some(runs) = runs else {
            lines.push(None);
            continue;
        };
        let (from, to) = (nest.rects[s], nest.rects[t]);
        let mut points = vec![Point {
            x: from.x + from.width,
            y: runs[0].y,
        }];
        for (i, pair) in runs.windows(2).enumerate() {
            if let Some(&x) = x_of.get(&(line, i + 1)) {
                points.push(Point { x, y: pair[0].y });
                points.push(Point { x, y: pair[1].y });
            }
        }
        points.push(Point {
            x: to.x,
            y: runs[runs.len() - 1].y,
        });
        taken.add(&points);
        lines.push(Some(Line {
            id: id.to_string(),
            points,
        }));
    }

    // Lines that point back go around the cards, keeping off the rest.
    let chain = |mut n: usize| {
        let mut ids = Vec::new();
        while n != nest.root {
            ids.push(n);
            n = nest.parent[n];
        }
        ids
    };
    for (i, &&(id, s, t, _)) in shown.iter().enumerate() {
        if lines[i].is_some() {
            continue;
        }
        let ends: Vec<usize> = chain(s).into_iter().chain(chain(t)).collect();
        let around: Vec<Rect> = (0..nest.root)
            .filter(|n| nest.card[*n] && !ends.contains(n))
            .map(|n| nest.rects[n])
            .collect();
        if let Some(points) = lines::route_line(nest.rects[s], nest.rects[t], &around, &taken) {
            taken.add(&points);
            lines[i] = Some(Line {
                id: id.to_string(),
                points,
            });
        }
    }
    lines.into_iter().flatten().collect()
}
