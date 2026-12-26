//! Step 4: move the nodes in each column up or down, keeping their order,
//! so links run as straight as they can.
//!
//! This is Brandes and Köpf's method, as dagre and ELK use it. Each node
//! lines up with the middle one of the nodes it links to in the column
//! before, so a card with one parent sits level with it. Nodes lined up
//! form a block, which moves as one, and the blocks pack as tight as their
//! gaps allow. It runs four ways: lining up with the column before or the
//! one after, from the top or from the bottom. Each node then goes
//! halfway between the middle two of its four places, which puts a parent
//! in the middle of its children. A node lined up the same in all four, as
//! in a chain, stays lined up.
//!
//! Long links held straight across many columns push the rest apart. When
//! that takes much more room, they may bend: see [`WIDER`].
//!
//! Links line up by where they join a node: a box's lines go in and out
//! of it at the cards inside, not at its middle.

/// What step 4 needs to know about each node.
pub(crate) struct Item {
    pub height: f64,
    /// A point on a long link, not a card.
    pub dummy: bool,
}

/// A link between a node and one in the next column.
#[derive(Clone, Copy)]
pub(crate) struct Edge {
    pub from: usize,
    pub to: usize,
    pub weight: f64,
    /// Where it joins each end, from that node's top.
    pub at: (f64, f64),
}

impl Edge {
    /// Joining each end in the middle.
    pub fn middle(from: usize, to: usize, weight: f64, items: &[Item]) -> Edge {
        let at = (items[from].height / 2.0, items[to].height / 2.0);
        Edge {
            from,
            to,
            weight,
            at,
        }
    }
}

/// A link seen from one end: the node at the other end, which link, and
/// how far down this node's top sits from the other's when it's level.
type Side = (usize, usize, f64);

/// The top of each node. `columns` list their nodes top to bottom.
pub(crate) fn place(
    columns: &[Vec<usize>],
    items: &[Item],
    edges: &[Edge],
    node_gap: f64,
) -> Vec<f64> {
    let n = items.len();
    if n == 0 {
        return Vec::new();
    }
    let gap = |a: usize, b: usize| {
        if items[a].dummy || items[b].dummy {
            node_gap.min(EDGE_GAP)
        } else {
            node_gap
        }
    };
    // From the straightest long links to those that only cards line up by.
    // The last takes the least room.
    let crossing = conflicts(columns, items, edges);
    let give_way = |long: fn(bool, bool) -> bool| -> Vec<bool> {
        let ends = edges
            .iter()
            .map(|e| (items[e.from].dummy, items[e.to].dummy));
        let given = crossing.iter().zip(ends);
        given.map(|(&c, (u, v))| c || long(u, v)).collect()
    };
    let mut tries = [
        give_way(|_, _| false),
        give_way(|u, v| u != v),
        give_way(|u, v| u || v),
    ]
    .map(|bent| four_ways(columns, items, edges, &bent, &gap));
    let least = tries[2].1;
    let first = tries.iter().position(|t| t.1 <= least * WIDER).unwrap_or(2);
    let mut top = std::mem::take(&mut tries[first].0);
    straighten(columns, items, edges, &gap, &mut top);
    top
}

/// How much more room a column may take to keep long links straight.
const WIDER: f64 = 1.2;

/// The top of each node, lined up the four ways, without the links that
/// are `bent`. And the height it all takes.
fn four_ways(
    columns: &[Vec<usize>],
    items: &[Item],
    edges: &[Edge],
    bent: &[bool],
    gap: &dyn Fn(usize, usize) -> f64,
) -> (Vec<f64>, f64) {
    let n = items.len();
    // The four ways. From the bottom is from the top with all of it
    // upside down.
    let mut ways: Vec<Vec<f64>> = Vec::with_capacity(4);
    for flip in [false, true] {
        let columns: Vec<Vec<usize>> = columns
            .iter()
            .map(|c| match flip {
                false => c.clone(),
                true => c.iter().rev().copied().collect(),
            })
            .collect();
        let mut left: Vec<Vec<Side>> = vec![Vec::new(); n];
        let mut right: Vec<Vec<Side>> = vec![Vec::new(); n];
        for (i, e) in edges.iter().enumerate() {
            let (u, v) = (e.from, e.to);
            let by = match flip {
                false => e.at.0 - e.at.1,
                true => (items[u].height - e.at.0) - (items[v].height - e.at.1),
            };
            left[v].push((u, i, by));
            right[u].push((v, i, -by));
        }
        for (sides, forward) in [(&left, true), (&right, false)] {
            let blocks = align(&columns, sides, forward, bent);
            let mut top = pack(&columns, items, &blocks, gap);
            if flip {
                for (v, y) in top.iter_mut().enumerate() {
                    *y = -(*y + items[v].height);
                }
            }
            ways.push(top);
        }
    }

    // Lined up with the shortest of the four: those from the top along
    // its top, those from the bottom along its bottom.
    let placed: Vec<usize> = columns.iter().flatten().copied().collect();
    let span = |top: &[f64]| {
        placed
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(top[v]), hi.max(top[v] + items[v].height))
            })
    };
    let spans: Vec<(f64, f64)> = ways.iter().map(|w| span(w)).collect();
    let short = spans
        .iter()
        .copied()
        .min_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        .expect("four ways");
    for (i, (way, own)) in ways.iter_mut().zip(&spans).enumerate() {
        let by = if i < 2 {
            short.0 - own.0
        } else {
            short.1 - own.1
        };
        way.iter_mut().for_each(|y| *y += by);
    }
    let top: Vec<f64> = (0..n)
        .map(|v| {
            let mut ys = [ways[0][v], ways[1][v], ways[2][v], ways[3][v]];
            ys.sort_by(f64::total_cmp);
            (ys[1] + ys[2]) / 2.0
        })
        .collect();
    let (lo, hi) = span(&top);
    (top, hi - lo)
}

/// The links that give way: those that cross a stretch of a long link,
/// between two of its points. Long links run straightest.
fn conflicts(columns: &[Vec<usize>], items: &[Item], edges: &[Edge]) -> Vec<bool> {
    let mut at = vec![(0, 0); items.len()];
    for (c, column) in columns.iter().enumerate() {
        for (i, &v) in column.iter().enumerate() {
            at[v] = (c, i);
        }
    }
    // By column: the stretches of long links, and the other links.
    let mut long: Vec<Vec<(usize, usize)>> = vec![Vec::new(); columns.len()];
    for e in edges {
        if items[e.from].dummy && items[e.to].dummy {
            long[at[e.from].0].push((at[e.from].1, at[e.to].1));
        }
    }
    edges
        .iter()
        .map(|e| {
            let (u, v) = (at[e.from].1, at[e.to].1);
            !(items[e.from].dummy && items[e.to].dummy)
                && long[at[e.from].0]
                    .iter()
                    .any(|&(a, b)| (a < u && b > v) || (a > u && b < v))
        })
        .collect()
}

/// The nodes lined up with each other.
struct Blocks {
    /// Each node's block, by the first node in it.
    root: Vec<usize>,
    /// How far down each node's top sits from its block's.
    shift: Vec<f64>,
}

/// Lines each node up with the middle one of its `sides`: the nodes it
/// links to in the column before it, or after it when not `forward`. With
/// two in the middle, the upper one if it's free, else the lower. Links
/// lined up never cross.
fn align(columns: &[Vec<usize>], sides: &[Vec<Side>], forward: bool, bent: &[bool]) -> Blocks {
    let n = sides.len();
    let mut pos = vec![0; n];
    for column in columns {
        for (i, &v) in column.iter().enumerate() {
            pos[v] = i;
        }
    }
    let mut blocks = Blocks {
        root: (0..n).collect(),
        shift: vec![0.0; n],
    };
    for c in 0..columns.len() {
        let column = &columns[if forward { c } else { columns.len() - 1 - c }];
        // The first place in the column before that is still free.
        let mut free = 0;
        for &v in column {
            let mut near = sides[v].clone();
            near.sort_by(|a, b| pos[a.0].cmp(&pos[b.0]).then(b.2.total_cmp(&a.2)));
            if near.is_empty() {
                continue;
            }
            for &(u, edge, by) in &near[(near.len() - 1) / 2..=near.len() / 2] {
                if !bent[edge] && pos[u] >= free {
                    blocks.root[v] = blocks.root[u];
                    blocks.shift[v] = blocks.shift[u] + by;
                    free = pos[u] + 1;
                    break;
                }
            }
        }
    }
    blocks
}

/// The top of each node, with each block as high as the ones above it
/// allow, and then as low as the ones below it do, so blocks that depend
/// on each other stay close.
fn pack(
    columns: &[Vec<usize>],
    items: &[Item],
    blocks: &Blocks,
    gap: &dyn Fn(usize, usize) -> f64,
) -> Vec<f64> {
    let n = items.len();
    let (root, shift) = (&blocks.root, &blocks.shift);
    // Which blocks sit right below each block, and how far at least.
    let mut below: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut waiting = vec![0; n];
    for pair in columns.iter().flat_map(|c| c.windows(2)) {
        let (a, b) = (pair[0], pair[1]);
        let least = shift[a] + items[a].height + gap(a, b) - shift[b];
        below[root[a]].push((root[b], least));
        waiting[root[b]] += 1;
    }
    let mut order: Vec<usize> = (0..n)
        .filter(|&b| root[b] == b && waiting[b] == 0)
        .collect();
    let mut y = vec![0.0f64; n];
    let mut next = 0;
    while next < order.len() {
        let a = order[next];
        next += 1;
        for &(b, least) in &below[a] {
            y[b] = y[b].max(y[a] + least);
            waiting[b] -= 1;
            if waiting[b] == 0 {
                order.push(b);
            }
        }
    }
    for &a in order.iter().rev() {
        let room = below[a]
            .iter()
            .map(|&(b, least)| y[b] - least)
            .fold(f64::INFINITY, f64::min);
        if room.is_finite() {
            y[a] = y[a].max(room);
        }
    }
    (0..n).map(|v| y[root[v]] + shift[v]).collect()
}

/// Links whose ends are nearly level, made level where the column has
/// room, so lines don't take small steps. Points on long links go first,
/// as ELK keeps those straightest.
fn straighten(
    columns: &[Vec<usize>],
    items: &[Item],
    edges: &[Edge],
    gap: &dyn Fn(usize, usize) -> f64,
    top: &mut [f64],
) {
    let mut above = vec![None; items.len()];
    let mut below = vec![None; items.len()];
    for column in columns {
        for pair in column.windows(2) {
            below[pair[0]] = Some(pair[1]);
            above[pair[1]] = Some(pair[0]);
        }
    }
    let mut edges = edges.to_vec();
    edges.sort_by_key(|e| {
        let (u, v) = (e.from, e.to);
        !(items[u].dummy && items[v].dummy) as u8 + !(items[u].dummy || items[v].dummy) as u8
    });
    for _ in 0..STRAIGHTEN {
        let mut moved = false;
        // A node with a level link stays: moving it would bend that one.
        let mut level = vec![false; items.len()];
        for e in &edges {
            if ((top[e.from] + e.at.0) - (top[e.to] + e.at.1)).abs() < 0.01 {
                (level[e.from], level[e.to]) = (true, true);
            }
        }
        for e in &edges {
            let (u, v) = (e.from, e.to);
            let diff = (top[u] + e.at.0) - (top[v] + e.at.1);
            if diff.abs() < 0.01 || diff.abs() > SNAP {
                continue;
            }
            // Move whichever fits, a point before a card.
            let mut tries = [(v, diff), (u, -diff)];
            if items[u].dummy && !items[v].dummy {
                tries.swap(0, 1);
            }
            for (w, by) in tries {
                if level[w] {
                    continue;
                }
                let to = top[w] + by;
                let room_above =
                    above[w].is_none_or(|a| to >= top[a] + items[a].height + gap(a, w) - 0.01);
                let room_below =
                    below[w].is_none_or(|b| to + items[w].height + gap(w, b) <= top[b] + 0.01);
                if room_above && room_below {
                    top[w] = to;
                    (level[u], level[v]) = (true, true);
                    moved = true;
                    break;
                }
            }
        }
        if !moved {
            break;
        }
    }
}

/// Steps further apart than this are left: they're turns, not wobbles.
const SNAP: f64 = 24.0;

/// Passes of straightening at most.
const STRAIGHTEN: usize = 4;

/// Room around a point on a long link.
const EDGE_GAP: f64 = 12.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn card(height: f64) -> Item {
        Item {
            height,
            dummy: false,
        }
    }

    fn run(columns: &[Vec<usize>], items: &[Item], links: &[(usize, usize)]) -> Vec<f64> {
        let edges: Vec<Edge> = links
            .iter()
            .map(|&(u, v)| Edge::middle(u, v, 1.0, items))
            .collect();
        let top = place(columns, items, &edges, 32.0);
        for pair in columns.iter().flat_map(|c| c.windows(2)) {
            let (a, b) = (pair[0], pair[1]);
            assert!(top[b] - top[a] - items[a].height >= 11.99, "{a} on {b}");
        }
        (0..items.len())
            .map(|v| top[v] + items[v].height / 2.0)
            .collect()
    }

    #[test]
    fn a_link_between_two_cards_runs_straight() {
        let mid = run(&[vec![0], vec![1]], &[card(80.0), card(40.0)], &[(0, 1)]);
        assert_eq!(mid[0], mid[1]);
    }

    #[test]
    fn a_chain_runs_straight_beside_a_busy_one() {
        // 0 → 1 → 2 → 3, and 4 → 5, 6, 7 in the same columns.
        let items: Vec<Item> = (0..8).map(|i| card(40.0 + 20.0 * (i % 3) as f64)).collect();
        let mid = run(
            &[vec![4, 0], vec![5, 6, 7, 1], vec![2], vec![3]],
            &items,
            &[(0, 1), (1, 2), (2, 3), (4, 5), (4, 6), (4, 7)],
        );
        assert!(
            mid[..4].iter().all(|m| (m - mid[0]).abs() < 0.01),
            "{mid:?}"
        );
    }

    #[test]
    fn a_parent_sits_in_the_middle_of_its_children() {
        let items: Vec<Item> = (0..5).map(|_| card(40.0)).collect();
        let links = [(0, 1), (0, 2), (0, 3), (0, 4)];
        let mid = run(&[vec![0], vec![1, 2, 3, 4]], &items, &links);
        assert!((mid[0] - (mid[1] + mid[4]) / 2.0).abs() < 0.01, "{mid:?}");
    }
}
