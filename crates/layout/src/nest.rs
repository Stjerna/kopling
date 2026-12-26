//! Boxes inside boxes. Each box is laid out on its own, from the inside
//! out. A link between two boxes counts, in the box that holds both, as a
//! link between the two nodes in it that lead to its ends. In the boxes
//! below that, it's a link out through the right side, or in through the
//! left.

use std::collections::{BTreeMap, HashMap};

use crate::layered::{self, Laid, Link, Port, Problem};
use crate::lines::Rect;
use crate::routes::{self, Level};
use crate::{Graph, Layout, Node, Placed};

/// The nodes in a flat list, in the graph's order. The root, the canvas,
/// comes last.
struct Tree<'a> {
    nodes: Vec<&'a Node>,
    parent: Vec<usize>,
    kids: Vec<Vec<usize>>,
    depth: Vec<usize>,
}

impl<'a> Tree<'a> {
    fn new(graph: &'a Graph) -> Self {
        let mut tree = Tree {
            nodes: Vec::new(),
            parent: Vec::new(),
            kids: Vec::new(),
            depth: Vec::new(),
        };
        fn add<'a>(tree: &mut Tree<'a>, node: &'a Node, parent: usize, depth: usize) -> usize {
            let i = tree.nodes.len();
            tree.nodes.push(node);
            tree.parent.push(parent);
            tree.kids.push(Vec::new());
            tree.depth.push(depth);
            let kids = node
                .children
                .iter()
                .map(|kid| add(tree, kid, i, depth + 1))
                .collect();
            tree.kids[i] = kids;
            i
        }
        // The root's index is only known at the end, so its children
        // point to a placeholder until then.
        let tops: Vec<usize> = graph
            .children
            .iter()
            .map(|n| add(&mut tree, n, usize::MAX, 1))
            .collect();
        let root = tree.nodes.len();
        for &top in &tops {
            tree.parent[top] = root;
        }
        tree.parent.push(root);
        tree.kids.push(tops);
        tree.depth.push(0);
        tree
    }

    fn root(&self) -> usize {
        self.nodes.len()
    }
}

/// One box's own layout problem, before it's solved. Each link is
/// keyed by a card, so only lines that end at one card share a point
/// on the way in, and only lines that start at one card share one on
/// the way out.
#[derive(Default, Clone)]
struct Local {
    /// Between two of its nodes, by slot, and the cards the link starts
    /// and ends at.
    edges: Vec<(usize, usize, usize, usize)>,
    /// For each node, how many links come into it through the box's left
    /// side, by the card they end at.
    west: Vec<BTreeMap<usize, f64>>,
    /// And leave it through the right side, by the card they start at.
    east: Vec<BTreeMap<usize, f64>>,
}

/// For each node in a box, where its links lead outside it, as a height,
/// by key: in from the left, and out to the right.
type Aims = (Vec<BTreeMap<usize, f64>>, Vec<BTreeMap<usize, f64>>);

pub(crate) fn layout(graph: &Graph, aspect: f64) -> Layout {
    let tree = Tree::new(graph);
    let root = tree.root();
    let index: HashMap<&str, usize> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    // The place of each node among its box's children.
    let mut slot = vec![0; root + 1];
    for kids in &tree.kids {
        for (k, &kid) in kids.iter().enumerate() {
            slot[kid] = k;
        }
    }
    let mut local: Vec<Local> = tree
        .kids
        .iter()
        .map(|kids| Local {
            edges: Vec::new(),
            west: vec![BTreeMap::new(); kids.len()],
            east: vec![BTreeMap::new(); kids.len()],
        })
        .collect();

    // Each link's two ends, and the two nodes side by side that hold them.
    let mut ends: Vec<(usize, usize, usize, usize)> = Vec::new();
    for edge in &graph.edges {
        let (Some(&s), Some(&t)) = (
            index.get(edge.source.as_str()),
            index.get(edge.target.as_str()),
        ) else {
            continue;
        };
        // Walk up from the deeper end until both are children of one box.
        let (mut a, mut b) = (s, t);
        while tree.depth[a] > tree.depth[b] {
            a = tree.parent[a];
        }
        while tree.depth[b] > tree.depth[a] {
            b = tree.parent[b];
        }
        // One end holds the other: no line to draw between them.
        if a == b {
            continue;
        }
        while tree.parent[a] != tree.parent[b] {
            (a, b) = (tree.parent[a], tree.parent[b]);
        }
        local[tree.parent[a]].edges.push((slot[a], slot[b], s, t));
        ends.push((s, t, a, b));
        // On the way up, the link leaves each box around its source
        // through the right side, and comes into each box around its
        // target through the left.
        for (mut n, top, side) in [(s, a, Side::East), (t, b, Side::West)] {
            while n != top {
                let parent = tree.parent[n];
                let local = &mut local[parent];
                match side {
                    Side::East => *local.east[slot[n]].entry(s).or_default() += 1.0,
                    Side::West => *local.west[slot[n]].entry(t).or_default() += 1.0,
                }
                n = parent;
            }
        }
    }

    // Once without knowing what's around each box, then again with
    // each box's links ordered by where they lead outside it.
    let first = place(graph, aspect, &tree, &slot, &local, None);
    let rects = absolute(&tree, &first.at, &first.size);
    let centre = |n: usize| rects[n].y + rects[n].height / 2.0;
    let mut aims: Vec<Aims> = tree
        .kids
        .iter()
        .map(|kids| {
            (
                vec![BTreeMap::new(); kids.len()],
                vec![BTreeMap::new(); kids.len()],
            )
        })
        .collect();
    for &(s, t, a, b) in &ends {
        for (mut n, top, other, east) in [(s, a, t, true), (t, b, s, false)] {
            while n != top {
                let aim = &mut aims[tree.parent[n]];
                if east {
                    *aim.1[slot[n]].entry(s).or_default() += centre(other)
                } else {
                    *aim.0[slot[n]].entry(t).or_default() += centre(other)
                }
                n = tree.parent[n];
            }
        }
    }
    for (aim, local) in aims.iter_mut().zip(&local) {
        for (sums, counts) in aim
            .0
            .iter_mut()
            .zip(&local.west)
            .chain(aim.1.iter_mut().zip(&local.east))
        {
            for (key, sum) in sums.iter_mut() {
                *sum /= counts[key];
            }
        }
    }
    let Placement {
        at,
        size,
        boxes: laid,
    } = place(graph, aspect, &tree, &slot, &local, Some(&aims));

    let lines = draw(graph, &tree, &index, &slot, &at, &size, laid);
    Layout {
        lines,
        nodes: (0..root)
            .map(|i| Placed {
                id: tree.nodes[i].id.clone(),
                x: at[i].0,
                y: at[i].1,
                width: size[i].0,
                height: size[i].1,
            })
            .collect(),
        width: size[root].0,
        height: size[root].1,
    }
}

enum Side {
    West,
    East,
}

/// Each box's own layout, and the room around what it holds.
type Boxes = Vec<Option<(Laid, crate::Padding)>>;

/// Each node's top left in its box, and its size, and each box's layout.
struct Placement {
    at: Vec<(f64, f64)>,
    size: Vec<(f64, f64)>,
    boxes: Boxes,
}

/// Sizes, and places inside each box, from the inside out: each node's
/// top left in its box, and its size. `aims` say where each box's links
/// lead outside it.
fn place(
    graph: &Graph,
    aspect: f64,
    tree: &Tree,
    slot: &[usize],
    local: &[Local],
    aims: Option<&[Aims]>,
) -> Placement {
    let root = tree.root();
    let mut size: Vec<(f64, f64)> = tree.nodes.iter().map(|n| (n.width, n.height)).collect();
    size.push((0.0, 0.0));
    let mut at = vec![(0.0, 0.0); root + 1];
    let mut laid: Boxes = (0..=root).map(|_| None).collect();
    // Children come after their box in the list, so going backwards does
    // them first. The root comes last in the list, but is done last.
    for b in (0..root).rev().chain([root]) {
        let kids = &tree.kids[b];
        if kids.is_empty() {
            continue;
        }
        let node = tree.nodes.get(b);
        let mut spacing = graph.spacing;
        if let Some(gap) = node.and_then(|n| n.node_spacing) {
            spacing.node_node = gap;
        }
        let local = local[b].clone();
        // Each kid's size and inside are known, so where its lines go in
        // and out is too.
        let joins = Joins {
            tree,
            slot,
            at: &at,
            size: &size,
            laid: &laid,
        };
        let ports = |counts: &[BTreeMap<usize, f64>],
                     aims: Option<&Vec<BTreeMap<usize, f64>>>,
                     east: bool| {
            counts
                .iter()
                .enumerate()
                .map(|(k, keys)| {
                    keys.iter()
                        .map(|(&key, &weight)| Port {
                            key,
                            weight,
                            aim: aims.map(|a| a[k][&key]),
                            at: joins.join(kids[k], key, east),
                        })
                        .collect()
                })
                .collect()
        };
        let problem = Problem {
            sizes: kids.iter().map(|&k| size[k]).collect(),
            edges: local
                .edges
                .iter()
                .map(|&(a, b, s, t)| Link {
                    from: a,
                    to: b,
                    key: t,
                    at: (joins.join(kids[a], s, true), joins.join(kids[b], t, false)),
                })
                .collect(),
            west: ports(&local.west, aims.map(|a| &a[b].0), false),
            east: ports(&local.east, aims.map(|a| &a[b].1), true),
            spacing,
            aspect,
        };
        let box_laid = layered::lay_out(&problem);
        let (w, h) = box_laid.size;
        let pad = node.map(|n| n.padding).unwrap_or_default();
        for (&kid, &(x, y)) in kids.iter().zip(&box_laid.places) {
            at[kid] = (pad.left + x, pad.top + y);
        }
        let least = size[b];
        size[b] = (
            least.0.max(pad.left + w + pad.right),
            least.1.max(pad.top + h + pad.bottom),
        );
        laid[b] = Some((box_laid, pad));
    }
    Placement {
        at,
        size,
        boxes: laid,
    }
}

/// What's known of the boxes laid out so far.
struct Joins<'a> {
    tree: &'a Tree<'a>,
    slot: &'a [usize],
    at: &'a [(f64, f64)],
    size: &'a [(f64, f64)],
    laid: &'a Boxes,
}

impl Joins<'_> {
    /// Where the line to or from `card` comes into `node` from the left,
    /// or leaves it to the right when `east`, from the node's top. A card
    /// is joined in its middle; a box where the line crosses its side.
    fn join(&self, node: usize, card: usize, east: bool) -> f64 {
        let middle = self.size[node].1 / 2.0;
        if node == card {
            return middle;
        }
        let Some((laid, pad)) = &self.laid[node] else {
            return middle;
        };
        // The kid of `node` that holds `card`.
        let mut kid = card;
        while self.tree.parent[kid] != node {
            if kid == self.tree.root() {
                return middle;
            }
            kid = self.tree.parent[kid];
        }
        let side = if east { &laid.east } else { &laid.west };
        let crossing = side
            .get(&(self.slot[kid], card))
            .and_then(|ys| if east { ys.last() } else { ys.first() });
        match crossing {
            Some(&y) => pad.top + y,
            // Straight out of the kid, with no column to pass first.
            None => self.at[kid].1 + self.join(kid, card, east),
        }
    }
}

/// Each node's place and size from the top left of the canvas, and the
/// canvas's last.
fn absolute(tree: &Tree, at: &[(f64, f64)], size: &[(f64, f64)]) -> Vec<Rect> {
    let root = tree.root();
    let mut rects = vec![
        Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0
        };
        root + 1
    ];
    // Boxes come before what they hold.
    for i in 0..root {
        let p = tree.parent[i];
        rects[i] = Rect {
            x: rects[p].x + at[i].0,
            y: rects[p].y + at[i].1,
            width: size[i].0,
            height: size[i].1,
        };
    }
    rects
}

/// A line for each link, along the room the layout left for it.
fn draw(
    graph: &Graph,
    tree: &Tree,
    index: &HashMap<&str, usize>,
    slot: &[usize],
    at: &[(f64, f64)],
    size: &[(f64, f64)],
    laid: Boxes,
) -> Vec<crate::Line> {
    let root = tree.root();
    let rects = absolute(tree, at, size);
    let mut card = vec![false; root + 1];
    for i in 0..root {
        let node = tree.nodes[i];
        card[i] = (node.width > 0.0 || node.children.is_empty()) && !card[tree.parent[i]];
    }
    let levels: Vec<Option<Level>> = laid
        .into_iter()
        .enumerate()
        .map(|(b, l)| {
            l.map(|(laid, pad)| Level {
                laid,
                origin: (rects[b].x + pad.left, rects[b].y + pad.top),
            })
        })
        .collect();
    let edges: Vec<(&str, usize, usize, bool)> = graph
        .edges
        .iter()
        .filter_map(|e| {
            Some((
                e.id.as_str(),
                *index.get(e.source.as_str())?,
                *index.get(e.target.as_str())?,
                e.hidden,
            ))
        })
        .collect();
    let nest = routes::Nest {
        parent: &tree.parent,
        slot,
        root,
        rects: &rects,
        card: &card,
        levels: &levels,
    };
    routes::draw(&nest, &edges)
}
