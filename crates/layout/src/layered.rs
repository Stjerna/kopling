//! One box, without what's around it, laid out in columns. The box's
//! nodes split into groups, each the nodes linked to each other. Each
//! group gets columns of its own, and the groups pack in rows, so one wide
//! group doesn't push the rest aside.

use std::collections::HashMap;

use crate::{Spacing, cycles, layers, order, place};

pub(crate) struct Problem {
    /// The size of each node right in the box.
    pub sizes: Vec<(f64, f64)>,
    /// Links between them. May repeat, and may point back.
    pub edges: Vec<Link>,
    /// For each node, the points its links come in by, through the box's
    /// left side.
    pub west: Vec<Vec<Port>>,
    /// And go out by, through its right side.
    pub east: Vec<Vec<Port>>,
    pub spacing: Spacing,
    /// How wide the box aims to be for its height.
    pub aspect: f64,
}

/// A link between two nodes in the box.
pub(crate) struct Link {
    pub from: usize,
    pub to: usize,
    /// The card it ends at.
    pub key: usize,
    /// Where its line leaves `from` and comes into `to`, from each one's
    /// top: a box's middle is often far from where its lines are.
    pub at: (f64, f64),
}

/// A point on a side of the box that links come in or go out by. Links
/// share one only when they end at the same card, going in, or start at
/// the same card, going out, so lines that part ways don't run together
/// first.
#[derive(Clone)]
pub(crate) struct Port {
    /// That card.
    pub key: usize,
    /// How many links share it.
    pub weight: f64,
    /// Where outside the box its links lead, as a height, once the box
    /// around is laid out. The points on a side keep that order, so
    /// their lines don't cross on the way.
    pub aim: Option<f64>,
    /// Where its lines join their node, from the node's top.
    pub at: f64,
}

/// Links between two nodes with the same key, as one: the two nodes, the
/// key, how many, and where they join each end on average.
type Keyed = (usize, usize, usize, f64, (f64, f64));

/// Where everything went, from the top left of what the box holds.
pub(crate) struct Laid {
    /// The top left of each node.
    pub places: Vec<(f64, f64)>,
    /// The size of them all.
    pub size: (f64, f64),
    /// Each node's group.
    pub group: Vec<usize>,
    pub groups: Vec<Group>,
    /// Each node's column in its group.
    pub layer: Vec<usize>,
    /// For each link that points right, by its two nodes and its key:
    /// the height of the point it passes in each column between them.
    /// Lines run through these.
    pub links: HashMap<(usize, usize, usize), Vec<f64>>,
    /// By node and key, the same for the links coming into it from the
    /// box's left side, column by column from the first.
    pub west: HashMap<(usize, usize), Vec<f64>>,
    /// And for the links leaving it through the box's right side.
    pub east: HashMap<(usize, usize), Vec<f64>>,
    /// For each link that points back, by its two nodes and its key: the
    /// height of the point it passes in each column from its source's to
    /// its target's, right to left. Its line leaves the source to the
    /// right, turns back through these, and comes into the target from
    /// the left.
    pub back: HashMap<(usize, usize, usize), Vec<f64>>,
}

/// A group's place in the box.
pub(crate) struct Group {
    /// Each column's left and right.
    pub columns: Vec<(f64, f64)>,
    /// Where the room left of its first column starts, and right of its
    /// last ends. The last group in a row reaches the box's right side,
    /// so lines out through it have room.
    pub left: f64,
    pub right: f64,
}

/// How much more a box may have to shrink to fit a screen, to stack its
/// groups rather than put them side by side.
const SLACK: f64 = 0.15;

pub(crate) fn lay_out(p: &Problem) -> Laid {
    // Links between two nodes, and the same with their keys.
    let mut edges: Vec<(usize, usize, f64)> = Vec::new();
    let mut keyed: Vec<Keyed> = Vec::new();
    for link in &p.edges {
        let (u, v, k) = (link.from, link.to, link.key);
        if u == v {
            continue;
        }
        match edges.iter_mut().find(|e| e.0 == u && e.1 == v) {
            Some(e) => e.2 += 1.0,
            None => edges.push((u, v, 1.0)),
        }
        match keyed.iter_mut().find(|e| (e.0, e.1, e.2) == (u, v, k)) {
            Some(e) => {
                e.3 += 1.0;
                e.4 = (e.4.0 + link.at.0, e.4.1 + link.at.1);
            }
            None => keyed.push((u, v, k, 1.0, link.at)),
        }
    }
    for e in &mut keyed {
        e.4 = (e.4.0 / e.3, e.4.1 / e.3);
    }

    // The groups, in the order of their first node.
    let n = p.sizes.len();
    let mut root: Vec<usize> = (0..n).collect();
    fn find(root: &mut [usize], v: usize) -> usize {
        if root[v] != v {
            root[v] = find(root, root[v]);
        }
        root[v]
    }
    for &(u, v, _) in &edges {
        let (a, b) = (find(&mut root, u), find(&mut root, v));
        root[a.max(b)] = a.min(b);
    }
    let mut group = vec![0; n];
    let mut members: Vec<Vec<usize>> = Vec::new();
    let mut index = vec![usize::MAX; n];
    for (v, group) in group.iter_mut().enumerate() {
        let r = find(&mut root, v);
        if index[r] == usize::MAX {
            index[r] = members.len();
            members.push(Vec::new());
        }
        *group = index[r];
        members[index[r]].push(v);
    }

    // Each group on its own, numbered from 0.
    let mut local = vec![0; n];
    for nodes in &members {
        for (i, &v) in nodes.iter().enumerate() {
            local[v] = i;
        }
    }
    let laid: Vec<Laid> = members
        .iter()
        .enumerate()
        .map(|(g, nodes)| {
            let pick =
                |ports: &[Vec<Port>]| nodes.iter().map(|&v| ports[v].clone()).collect::<Vec<_>>();
            let sizes: Vec<(f64, f64)> = nodes.iter().map(|&v| p.sizes[v]).collect();
            let edges: Vec<(usize, usize, f64)> = edges
                .iter()
                .filter(|e| group[e.0] == g)
                .map(|&(u, v, w)| (local[u], local[v], w))
                .collect();
            let keyed: Vec<Keyed> = keyed
                .iter()
                .filter(|e| group[e.0] == g)
                .map(|&(u, v, k, w, at)| (local[u], local[v], k, w, at))
                .collect();
            columns(
                &sizes,
                &edges,
                &keyed,
                &pick(&p.west),
                &pick(&p.east),
                &p.spacing,
            )
        })
        .collect();

    let ins: Vec<bool> = members
        .iter()
        .map(|nodes| nodes.iter().any(|&v| !p.west[v].is_empty()))
        .collect();
    let outs: Vec<bool> = members
        .iter()
        .map(|nodes| nodes.iter().any(|&v| !p.east[v].is_empty()))
        .collect();
    let sizes: Vec<(f64, f64)> = laid.iter().map(|l| l.size).collect();
    let gap = p.spacing.node_node;
    let (at, rows) = pack(&sizes, &ins, &outs, gap, p.aspect);
    let width = at
        .iter()
        .zip(&sizes)
        .map(|(a, s)| a.0 + s.0)
        .fold(0.0, f64::max);
    let height = at
        .iter()
        .zip(&sizes)
        .map(|(a, s)| a.1 + s.1)
        .fold(0.0, f64::max);

    // Everything moved to where its group went.
    let mut places = vec![(0.0, 0.0); n];
    let mut layer = vec![0; n];
    let mut west = HashMap::new();
    let mut east = HashMap::new();
    let mut links = HashMap::new();
    let mut back = HashMap::new();
    let mut groups = Vec::new();
    for (g, (l, nodes)) in laid.into_iter().zip(&members).enumerate() {
        let (dx, dy) = at[g];
        let down = |ys: Vec<f64>| ys.into_iter().map(|y| y + dy).collect::<Vec<f64>>();
        for (i, &v) in nodes.iter().enumerate() {
            places[v] = (l.places[i].0 + dx, l.places[i].1 + dy);
            layer[v] = l.layer[i];
        }
        west.extend(
            l.west
                .into_iter()
                .map(|((v, k), ys)| ((nodes[v], k), down(ys))),
        );
        east.extend(
            l.east
                .into_iter()
                .map(|((v, k), ys)| ((nodes[v], k), down(ys))),
        );
        links.extend(
            l.links
                .into_iter()
                .map(|((u, v, k), ys)| ((nodes[u], nodes[v], k), down(ys))),
        );
        back.extend(
            l.back
                .into_iter()
                .map(|((u, v, k), ys)| ((nodes[u], nodes[v], k), down(ys))),
        );
        let last = rows[g].1;
        groups.push(Group {
            columns: l.groups[0]
                .columns
                .iter()
                .map(|&(a, b)| (a + dx, b + dx))
                .collect(),
            left: dx,
            right: if last { width } else { dx + l.size.0 },
        });
    }
    Laid {
        places,
        size: (width, height),
        group,
        groups,
        layer,
        links,
        west,
        east,
        back,
    }
}

/// Where each group goes, and whether it is first and last in its row.
type Packed = (Vec<(f64, f64)>, Vec<(bool, bool)>);

/// The groups packed in rows, in their order. A group with links in from the box's
/// left starts a row, and one with links out to its right ends one, so
/// those lines run clear. Of the widths a row can have, it takes the one
/// that best fits the box to `aspect`, a screen's shape.
fn pack(sizes: &[(f64, f64)], ins: &[bool], outs: &[bool], gap: f64, aspect: f64) -> Packed {
    let shelve = |most: f64| {
        let mut at = Vec::with_capacity(sizes.len());
        let mut ends: Vec<(bool, bool)> = Vec::with_capacity(sizes.len());
        let (mut x, mut y, mut row_height) = (0.0, 0.0, 0.0f64);
        for (g, &(w, h)) in sizes.iter().enumerate() {
            let full = x > 0.0 && (ins[g] || outs[g - 1] || x + w > most + 0.5);
            if full {
                if let Some(last) = ends.last_mut() {
                    *last = (last.0, true);
                }
                y += row_height + gap;
                (x, row_height) = (0.0, 0.0);
            }
            at.push((x, y));
            ends.push((x == 0.0, false));
            x += w + gap;
            row_height = row_height.max(h);
        }
        if let Some(last) = ends.last_mut() {
            last.1 = true;
        }
        (at, ends)
    };
    let widest = sizes.iter().map(|s| s.0).fold(0.0, f64::max);
    let mut tries = vec![widest];
    for i in 0..sizes.len() {
        let mut w = -gap;
        for s in &sizes[i..] {
            w += s.0 + gap;
            if w > widest {
                tries.push(w);
            }
        }
    }
    tries.sort_by(f64::total_cmp);
    tries.dedup();
    let score = |most: f64| {
        let (at, _) = shelve(most);
        let width = at
            .iter()
            .zip(sizes)
            .map(|(a, s)| a.0 + s.0)
            .fold(0.0, f64::max);
        let height = at
            .iter()
            .zip(sizes)
            .map(|(a, s)| a.1 + s.1)
            .fold(0.0, f64::max);
        // How far it has to shrink to fit a screen, then how much room.
        ((width / aspect).max(height), width * height)
    };
    // Stacked reads better than side by side, and stays put when a box
    // grows a little, so the narrowest that shrinks nearly as little wins.
    let least = tries
        .iter()
        .map(|&w| score(w).0)
        .fold(f64::INFINITY, f64::min);
    let best = tries
        .iter()
        .copied()
        .find(|&w| score(w).0 <= least * (1.0 + SLACK))
        .unwrap_or(0.0);
    shelve(best)
}

/// Steps 1–4.
fn columns(
    sizes: &[(f64, f64)],
    edges: &[(usize, usize, f64)],
    keyed: &[Keyed],
    west: &[Vec<Port>],
    east: &[Vec<Port>],
    spacing: &Spacing,
) -> Laid {
    let n = sizes.len();
    let dag = cycles::acyclic(n, edges);
    let weights = |ports: &[Vec<Port>]| {
        ports
            .iter()
            .map(|p| p.iter().map(|port| port.weight).sum())
            .collect::<Vec<f64>>()
    };
    let layer = layers::assign(n, &dag, &weights(west), &weights(east));
    let last = layer.iter().copied().max().unwrap_or(0);

    // The graph steps 3 and 4 work on: the nodes, a point in each column
    // a long link passes, and the box's two sides in columns of their
    // own, before the first and after the last.
    let mut items: Vec<place::Item> = sizes
        .iter()
        .map(|&(_, h)| place::Item {
            height: h,
            dummy: false,
        })
        .collect();
    let mut column: Vec<usize> = layer.iter().map(|l| l + 1).collect();
    // Where each starts out in its column: the input order.
    let mut key: Vec<f64> = (0..n).map(|v| v as f64).collect();
    let mut short: Vec<place::Edge> = Vec::new();
    // The points on each side the links go in or out by, in the order
    // of where they lead outside, once that's known: each node, key and
    // weight, and its point.
    let mut sides: Vec<usize> = Vec::new();
    let mut ports =
        |ports: &[Vec<Port>], at: usize, column: &mut Vec<usize>, key: &mut Vec<f64>| {
            let mut out = Vec::new();
            for (v, list) in ports.iter().enumerate() {
                for port in list {
                    items.push(place::Item {
                        height: 0.0,
                        dummy: true,
                    });
                    column.push(at);
                    key.push(port.aim.unwrap_or(-1.0));
                    sides.push(items.len() - 1);
                    out.push((v, port.key, port.weight, items.len() - 1, port.at));
                }
            }
            out
        };
    let west_port = ports(west, 0, &mut column, &mut key);
    let east_port = ports(east, last + 2, &mut column, &mut key);

    // Each long link gets a point in every column it passes.
    // `at` is where it joins its two ends, from their tops.
    let mut link = |from: usize, to: usize, w: f64, key_of: f64, at: (f64, f64)| {
        let (mut prev, mut prev_at) = (from, at.0);
        let mut points = Vec::new();
        for c in column[from] + 1..column[to] {
            items.push(place::Item {
                height: 0.0,
                dummy: true,
            });
            column.push(c);
            key.push(key_of);
            let point = items.len() - 1;
            short.push(place::Edge {
                from: prev,
                to: point,
                weight: w,
                at: (prev_at, 0.0),
            });
            (prev, prev_at) = (point, 0.0);
            points.push(point);
        }
        short.push(place::Edge {
            from: prev,
            to,
            weight: w,
            at: (prev_at, at.1),
        });
        points
    };
    // Links with the same key share their points.
    let mut through: HashMap<(usize, usize, usize), Vec<usize>> = HashMap::new();
    for &(u, v, k, w, at) in keyed.iter().filter(|e| layer[e.0] < layer[e.1]) {
        through.insert((u, v, k), link(u, v, w, u as f64, at));
    }
    // A link that points back runs right through points of its own, and
    // through one more beside each of its ends, where it turns back.
    let backward: Vec<Keyed> = keyed
        .iter()
        .copied()
        .filter(|e| layer[e.0] > layer[e.1])
        .collect();
    let mut west_through: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for &(v, k, w, port, at) in &west_port {
        west_through.insert((v, k), link(port, v, w, v as f64, (0.0, at)));
    }
    let mut east_through: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for &(v, k, w, port, at) in &east_port {
        east_through.insert((v, k), link(v, port, w, v as f64, (at, 0.0)));
    }
    // From the target, where the line comes in, to the source.
    let mids: Vec<Vec<usize>> = backward
        .iter()
        .map(|&(u, v, _, w, at)| link(v, u, w, v as f64, (at.1, at.0)))
        .collect();

    let mut back_through: HashMap<(usize, usize, usize), Vec<usize>> = HashMap::new();
    // The points beside the ends of links that point back, and their ends.
    let mut beside: Vec<(usize, usize)> = Vec::new();
    for (&(u, v, k, w, _), mid) in backward.iter().zip(mids) {
        // The two points beside its ends, in their columns.
        let [by_target, by_source] = [v, u].map(|end| {
            items.push(place::Item {
                height: 0.0,
                dummy: true,
            });
            column.push(column[end]);
            key.push(end as f64);
            items.len() - 1
        });
        beside.extend([(by_target, v), (by_source, u)]);
        let mut chain = vec![by_target];
        chain.extend(mid);
        chain.push(by_source);
        for pair in chain.windows(2) {
            short.push(place::Edge::middle(pair[0], pair[1], w, &items));
        }
        chain.reverse();
        back_through.insert((u, v, k), chain);
    }

    let mut order: Vec<Vec<usize>> = vec![Vec::new(); last + 3];
    for (v, &c) in column.iter().enumerate() {
        order[c].push(v);
    }
    for col in &mut order {
        col.sort_by(|&a, &b| key[a].total_cmp(&key[b]).then(a.cmp(&b)));
    }
    // The sides keep the order of where their links lead.
    let mut fixed = vec![false; last + 3];
    fixed[0] = true;
    fixed[last + 2] = true;
    let pairs: Vec<(usize, usize, f64)> = short.iter().map(|e| (e.from, e.to, e.weight)).collect();
    order::minimize(&mut order, &pairs, &fixed);
    // A line that points back turns right beside its ends, as ELK's do,
    // so its turn crosses nothing. Each point moves next to its end, on
    // the side the ordering put it.
    for &(point, end) in &beside {
        let col = &mut order[column[end]];
        let find = |col: &[usize], v: usize| {
            col.iter()
                .position(|&c| c == v)
                .expect("a point sits in its end's column")
        };
        let from = find(col, point);
        let above = from < find(col, end);
        col.remove(from);
        let at = find(col, end);
        col.insert(if above { at } else { at + 1 }, point);
    }

    // The sides only steer the order. Leave them out of step 4.
    let is_side = |v: usize| sides.contains(&v);
    let cards: Vec<Vec<usize>> = order[1..=last + 1].to_vec();
    let inner: Vec<place::Edge> = short
        .iter()
        .copied()
        .filter(|e| !is_side(e.from) && !is_side(e.to))
        .collect();
    let top = place::place(&cards, &items, &inner, spacing.node_node);

    // Columns sit side by side, each as wide as its widest card. Cards
    // line up on the left of theirs, like ELK's, so a narrow card next to
    // a wide box stays near the links coming in.
    // A link that points back turns beside its ends, so it needs room
    // left of the first column, or right of the last.
    let room = spacing.between_layers / 2.0;
    let before = if backward.iter().any(|e| layer[e.1] == 0) {
        room
    } else {
        0.0
    };
    let after = if backward.iter().any(|e| layer[e.0] == last) {
        room
    } else {
        0.0
    };
    let mut x = before;
    let mut left = vec![0.0; last + 1];
    let mut width = vec![0.0f64; last + 1];
    for v in 0..n {
        width[layer[v]] = width[layer[v]].max(sizes[v].0);
    }
    for c in 0..=last {
        left[c] = x;
        x += width[c] + spacing.between_layers;
    }

    let shown: Vec<usize> = (0..items.len()).filter(|&v| !is_side(v)).collect();
    let min_y = shown.iter().map(|&v| top[v]).fold(f64::INFINITY, f64::min);
    let max_y = shown
        .iter()
        .map(|&v| top[v] + items[v].height)
        .fold(f64::NEG_INFINITY, f64::max);
    let places = (0..n).map(|v| (left[layer[v]], top[v] - min_y)).collect();
    let heights =
        |points: &Vec<usize>| points.iter().map(|&d| top[d] - min_y).collect::<Vec<f64>>();
    Laid {
        places,
        size: (x - spacing.between_layers + after, max_y - min_y),
        group: vec![0; n],
        groups: vec![Group {
            columns: (0..=last).map(|c| (left[c], left[c] + width[c])).collect(),
            left: 0.0,
            right: x - spacing.between_layers + after,
        }],
        links: through
            .iter()
            .map(|(&k, points)| (k, heights(points)))
            .collect(),
        west: west_through
            .iter()
            .map(|(&k, points)| (k, heights(points)))
            .collect(),
        east: east_through
            .iter()
            .map(|(&k, points)| (k, heights(points)))
            .collect(),
        back: back_through
            .iter()
            .map(|(&k, points)| (k, heights(points)))
            .collect(),
        layer,
    }
}
