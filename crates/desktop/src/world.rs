//! A tab's view, laid out here by `kopling-canvas`: the boxes, cards and
//! lines the canvas draws.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::SharedString;
use kopling_canvas::{Canvas, Direction, Grouping, Link, NodeKind, View};

use crate::cards::face::{Face, Sources};
use crate::diff_view::rows::{self, RowLine, Rows};
use crate::graph::{FileNode, Graph};
use crate::summary::steps::LineNote;

/// The strip along the top of a box that holds its name, as the layout
/// leaves room for.
pub const BOX_TITLE: f32 = 40.0;

/// A rectangle on the canvas, before pan and zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    /// Whether the two share some area.
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    pub fn lerp(self, to: Rect, t: f32) -> Rect {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Rect {
            x: l(self.x, to.x),
            y: l(self.y, to.y),
            w: l(self.w, to.w),
            h: l(self.h, to.h),
        }
    }
}

/// A node to draw, with what it says.
#[derive(Clone)]
pub struct Drawn {
    pub id: String,
    pub kind: NodeKind,
    pub at: Rect,
    /// The box it sits in: its index, which comes before its own.
    pub parent: Option<usize>,
    /// Its name, or a group's label.
    pub title: SharedString,
    /// All it says: see `cards`.
    pub face: Face,
}

impl Drawn {
    /// What a link's `from` and `to` call this card: its file, or the id
    /// of a closed group of files. `None` for boxes.
    pub fn end(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Batch { open: false, .. } => Some(&self.id),
            kind => kind.path(),
        }
    }
}

/// A link's line, and where its two cards were when it was drawn. A card
/// moved since then needs a new line: see `moving`.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<(f32, f32)>,
    pub from: (f32, f32),
    pub to: (f32, f32),
}

/// The laid out canvas, ready to draw.
#[derive(Clone)]
pub struct World {
    pub nodes: Vec<Drawn>,
    pub links: Vec<Link>,
    /// Each link's line, by its id.
    pub routes: HashMap<String, Route>,
    pub bounds: Rect,
    /// What the boxes stand for. A new grouping fits the view again.
    pub grouping: Grouping,
    /// Which way the links run. A new one fits the view again too.
    pub direction: Direction,
    /// A card was moved by hand: it shows where it was dropped at once,
    /// with no glide.
    pub still: bool,
    /// In Diff, the rows each file's card shows, by path.
    pub code: Rows,
    /// In Diff, the lines from row to row, in place of `links`' own.
    pub row_lines: Vec<RowLine>,
}

/// Which way `link` runs on a canvas whose links run `direction`. One
/// between an opened file's functions always runs left to right.
pub fn way(direction: Direction, link: &Link) -> Direction {
    if link.source.starts_with("sym:") {
        Direction::Right
    } else {
        direction
    }
}

/// Lays a view out, with the files in `opened` showing their changed
/// functions, and the groups in `expanded` open to show their files.
/// `graphs` are the repos' graphs, in the view's order, for what each
/// card says. In Diff, `whole` holds the whole files loaded, by path:
/// other cards show their changes, and their findings when `findings`.
/// The cards in `wide` show their blame column, so are wider. Without
/// `unchanged`, links where none of the names used changed are dropped
/// after the layout, so the cards stay where they are either way.
#[allow(clippy::too_many_arguments)]
pub fn lay_out(
    view: &View,
    graphs: &[Option<Arc<Graph>>],
    opened: &[String],
    expanded: &[String],
    whole: &Rows,
    wide: &[String],
    findings: bool,
    unchanged: bool,
    notes: &HashMap<String, Vec<LineNote>>,
    direction: Direction,
) -> World {
    let started = Instant::now();
    let mut input = view.input(opened.to_vec(), expanded.to_vec());
    let code = code_rows(view, graphs, whole, findings, notes);
    input.rows = code
        .iter()
        .map(|(p, r)| (p.clone(), r.len() as u32))
        .collect();
    input.wide = wide.to_vec();
    // Diff's lines run from row to row, so by the cards' sides.
    input.direction = match view.grouping {
        Grouping::Diff => Direction::Right,
        _ => direction,
    };
    let canvas = kopling_canvas::lay_out(&input);
    kopling_log::debug!(
        "{} files, {} nodes, {} links, laid out in {:.1} ms",
        view.files.len(),
        canvas.nodes.len(),
        canvas.links.len(),
        started.elapsed().as_secs_f64() * 1000.0
    );
    let mut world = world(view, graphs, canvas);
    world.direction = input.direction;
    if !unchanged {
        changed_only(&mut world.links);
    }
    if !code.is_empty() {
        world.row_lines = rows::row_lines(&world.links, &code);
        world.code = code;
    }
    world
}

/// In Diff, what each file's card shows: its whole file if loaded, else
/// its changes, with the summary steps' `notes` under their lines. Empty
/// in the other views.
fn code_rows(
    view: &View,
    graphs: &[Option<Arc<Graph>>],
    whole: &Rows,
    findings: bool,
    notes: &HashMap<String, Vec<LineNote>>,
) -> Rows {
    if view.grouping != Grouping::Diff {
        return Rows::new();
    }
    let files = graph_files(graphs);
    view.files
        .iter()
        .filter_map(|f| {
            let path = f.path();
            let rows = match whole.get(path) {
                Some(rows) => rows.clone(),
                None => Arc::new(rows::changes(files.get(path)?)),
            };
            let rows = if findings {
                rows
            } else {
                Arc::new(rows::without_findings(&rows))
            };
            let rows = match notes.get(path) {
                Some(n) if !n.is_empty() => Arc::new(rows::with_notes(&rows, n)),
                _ => rows,
            };
            Some((path.to_string(), rows))
        })
        .collect()
}

/// Each repo's changed files by canvas path: with the repo's key in
/// front when there are several.
fn graph_files(graphs: &[Option<Arc<Graph>>]) -> HashMap<String, &FileNode> {
    let mut files = HashMap::new();
    for graph in graphs {
        let Some(graph) = graph else { continue };
        for f in &graph.files {
            // Graphs have their repo key in front already.
            let path = f.path().to_string();
            files.insert(path, f.as_ref());
        }
    }
    files
}

fn world(view: &View, graphs: &[Option<Arc<Graph>>], canvas: Canvas) -> World {
    let sources = Sources::new(view, graph_files(graphs));
    let mut at: HashMap<String, (usize, f32, f32)> = HashMap::new();
    let mut nodes = Vec::with_capacity(canvas.nodes.len());
    for n in canvas.nodes {
        let parent = n.parent.as_ref().and_then(|p| at.get(p)).copied();
        let base = parent.map_or((0.0, 0.0), |(_, x, y)| (x, y));
        let (x, y) = (base.0 + n.x as f32, base.1 + n.y as f32);
        at.insert(n.id.clone(), (nodes.len(), x, y));
        let face = sources.face(&n.kind);
        let title: SharedString = match &face {
            Face::Repo { name } => name.clone(),
            Face::Symbol(s) => s.name.clone(),
            Face::Dir(d) => d.title.clone(),
            Face::File(f) => f.name.clone(),
            Face::Outside(o) => o.name.clone(),
            Face::Batch(b) => b.label.clone(),
        };
        nodes.push(Drawn {
            id: n.id,
            kind: n.kind,
            at: Rect {
                x,
                y,
                w: n.width as f32,
                h: n.height as f32,
            },
            parent: parent.map(|(i, _, _)| i),
            title,
            face,
        });
    }
    let bounds = bounds(&nodes);
    let routes = canvas
        .routes
        .into_iter()
        .map(|r| {
            let route = Route {
                points: r.points.iter().map(|p| (p.x as f32, p.y as f32)).collect(),
                from: (r.from.x as f32, r.from.y as f32),
                to: (r.to.x as f32, r.to.y as f32),
            };
            (r.id, route)
        })
        .collect();
    World {
        nodes,
        links: canvas.links,
        routes,
        bounds,
        grouping: view.grouping,
        direction: Direction::Right,
        still: false,
        code: Rows::new(),
        row_lines: Vec::new(),
    }
}

/// Drops the links where none of the names used changed, and the
/// unchanged names from the rest.
pub fn changed_only(links: &mut Vec<Link>) {
    links.retain_mut(|l| {
        l.uses.retain(|u| u.changed);
        !l.uses.is_empty()
    });
}

/// What the top boxes and cards cover together.
pub fn bounds(nodes: &[Drawn]) -> Rect {
    let tops = nodes.iter().filter(|n| !n.id.contains('#'));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for n in tops {
        x0 = x0.min(n.at.x);
        y0 = y0.min(n.at.y);
        x1 = x1.max(n.at.x + n.at.w);
        y1 = y1.max(n.at.y + n.at.h);
    }
    if nodes.is_empty() {
        Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    } else {
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kopling_canvas::Use;

    fn link(id: &str, names: &[(&str, bool)]) -> Link {
        Link {
            id: id.into(),
            source: "a.ts".into(),
            target: "b.ts".into(),
            from: "a.ts".into(),
            to: "b.ts".into(),
            uses: names
                .iter()
                .map(|&(name, changed)| Use {
                    name: name.into(),
                    changed,
                    confirmed: true,
                    lines: vec![1],
                    called: false,
                    defined_at: None,
                    operation: None,
                })
                .collect(),
            added: Vec::new(),
            two_way: false,
        }
    }

    #[test]
    fn changed_only_drops_links_and_names_that_did_not_change() {
        let mut links = vec![
            link("same", &[("format", false)]),
            link("mixed", &[("format", false), ("total", true)]),
        ];
        changed_only(&mut links);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].id, "mixed");
        let names: Vec<&str> = links[0].uses.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["total"]);
    }
}
