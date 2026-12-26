//! Swaps x and y, so a layout that runs left to right runs top to bottom.
//! Doing it twice gives back what it was.

use crate::{Graph, Layout, Node, Padding, Point, Rect};

impl Point {
    pub fn turned(self) -> Point {
        Point {
            x: self.y,
            y: self.x,
        }
    }
}

impl Rect {
    pub fn turned(self) -> Rect {
        Rect {
            x: self.y,
            y: self.x,
            width: self.height,
            height: self.width,
        }
    }
}

pub(crate) fn graph(g: &Graph) -> Graph {
    Graph {
        children: g.children.iter().map(node).collect(),
        ..g.clone()
    }
}

fn node(n: &Node) -> Node {
    Node {
        id: n.id.clone(),
        width: n.height,
        height: n.width,
        padding: Padding {
            top: n.padding.left,
            left: n.padding.top,
            bottom: n.padding.right,
            right: n.padding.bottom,
        },
        node_spacing: n.node_spacing,
        children: n.children.iter().map(node).collect(),
    }
}

pub(crate) fn layout(mut l: Layout) -> Layout {
    for n in &mut l.nodes {
        (n.x, n.y) = (n.y, n.x);
        (n.width, n.height) = (n.height, n.width);
    }
    for p in l.lines.iter_mut().flat_map(|line| &mut line.points) {
        *p = p.turned();
    }
    (l.width, l.height) = (l.height, l.width);
    l
}
