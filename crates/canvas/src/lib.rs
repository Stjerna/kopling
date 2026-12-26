//! The canvas: repo and folder boxes, the cards in them, and the
//! links between them, placed by `kopling-layout`. The desktop app calls
//! it directly.
//!
//! - [`view`]: what the canvas shows, after the toggles.
//! - [`links`]: which cards and functions each link joins.
//! - [`tree`]: folder boxes, nested from a repo's root down.
//! - [`lay_out`]: the tree of boxes, laid out.

pub mod links;
pub mod tree;
pub mod types;
pub mod view;

use std::collections::{BTreeSet, HashMap};

use kopling_layout::{Graph, Padding, Spacing};
use serde::{Deserialize, Serialize};

pub use kopling_layout::Direction;
pub use links::{Link, file_id, symbol_id};
pub use types::*;
pub use view::{Options, View, build_view};

use tree::{Folder, folder_tree};
use view::repo_of_path;

pub const FILE_WIDTH: f64 = 240.0;
pub const FILE_HEIGHT: f64 = 84.0;
/// An outside file or controller.
pub const GHOST_HEIGHT: f64 = 78.0;
const SYMBOL_WIDTH: f64 = FILE_WIDTH - 24.0;
/// A card in Diff, which shows its code.
pub const DIFF_WIDTH: f64 = 640.0;
/// How much wider a card in Diff is with its blame column showing.
pub const DIFF_BLAME_WIDTH: f64 = 240.0;
/// Its top row, with the name, and the room below its last row.
pub const DIFF_HEAD: f64 = 40.0;
pub const DIFF_FOOT: f64 = 6.0;
/// One row of code.
pub const ROW_HEIGHT: f64 = 18.0;
const SYMBOL_HEIGHT: f64 = 32.0;
const GROUP_PADDING: Padding = Padding {
    top: 40.0,
    left: 16.0,
    bottom: 16.0,
    right: 16.0,
};
/// A repo's box, when the canvas shows several: its name and range on top.
const REPO_PADDING: Padding = Padding {
    top: 64.0,
    left: 20.0,
    bottom: 20.0,
    right: 20.0,
};
/// An opened file: its header on top, its functions below.
const OPENED_PADDING: Padding = Padding {
    top: 64.0,
    left: 12.0,
    bottom: 12.0,
    right: 12.0,
};
const SPACING: Spacing = Spacing {
    // Room between columns, with space for the lines that turn there.
    between_layers: 100.0,
    node_node: 32.0,
};

/// What to lay out: a [`View`], cut down to what the layout needs.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Input {
    pub repos: Vec<Repo>,
    pub files: Vec<File>,
    /// Paths of files outside the diff that use changed code.
    pub ghosts: Vec<String>,
    /// Paths of controllers outside the diff that changed code calls.
    pub servers: Vec<String>,
    pub edges: Vec<Edge>,
    pub grouping: Grouping,
    /// The box each file sits in, by path. See [`View::homes`].
    pub homes: Vec<(String, String)>,
    /// Files showing their changed functions inside them.
    pub opened: Vec<String>,
    /// In Flow, groups of files with the same edit. See [`View::batches`].
    #[serde(default)]
    pub batches: Vec<SameEdit>,
    /// The keys of the groups opened to show their files. A closed group
    /// is one card.
    #[serde(default)]
    pub expanded: Vec<String>,
    /// In Diff, how many rows of code each file's card shows, by path.
    #[serde(default)]
    pub rows: Vec<(String, u32)>,
    /// In Diff, the files showing their blame column, by path: their
    /// cards are [`DIFF_BLAME_WIDTH`] wider. Only the desktop app sends
    /// it.
    #[serde(default)]
    pub wide: Vec<String>,
    /// Which way links run. Diff always runs left to right.
    #[serde(default)]
    pub direction: Direction,
}

/// The canvas, laid out.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Canvas {
    /// Each box before what it holds.
    pub nodes: Vec<CanvasNode>,
    pub links: Vec<Link>,
    /// A path around the cards for each link that got one.
    pub routes: Vec<Route>,
}

/// A box or card. `x` and `y` are from the top left of its parent, or of
/// the canvas.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct CanvasNode {
    pub id: String,
    pub parent: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub kind: NodeKind,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum NodeKind {
    /// A repo's box, when the canvas shows several. `index` is into the
    /// input's repos.
    Repo {
        index: usize,
    },
    /// A folder box. `dir` is its key (see
    /// [`View::homes`]). `label` is its name inside the box around it.
    /// `root` marks the repo's root folder, named after the repo. `depth`
    /// counts the boxes around it, not counting repo boxes. `count` is
    /// the number of cards right in it.
    Dir {
        dir: String,
        label: String,
        depth: usize,
        root: bool,
        count: usize,
    },
    File {
        path: String,
        opened: bool,
    },
    Ghost {
        path: String,
    },
    Server {
        path: String,
    },
    /// A changed function inside an opened file: `index` into its symbols.
    Symbol {
        path: String,
        index: usize,
    },
    /// Files with the same edit: one card when closed, a box around their
    /// cards when `open`. `key` is the group's first path.
    Batch {
        key: String,
        label: String,
        count: usize,
        open: bool,
    },
}

impl NodeKind {
    /// The file a card stands for. `None` for boxes.
    pub fn path(&self) -> Option<&str> {
        match self {
            NodeKind::File { path, .. }
            | NodeKind::Ghost { path }
            | NodeKind::Server { path }
            | NodeKind::Symbol { path, .. } => Some(path),
            NodeKind::Repo { .. } | NodeKind::Dir { .. } | NodeKind::Batch { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize, Serialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A link's path around the cards. Points are from the top left of the
/// canvas. `from` and `to` are where its two cards sat then, so a card
/// moved since shows the path no longer fits.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Route {
    pub id: String,
    pub points: Vec<Point>,
    pub from: Point,
    pub to: Point,
}

/// What a card stands for.
#[derive(Clone, Copy)]
enum Item<'a> {
    File(&'a File),
    Ghost(&'a str),
    Server(&'a str),
}

impl Item<'_> {
    fn path(&self) -> &str {
        match self {
            Item::File(f) => f.path(),
            Item::Ghost(p) | Item::Server(p) => p,
        }
    }
}

/// A box in the tree to lay out, and what it stands for.
struct Boxed<'a> {
    node: kopling_layout::Node,
    what: What<'a>,
    children: Vec<Boxed<'a>>,
}

enum What<'a> {
    Repo(usize),
    /// Laid out as a box, drawn as loose cards: Flow's cards with no link,
    /// kept together.
    Unseen,
    Dir(NodeKind),
    Card(Item<'a>, bool),
    Symbol(&'a str, usize),
    /// A group of files with the same edit, and whether it is open.
    Batch(&'a SameEdit, bool),
}

/// The height of a card in Diff that shows `rows` rows of code.
pub fn diff_height(rows: u32) -> f64 {
    DIFF_HEAD + f64::from(rows) * ROW_HEIGHT + DIFF_FOOT
}

fn dir_id(dir: &str) -> String {
    format!("dir:{dir}")
}

/// A group's card or box. Links to a closed group's files end here.
pub fn batch_id(key: &str) -> String {
    format!("batch:{key}")
}

/// The groups that show as one card, by each of their paths.
fn closed_batches(input: &Input) -> HashMap<&str, &SameEdit> {
    if !input.grouping.is_flat() {
        return HashMap::new();
    }
    input
        .batches
        .iter()
        .filter(|b| !input.expanded.iter().any(|k| k == b.key()))
        .flat_map(|b| b.paths.iter().map(move |p| (p.as_str(), b)))
        .collect()
}

/// Edges with a closed group's files swapped for the group, and none
/// left within a group. Links then merge into one each way.
fn batch_edges(edges: &[Edge], closed: &HashMap<&str, &SameEdit>) -> Vec<Edge> {
    let end = |path: &str| match closed.get(path) {
        Some(b) => batch_id(b.key()),
        None => path.to_string(),
    };
    edges
        .iter()
        .map(|e| Edge {
            from: end(&e.from),
            to: end(&e.to),
            uses: e.uses.clone(),
        })
        .filter(|e| e.from != e.to)
        .collect()
}

/// Groups files by folder, nested from the repo root down,
/// or not at all in Flow, and puts each repo in a box when there are several. Lays them out
/// left to right along the links, so a file sits to the left of the
/// files whose names it uses, or above them when links run down. Opened
/// files hold their changed functions, which the links attach to. When
/// links run down they attach to the file instead: its functions are a
/// list, and the ones above and below would be in the way.
pub fn lay_out(input: &Input) -> Canvas {
    // In Diff, cards show their code, not their functions.
    let opened: BTreeSet<String> = if input.grouping == Grouping::Diff {
        BTreeSet::new()
    } else {
        input.opened.iter().cloned().collect()
    };
    let closed = closed_batches(input);
    let one_way = input.grouping == Grouping::Diff;
    let down = input.direction == Direction::Down && !one_way;
    let edges = batch_edges(&input.edges, &closed);
    let none = BTreeSet::new();
    let ends = if down { &none } else { &opened };
    let mut links = links::links(&input.files, &edges, ends, one_way);
    // The calls inside each opened file, which run left to right in it.
    let calls = if down {
        links::links(&input.files, &[], &opened, one_way)
    } else {
        Vec::new()
    };
    // A closed group's links end at its card, not at a file.
    for link in &mut links {
        for end in [&mut link.source, &mut link.target] {
            if let Some(key) = end.strip_prefix("file:batch:") {
                *end = batch_id(key);
            }
        }
        link.id = format!("link:{}->{}", link.source, link.target);
    }

    // A test sits near its code. Without a link between them, a hidden
    // one keeps them side by side, even across folder boxes.
    let present: BTreeSet<&str> = input.files.iter().map(File::path).collect();
    let linked: BTreeSet<(&str, &str)> = links
        .iter()
        .chain(&calls)
        .map(|l| (l.from.as_str(), l.to.as_str()))
        .collect();
    let pairs: Vec<(&str, &str)> = input
        .files
        .iter()
        .filter_map(|f| {
            let tests = f.tests.as_deref()?;
            (present.contains(tests) && !linked.contains(&(f.path(), tests)))
                .then_some((f.path(), tests))
        })
        .collect();
    let joined: BTreeSet<&str> = linked
        .iter()
        .chain(&pairs)
        .flat_map(|&(a, b)| [a, b])
        .collect();
    let tree = Tree::new(input, &opened, &joined, &closed);
    let mut boxes = tree.top();
    let mut insides = Vec::new();
    if down {
        for b in &mut boxes {
            lay_out_inside(b, &calls, &mut insides);
        }
    }
    let pairs = pairs.iter().map(|&(file, tests)| kopling_layout::Edge {
        id: format!("pair:{file}"),
        source: file_id(file),
        target: file_id(tests),
        hidden: true,
    });
    // In Diff, lines run from row to row, drawn by the UI: links only
    // place the cards. Routing them round tall cards is slow, and unused.
    let edges: Vec<kopling_layout::Edge> = links
        .iter()
        .map(|l| kopling_layout::Edge {
            id: l.id.clone(),
            source: l.source.clone(),
            target: l.target.clone(),
            hidden: one_way,
        })
        .chain(pairs)
        .collect();

    let graph = Graph {
        children: boxes.iter().map(|b| b.layout_node(down)).collect(),
        edges,
        spacing: SPACING,
        direction: if down {
            Direction::Down
        } else {
            Direction::Right
        },
    };
    let laid = kopling_layout::layout(&graph);
    let at: HashMap<&str, &kopling_layout::Placed> = laid
        .nodes
        .iter()
        .chain(insides.iter().flat_map(|i| &i.laid.nodes))
        .map(|n| (n.id.as_str(), n))
        .collect();
    let mut nodes = Vec::new();
    let mut absolute = HashMap::new();
    for b in &boxes {
        emit(&at, b, Parent::default(), &mut nodes, &mut absolute);
    }
    let origin = Point::default();
    let inner = insides.iter().flat_map(|i| {
        let card = absolute.get(&i.card).copied().unwrap_or_default();
        i.laid.lines.iter().map(move |l| (l, &i.edges, card))
    });
    let routes = laid
        .lines
        .iter()
        .map(|l| (l, &graph.edges, origin))
        .chain(inner)
        .filter_map(|(line, edges, origin)| {
            let edge = edges.iter().find(|e| e.id == line.id)?;
            Some(Route {
                from: *absolute.get(&edge.source)?,
                to: *absolute.get(&edge.target)?,
                points: line
                    .points
                    .iter()
                    .map(|p| Point {
                        x: origin.x + p.x,
                        y: origin.y + p.y,
                    })
                    .collect(),
                id: line.id.clone(),
            })
        })
        .collect();
    links.extend(calls);
    Canvas {
        nodes,
        links,
        routes,
    }
}

impl Boxed<'_> {
    /// The node to lay out, with its children. When links run `down`, a
    /// card is laid out already, by [`lay_out_inside`].
    fn layout_node(&self, down: bool) -> kopling_layout::Node {
        let whole = down && matches!(self.what, What::Card(..));
        let children = if whole { &[][..] } else { &self.children };
        kopling_layout::Node {
            children: children.iter().map(|b| b.layout_node(down)).collect(),
            ..self.node.clone()
        }
    }
}

/// An opened file's functions, laid out on their own.
struct Inside {
    /// The file's card.
    card: String,
    edges: Vec<kopling_layout::Edge>,
    /// From the card's top left.
    laid: kopling_layout::Layout,
}

/// Lays out the functions of each opened file in `b`, left to right along
/// its `calls` as always, and sizes its card to hold them.
fn lay_out_inside(b: &mut Boxed, calls: &[Link], out: &mut Vec<Inside>) {
    let What::Card(item, _) = b.what else {
        for child in &mut b.children {
            lay_out_inside(child, calls, out);
        }
        return;
    };
    if b.children.is_empty() {
        return;
    }
    let edges: Vec<kopling_layout::Edge> = calls
        .iter()
        .filter(|l| l.from == item.path())
        .map(|l| kopling_layout::Edge {
            id: l.id.clone(),
            source: l.source.clone(),
            target: l.target.clone(),
            hidden: false,
        })
        .collect();
    let mut laid = kopling_layout::layout(&Graph {
        children: vec![b.layout_node(false)],
        edges: edges.clone(),
        spacing: SPACING,
        direction: Direction::Right,
    });
    // The card itself comes first.
    let card = laid.nodes.remove(0);
    (b.node.width, b.node.height) = (card.width, card.height);
    out.push(Inside {
        card: card.id,
        edges,
        laid,
    });
}

/// Builds the tree of boxes to lay out.
struct Tree<'a> {
    input: &'a Input,
    opened: &'a BTreeSet<String>,
    /// Files with a link, hidden ones too.
    joined: &'a BTreeSet<&'a str>,
    /// The cards in each box, by its key, in the order keys are first seen.
    by_dir: Vec<(String, Vec<Item<'a>>)>,
}

/// Whether a group has links, which places it in Flow like a card.
fn batch_joined(joined: &BTreeSet<&str>, b: &SameEdit, open: bool) -> bool {
    if open {
        b.paths.iter().any(|p| joined.contains(p.as_str()))
    } else {
        joined.contains(batch_id(b.key()).as_str())
    }
}

impl<'a> Tree<'a> {
    fn new(
        input: &'a Input,
        opened: &'a BTreeSet<String>,
        joined: &'a BTreeSet<&'a str>,
        closed: &HashMap<&str, &SameEdit>,
    ) -> Self {
        let homes: HashMap<&str, &str> = input
            .homes
            .iter()
            .map(|(p, h)| (p.as_str(), h.as_str()))
            .collect();
        let items = input
            .files
            .iter()
            .filter(|f| !closed.contains_key(f.path()))
            .map(Item::File)
            .chain(input.ghosts.iter().map(|p| Item::Ghost(p)))
            .chain(input.servers.iter().map(|p| Item::Server(p)));
        let mut by_dir: Vec<(String, Vec<Item>)> = Vec::new();
        for item in items {
            let dir = homes
                .get(item.path())
                .copied()
                .unwrap_or_else(|| types::dir_of(item.path()));
            match by_dir.iter_mut().find(|(d, _)| d == dir) {
                Some((_, list)) => list.push(item),
                None => by_dir.push((dir.to_string(), vec![item])),
            }
        }
        Tree {
            input,
            opened,
            joined,
            by_dir,
        }
    }

    fn items_in(&self, dir: &str) -> &[Item<'a>] {
        self.by_dir
            .iter()
            .find(|(d, _)| d == dir)
            .map_or(&[], |(_, items)| items)
    }

    fn is_open(&self, item: &Item) -> bool {
        matches!(item, Item::File(f) if !f.symbols.is_empty() && self.opened.contains(f.path()))
    }

    fn card(&self, item: Item<'a>) -> Boxed<'a> {
        let id = file_id(item.path());
        let open = self.is_open(&item);
        let (width, height) = match item {
            Item::File(f) if self.input.grouping == Grouping::Diff => {
                let rows = self
                    .input
                    .rows
                    .iter()
                    .find(|(p, _)| p == f.path())
                    .map_or(0, |&(_, n)| n);
                let wide = self.input.wide.iter().any(|p| p == f.path());
                let extra = if wide { DIFF_BLAME_WIDTH } else { 0.0 };
                (DIFF_WIDTH + extra, diff_height(rows))
            }
            Item::File(_) => (FILE_WIDTH, FILE_HEIGHT),
            _ => (FILE_WIDTH, GHOST_HEIGHT),
        };
        let mut node = kopling_layout::Node {
            id,
            width,
            height,
            ..Default::default()
        };
        let mut children = Vec::new();
        if let (true, Item::File(file)) = (open, item) {
            node.padding = OPENED_PADDING;
            node.node_spacing = Some(8.0);
            children = (0..file.symbols.len())
                .map(|i| Boxed {
                    node: kopling_layout::Node {
                        id: symbol_id(file.path(), i),
                        width: SYMBOL_WIDTH,
                        height: SYMBOL_HEIGHT,
                        ..Default::default()
                    },
                    what: What::Symbol(file.path(), i),
                    children: Vec::new(),
                })
                .collect();
        }
        Boxed {
            node,
            what: What::Card(item, open),
            children,
        }
    }

    fn cards_in(&self, dir: &str) -> Vec<Boxed<'a>> {
        self.items_in(dir)
            .iter()
            .map(|&item| self.card(item))
            .collect()
    }

    fn dir_box(
        &self,
        dir: &str,
        label: String,
        depth: usize,
        children: Vec<Boxed<'a>>,
        root: bool,
    ) -> Boxed<'a> {
        let kind = NodeKind::Dir {
            dir: dir.to_string(),
            label,
            depth,
            root,
            count: self.items_in(dir).len(),
        };
        Boxed {
            node: kopling_layout::Node {
                id: dir_id(dir),
                padding: GROUP_PADDING,
                ..Default::default()
            },
            what: What::Dir(kind),
            children,
        }
    }

    fn nest(&self, folder: &Folder) -> Boxed<'a> {
        let mut children = self.cards_in(&folder.dir);
        children.extend(folder.folders.iter().map(|f| self.nest(f)));
        self.dir_box(
            &folder.dir,
            folder.label.clone(),
            folder.depth,
            children,
            false,
        )
    }

    /// What sits in one repo's box, or on the canvas when there is one
    /// repo.
    fn contents(&self, repo: &Repo, several: bool) -> Vec<Boxed<'a>> {
        let repos = &self.input.repos;
        let dirs: Vec<&str> = self
            .by_dir
            .iter()
            .map(|(d, _)| d.as_str())
            .filter(|d| !several || repo_of_path(repos, &format!("{d}/")) == Some(repo))
            .collect();
        if self.input.grouping.is_flat() {
            // Cards with no link sit together, in one block placed after
            // the flow, so they don't trail off in rows of their own.
            let key = if several { repo.key.as_str() } else { "" };
            let mut cards = self.cards_in(key);
            let batches = self.batches(repo, several, &mut cards);
            cards.extend(batches);
            let (mut linked, lone): (Vec<_>, Vec<_>) =
                cards.into_iter().partition(|c| match c.what {
                    What::Card(item, _) => self.joined.contains(item.path()),
                    What::Batch(b, open) => batch_joined(self.joined, b, open),
                    _ => true,
                });
            if !lone.is_empty() {
                linked.push(Boxed {
                    node: kopling_layout::Node {
                        id: format!("lone:{key}"),
                        ..Default::default()
                    },
                    what: What::Unseen,
                    children: lone,
                });
            }
            return linked;
        }
        let tree = folder_tree(&repo.key, &dirs);
        let mut children = self.cards_in(&tree.dir);
        children.extend(tree.folders.iter().map(|f| self.nest(f)));
        // The repo's box is its root folder. With one repo, the root gets
        // a box of its own, named after the repo.
        if several {
            return children;
        }
        let name = types::file_name(repo.root.trim_end_matches('/')).to_string();
        vec![self.dir_box(&tree.dir, name, 0, children, true)]
    }

    /// The repo's groups of files with the same edit: a card for each
    /// closed one, and a box for each open one, with its cards taken out
    /// of `cards`.
    fn batches(&self, repo: &Repo, several: bool, cards: &mut Vec<Boxed<'a>>) -> Vec<Boxed<'a>> {
        let mut out = Vec::new();
        for b in &self.input.batches {
            if several && repo_of_path(&self.input.repos, b.key()) != Some(repo) {
                continue;
            }
            let open = self.input.expanded.iter().any(|k| k == b.key());
            let mut node = kopling_layout::Node {
                id: batch_id(b.key()),
                ..Default::default()
            };
            let mut children = Vec::new();
            if open {
                node.padding = GROUP_PADDING;
                let inside = |c: &Boxed| matches!(c.what, What::Card(item, _) if b.paths.iter().any(|p| p == item.path()));
                let (taken, rest): (Vec<_>, Vec<_>) =
                    std::mem::take(cards).into_iter().partition(inside);
                *cards = rest;
                children = taken;
            } else {
                node.width = FILE_WIDTH;
                node.height = FILE_HEIGHT;
            }
            out.push(Boxed {
                node,
                what: What::Batch(b, open),
                children,
            });
        }
        out
    }

    /// The boxes and cards at the top of the canvas.
    fn top(&self) -> Vec<Boxed<'a>> {
        let repos = &self.input.repos;
        match repos.len() {
            0 => Vec::new(),
            1 => self.contents(&repos[0], false),
            _ => repos
                .iter()
                .enumerate()
                .map(|(index, repo)| Boxed {
                    node: kopling_layout::Node {
                        id: format!("repo:{}", repo.key),
                        padding: REPO_PADDING,
                        ..Default::default()
                    },
                    what: What::Repo(index),
                    children: self.contents(repo, true),
                })
                .filter(|b| !b.children.is_empty())
                .collect(),
        }
    }
}

/// The box a node is drawn in.
#[derive(Clone, Copy, Default)]
struct Parent<'p> {
    /// `None` for the canvas.
    id: Option<&'p str>,
    /// Its top left on the canvas.
    at: Point,
    /// Where the unseen box the node was laid out in sits in it.
    shift: Point,
}

/// Adds `b` and what it holds to `nodes`, each box before what it holds.
fn emit(
    at: &HashMap<&str, &kopling_layout::Placed>,
    b: &Boxed,
    parent: Parent,
    nodes: &mut Vec<CanvasNode>,
    absolute: &mut HashMap<String, Point>,
) {
    let id = b.node.id.as_str();
    let (x, y, width, height) = match at.get(id) {
        Some(p) => (
            p.x + parent.shift.x,
            p.y + parent.shift.y,
            p.width,
            p.height,
        ),
        None => (parent.shift.x, parent.shift.y, b.node.width, b.node.height),
    };
    let here = Point {
        x: parent.at.x + x,
        y: parent.at.y + y,
    };
    if let What::Unseen = b.what {
        let shift = Point { x, y };
        for child in &b.children {
            emit(at, child, Parent { shift, ..parent }, nodes, absolute);
        }
        return;
    }
    absolute.insert(id.to_string(), here);
    let (kind, width, height) = match &b.what {
        What::Repo(index) => (NodeKind::Repo { index: *index }, width, height),
        What::Unseen => unreachable!("drawn as its cards"),
        What::Dir(kind) => (kind.clone(), width, height),
        What::Card(Item::Ghost(path), _) => (
            NodeKind::Ghost {
                path: path.to_string(),
            },
            width,
            GHOST_HEIGHT,
        ),
        What::Card(Item::Server(path), _) => (
            NodeKind::Server {
                path: path.to_string(),
            },
            width,
            GHOST_HEIGHT,
        ),
        What::Card(Item::File(file), opened) => {
            let path = file.path();
            let kind = NodeKind::File {
                path: path.to_string(),
                opened: *opened,
            };
            (kind, width, height)
        }
        What::Batch(b, open) => (
            NodeKind::Batch {
                key: b.key().to_string(),
                label: b.label.clone(),
                count: b.paths.len(),
                open: *open,
            },
            width,
            height,
        ),
        What::Symbol(path, index) => (
            NodeKind::Symbol {
                path: path.to_string(),
                index: *index,
            },
            SYMBOL_WIDTH,
            SYMBOL_HEIGHT,
        ),
    };
    nodes.push(CanvasNode {
        id: id.to_string(),
        parent: parent.id.map(str::to_string),
        x,
        y,
        width,
        height,
        kind,
    });
    let inside = Parent {
        id: Some(id),
        at: here,
        shift: Point::default(),
    };
    for child in &b.children {
        emit(at, child, inside, nodes, absolute);
    }
}

#[cfg(test)]
mod tests;
