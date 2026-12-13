//! Step 4: move the nodes in each column up or down, keeping their order,
//! so links run as straight as they can.
//!
//! Each node aims for the average height of the nodes it links to, by
//! where on them its links join: a box's links join where their lines
//! go in and out of it, not its middle. Each
//! column then takes the places closest to those aims that keep its gaps,
//! found exactly by merging blocks (pool adjacent violators). Sweeps go
//! left to right and back until it settles. ELK uses Brandes–Köpf, which
//! lines links up more strictly but is several times the code.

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

/// A link seen from one end: the node at the other end, its weight, and
/// where it joins this end and the other.
type Side = (usize, f64, f64, f64);

/// The top of each node. `columns` list their nodes top to bottom.
pub(crate) fn place(
    columns: &[Vec<usize>],
    items: &[Item],
    edges: &[Edge],
    node_gap: f64,
) -> Vec<f64> {
    let n = items.len();
    let mut left: Vec<Vec<Side>> = vec![Vec::new(); n];
    let mut right: Vec<Vec<Side>> = vec![Vec::new(); n];
    for e in edges {
        let (u, v) = (e.from, e.to);
        // Long links should run straight most of all.
        let w = match (items[u].dummy, items[v].dummy) {
            (true, true) => e.weight * 4.0,
            (true, false) | (false, true) => e.weight * 2.0,
            (false, false) => e.weight,
        };
        right[u].push((v, w, e.at.0, e.at.1));
        left[v].push((u, w, e.at.1, e.at.0));
    }
    let gap = |a: usize, b: usize| {
        if items[a].dummy || items[b].dummy {
            node_gap.min(EDGE_GAP)
        } else {
            node_gap
        }
    };

    // Start with each column stacked, centred on 0.
    let mut top = vec![0.0; n];
    for column in columns {
        let mut y = 0.0;
        for (i, &v) in column.iter().enumerate() {
            if i > 0 {
                y += gap(column[i - 1], v);
            }
            top[v] = y;
            y += items[v].height;
        }
        for &v in column {
            top[v] -= y / 2.0;
        }
    }

    for sweep in 0..SWEEPS {
        // Half the sweeps look one way at a time, then both ways at once
        // to settle between them.
        let sides: &[&[Vec<Side>]] = match sweep {
            s if s >= SWEEPS / 2 => &[&left, &right],
            s if s % 2 == 0 => &[&left],
            _ => &[&right],
        };
        let forward = sweep % 2 == 0;
        // The top of the highest card: each card leans towards it, so
        // boxes side by side line up along their tops, as ELK's do.
        let line = (0..n)
            .filter(|&v| !items[v].dummy)
            .map(|v| top[v])
            .fold(f64::INFINITY, f64::min);
        for c in 0..columns.len() {
            let nodes = &columns[if forward { c } else { columns.len() - 1 - c }];
            let mut aims = Vec::with_capacity(nodes.len());
            let mut weights = Vec::with_capacity(nodes.len());
            for &v in nodes {
                // The top that puts each link's two ends level.
                let (sum, weight) = sides
                    .iter()
                    .flat_map(|side| side[v].iter())
                    .fold((0.0, 0.0), |(s, t), &(u, w, here, there)| {
                        (s + w * (top[u] + there - here), t + w)
                    });
                let pull = PULL;
                if weight + pull > 0.0 {
                    aims.push((sum + pull * line) / (weight + pull));
                    weights.push(weight + pull);
                } else {
                    // No links this way: stay put, but give way easily.
                    aims.push(top[v]);
                    weights.push(0.1);
                }
            }
            let heights: Vec<f64> = nodes.iter().map(|&v| items[v].height).collect();
            let gaps: Vec<f64> = nodes.windows(2).map(|p| gap(p[0], p[1])).collect();
            for (&v, y) in nodes.iter().zip(fit(&aims, &weights, &heights, &gaps)) {
                top[v] = y;
            }
        }
    }
    straighten(columns, items, edges, &gap, &mut top);
    top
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
                let to = top[w] + by;
                let room_above =
                    above[w].is_none_or(|a| to >= top[a] + items[a].height + gap(a, w) - 0.01);
                let room_below =
                    below[w].is_none_or(|b| to + items[w].height + gap(w, b) <= top[b] + 0.01);
                if room_above && room_below {
                    top[w] = to;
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

/// How hard a card leans towards the top line, against a link's 1.
const PULL: f64 = 4.0;

/// Steps further apart than this are left: they're turns, not wobbles.
const SNAP: f64 = 24.0;

/// Passes of straightening at most.
const STRAIGHTEN: usize = 4;

/// Sweeps in all.
const SWEEPS: usize = 16;

/// Room around a point on a long link.
const EDGE_GAP: f64 = 12.0;

/// The tops closest to `aims`, weighted, that keep each node `gaps`
/// below the one above it.
fn fit(aims: &[f64], weights: &[f64], heights: &[f64], gaps: &[f64]) -> Vec<f64> {
    // Take away where each node would sit if the column were packed
    // tight. Then the gaps hold just when the rest goes up in order, and
    // the closest such list is a weighted isotonic fit.
    let mut offset = Vec::with_capacity(aims.len());
    let mut at = 0.0;
    for i in 0..aims.len() {
        if i > 0 {
            at += heights[i - 1] + gaps[i - 1];
        }
        offset.push(at);
    }
    // Blocks of nodes that sit tight together: (weighted sum, weight, count).
    let mut blocks: Vec<(f64, f64, usize)> = Vec::new();
    for i in 0..aims.len() {
        blocks.push((weights[i] * (aims[i] - offset[i]), weights[i], 1));
        while blocks.len() > 1 {
            let (s1, w1, c1) = blocks[blocks.len() - 1];
            let (s0, w0, c0) = blocks[blocks.len() - 2];
            if s0 / w0 <= s1 / w1 {
                break;
            }
            blocks.pop();
            *blocks.last_mut().expect("two blocks, one popped") = (s0 + s1, w0 + w1, c0 + c1);
        }
    }
    let mut out = Vec::with_capacity(aims.len());
    for (s, w, c) in blocks {
        for _ in 0..c {
            out.push(s / w + offset[out.len()]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_the_aims_when_they_have_room() {
        assert_eq!(
            fit(&[0.0, 100.0], &[1.0, 1.0], &[50.0, 50.0], &[10.0]),
            vec![0.0, 100.0]
        );
    }

    #[test]
    fn fit_splits_the_difference_when_they_dont() {
        // Both aim for 0; they need 60 between their tops.
        assert_eq!(
            fit(&[0.0, 0.0], &[1.0, 1.0], &[50.0, 50.0], &[10.0]),
            vec![-30.0, 30.0]
        );
    }

    #[test]
    fn a_link_between_two_cards_runs_straight() {
        let items = [
            Item {
                height: 80.0,
                dummy: false,
            },
            Item {
                height: 40.0,
                dummy: false,
            },
        ];
        let top = place(
            &[vec![0], vec![1]],
            &items,
            &[Edge::middle(0, 1, 1.0, &items)],
            32.0,
        );
        assert_eq!(top[0] + 40.0, top[1] + 20.0);
    }
}
