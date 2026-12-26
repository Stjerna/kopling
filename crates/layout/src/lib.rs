//! Places cards, and the boxes they sit in, left to right along the links
//! between them, like ELK's "layered" layout.
//!
//! Each box is laid out from the inside out, so its size is known before
//! the box around it is. Inside one box, its nodes split into groups
//! linked to each other, and for each group the steps are:
//!
//! 1. [`cycles`]: turn links around until none go in a circle.
//! 2. [`layers`]: put each card in a column.
//! 3. [`order`]: order each column so few links cross.
//! 4. [`place`]: move cards up or down so links run straight.
//!
//! Then [`layered`] packs the groups in rows.
//!
//! Then [`routes`] draws a line for each link, through the room the
//! layout left for it.
//!
//! All of it works left to right. To run [`Direction::Down`], [`turn`]
//! swaps x and y before and after.

mod cycles;
mod layered;
mod layers;
mod lines;
mod nest;
mod order;
mod place;
mod routes;
mod turn;

use serde::{Deserialize, Serialize};

pub use lines::{Point, Rect, Taken, crosses, route_line};

/// Which way the links run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Left to right.
    #[default]
    Right,
    /// Top to bottom.
    Down,
}

/// What to lay out: cards and boxes, and the links between them.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub children: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub spacing: Spacing,
    #[serde(default)]
    pub direction: Direction,
}

/// A card, or a box when it has children. A node with a size of its own
/// that isn't inside a card is a card too, like a file showing its
/// functions: lines go around it. A box with no size of its own isn't.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    /// A card's size, or the least size of a box.
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
    /// Room inside a box, around what it holds.
    #[serde(default)]
    pub padding: Padding,
    /// Room between the cards right in this box, if not the graph's.
    #[serde(default)]
    pub node_spacing: Option<f64>,
    #[serde(default)]
    pub children: Vec<Node>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize)]
pub struct Padding {
    pub top: f64,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
}

/// A link from one node to another. They may sit in different boxes.
/// A link to a node that isn't there is left out.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Edge {
    pub id: String,
    pub source: String,
    pub target: String,
    /// Steers the layout, but gets no line.
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spacing {
    /// Between columns, or rows when links run down, with room for a link's curve and label.
    pub between_layers: f64,
    /// Between cards in a column, or in a row when links run down.
    pub node_node: f64,
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            between_layers: 160.0,
            node_node: 32.0,
        }
    }
}

/// Where a node went. `x` and `y` are from the top left of the box it
/// sits in, or of the canvas for a top node.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Placed {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A link's line, from the right side of its source to the left side of
/// its target, or from the bottom to the top when links run down. Points are from the top left of the canvas.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Line {
    pub id: String,
    pub points: Vec<Point>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Layout {
    /// Every node, each box before what it holds, in the graph's order.
    pub nodes: Vec<Placed>,
    /// A line for each link that isn't hidden, unless it found no way.
    pub lines: Vec<Line>,
    pub width: f64,
    pub height: f64,
}

/// How wide a box aims to be for its height: a screen's shape.
const ASPECT: f64 = 16.0 / 9.0;

/// Lays out `graph`.
pub fn layout(graph: &Graph) -> Layout {
    match graph.direction {
        Direction::Right => nest::layout(graph, ASPECT),
        Direction::Down => turn::layout(nest::layout(&turn::graph(graph), 1.0 / ASPECT)),
    }
}

#[cfg(test)]
mod tests;
