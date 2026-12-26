//! Cards and boxes moved by hand, with the lock off: what moves along,
//! how far it may go, and new lines for the links whose cards moved,
//! with the layout crate's `route_line`. No GPUI.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use kopling_canvas::{Direction, Grouping, Link, NodeKind};
use kopling_layout::{Point, Taken, crosses, route_line};

use crate::world::{Drawn, Rect, Route, World, bounds, way};

/// How far each node was moved by hand, by its id, from where the layout
/// put it.
pub type Offsets = HashMap<String, (f32, f32)>;

/// Node `i` and every node inside it, `i` first. A box moves with all
/// it holds.
pub fn family(nodes: &[Drawn], i: usize) -> Vec<usize> {
    let mut inside = vec![false; nodes.len()];
    inside[i] = true;
    let mut out = vec![i];
    // A box comes before what it holds.
    for (j, n) in nodes.iter().enumerate().skip(i + 1) {
        if n.parent.is_some_and(|p| inside[p]) {
            inside[j] = true;
            out.push(j);
        }
    }
    out
}

/// How far node `i` may move of `(dx, dy)`: a node in a box stays inside
/// it, as React Flow's `extent: "parent"` keeps it. A top node goes
/// anywhere.
pub fn limit(nodes: &[Drawn], i: usize, (dx, dy): (f32, f32)) -> (f32, f32) {
    let Some(p) = nodes[i].parent else {
        return (dx, dy);
    };
    let (r, b) = (nodes[i].at, nodes[p].at);
    let x = dx.min(b.x + b.w - r.x - r.w).max(b.x - r.x);
    let y = dy.min(b.y + b.h - r.y - r.h).max(b.y - r.y);
    (x, y)
}

/// The topmost node at `(x, y)` on the canvas, to move: a card over the
/// box it sits in, an inner box over an outer one.
pub fn grab_at(nodes: &[Drawn], x: f32, y: f32) -> Option<usize> {
    nodes.iter().rposition(|n| n.at.contains(x, y))
}

/// `world` with the nodes in `ids` moved by `delta`, and new lines for
/// the links that need them. It shows at once, with no glide.
/// What moved goes last, so it draws over the cards it was dropped on,
/// as React Flow raises a node it drags.
pub fn moved(world: &World, ids: &[usize], (dx, dy): (f32, f32)) -> World {
    let mut next = world.clone();
    for &i in ids {
        let at = &mut next.nodes[i].at;
        at.x += dx;
        at.y += dy;
    }
    next.nodes = on_top(next.nodes, ids);
    next.bounds = bounds(&next.nodes);
    // Diff's lines run from row to row, with no routes.
    if next.grouping != Grouping::Diff
        && let Some(routes) = reroute(&next.nodes, &next.links, &next.routes, next.direction)
    {
        next.routes = routes;
    }
    next.still = true;
    next
}

/// `nodes` with those in `ids` (a node and what it holds) put last, in
/// their order. A box still comes before what it holds.
fn on_top(nodes: Vec<Drawn>, ids: &[usize]) -> Vec<Drawn> {
    let mut up = vec![false; nodes.len()];
    ids.iter().for_each(|&i| up[i] = true);
    let order: Vec<usize> = (0..nodes.len())
        .filter(|&i| !up[i])
        .chain(ids.iter().copied())
        .collect();
    let mut place = vec![0; nodes.len()];
    for (new, &old) in order.iter().enumerate() {
        place[old] = new;
    }
    let mut slots: Vec<Option<Drawn>> = nodes.into_iter().map(Some).collect();
    order
        .iter()
        .map(|&old| {
            let mut n = slots[old].take().expect("each node once");
            n.parent = n.parent.map(|p| place[p]);
            n
        })
        .collect()
}

/// A new layout with each node moved as far as `offsets` say, and new
/// lines for the links that need them. Nothing changes with no offsets.
pub fn with_offsets(mut world: World, offsets: &Offsets) -> World {
    if offsets.is_empty() {
        return world;
    }
    for n in &mut world.nodes {
        if let Some((dx, dy)) = offsets.get(&n.id) {
            n.at.x += dx;
            n.at.y += dy;
        }
    }
    world.bounds = bounds(&world.nodes);
    if world.grouping != Grouping::Diff
        && let Some(routes) = reroute(&world.nodes, &world.links, &world.routes, world.direction)
    {
        world.routes = routes;
    }
    world
}

/// How far each node in `world` is from `at`, where it should show: the
/// moves that keep moved nodes in place on a new layout.
pub fn offsets_to(world: &World, at: &HashMap<String, (f32, f32)>) -> Offsets {
    world
        .nodes
        .iter()
        .filter_map(|n| {
            let (x, y) = at.get(&n.id)?;
            Some((n.id.clone(), (x - n.at.x, y - n.at.y)))
        })
        .collect()
}

/// The cards and links a layout has, and which way they run, as one
/// number. A new layout with the
/// same ones keeps every card where it was, even if moved by hand.
pub fn shape(world: &World) -> u64 {
    let mut h = DefaultHasher::new();
    world.direction.hash(&mut h);
    for n in &world.nodes {
        n.id.hash(&mut h);
    }
    0u8.hash(&mut h);
    for l in &world.links {
        l.id.hash(&mut h);
    }
    h.finish()
}

fn rect(r: Rect) -> kopling_layout::Rect {
    kopling_layout::Rect {
        x: r.x as f64,
        y: r.y as f64,
        width: r.w as f64,
        height: r.h as f64,
    }
}

fn points(points: &[(f32, f32)]) -> Vec<Point> {
    points
        .iter()
        .map(|&(x, y)| Point {
            x: x as f64,
            y: y as f64,
        })
        .collect()
}

/// `line` with x and y swapped if it runs down.
fn turned(way: Direction, line: Vec<Point>) -> Vec<Point> {
    match way {
        Direction::Right => line,
        Direction::Down => line.into_iter().map(Point::turned).collect(),
    }
}

fn near(a: (f32, f32), b: Rect) -> bool {
    (a.0 - b.x).abs() < 0.5 && (a.1 - b.y).abs() < 0.5
}

/// New lines for links whose cards have moved since their line was drawn,
/// or that now run under a card moved into their way. Other lines keep
/// their path. `None` when nothing changed. `route_line` only runs left
/// to right, so lines that run down are drawn with x and y swapped.
pub fn reroute(
    nodes: &[Drawn],
    links: &[Link],
    routes: &HashMap<String, Route>,
    direction: Direction,
) -> Option<HashMap<String, Route>> {
    let by_id: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let cards: Vec<usize> = (0..nodes.len())
        .filter(|&i| {
            matches!(
                nodes[i].kind,
                NodeKind::File { .. } | NodeKind::Ghost { .. } | NodeKind::Server { .. }
            )
        })
        .collect();
    let boxes: Vec<kopling_layout::Rect> = nodes.iter().map(|n| rect(n.at)).collect();
    // A card and the boxes holding it.
    let chain = |mut i: usize, ids: &mut HashSet<usize>| loop {
        ids.insert(i);
        match nodes[i].parent {
            Some(p) => i = p,
            None => break,
        }
    };
    // The cards a link's line must go around: all but its own.
    let around = |s: usize, t: usize| {
        let mut ends = HashSet::new();
        chain(s, &mut ends);
        chain(t, &mut ends);
        cards
            .iter()
            .filter(|i| !ends.contains(i))
            .map(|&i| boxes[i])
            .collect::<Vec<_>>()
    };

    let mut next: Option<HashMap<String, Route>> = None;
    // Lines that still fit go down first, so new lines keep off them.
    // Those that run down apart, as they are swapped.
    let mut taken = HashMap::from([
        (Direction::Right, Taken::default()),
        (Direction::Down, Taken::default()),
    ]);
    let mut redo = Vec::new();
    for link in links {
        let (Some(&s), Some(&t)) = (
            by_id.get(link.source.as_str()),
            by_id.get(link.target.as_str()),
        ) else {
            continue;
        };
        let route = routes
            .get(&link.id)
            .filter(|r| near(r.from, nodes[s].at) && near(r.to, nodes[t].at));
        match route {
            Some(r) => {
                let line = points(&r.points);
                if around(s, t).iter().any(|b| crosses(&line, b)) {
                    redo.push((link, s, t));
                } else {
                    let way = way(direction, link);
                    let line = turned(way, line);
                    taken.entry(way).or_default().add(&line);
                }
            }
            None => redo.push((link, s, t)),
        }
    }
    for (link, s, t) in redo {
        let way = way(direction, link);
        let taken = taken.entry(way).or_default();
        let turn = |b: kopling_layout::Rect| match way {
            Direction::Right => b,
            Direction::Down => b.turned(),
        };
        let others: Vec<_> = around(s, t).into_iter().map(turn).collect();
        let line = route_line(turn(boxes[s]), turn(boxes[t]), &others, taken);
        let next = next.get_or_insert_with(|| routes.clone());
        match line {
            Some(line) => {
                taken.add(&line);
                let line = turned(way, line);
                let route = Route {
                    points: line.iter().map(|p| (p.x as f32, p.y as f32)).collect(),
                    from: (nodes[s].at.x, nodes[s].at.y),
                    to: (nodes[t].at.x, nodes[t].at.y),
                };
                next.insert(link.id.clone(), route);
            }
            None => {
                next.remove(&link.id);
            }
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use kopling_canvas::{Direction, Grouping, Link, NodeKind};

    use super::{family, grab_at, limit, moved, offsets_to, reroute, shape, with_offsets};
    use crate::cards::face::Face;
    use crate::world::{Drawn, Rect, Route, World};

    fn node(id: &str, x: f32, y: f32, parent: Option<usize>) -> Drawn {
        Drawn {
            id: id.to_string(),
            kind: NodeKind::File {
                path: id.to_string(),
                opened: false,
            },
            at: Rect {
                x,
                y,
                w: 240.0,
                h: 84.0,
            },
            parent,
            title: id.to_string().into(),
            face: Face::Repo { name: "".into() },
        }
    }

    fn dir(id: &str, at: Rect, parent: Option<usize>) -> Drawn {
        Drawn {
            kind: NodeKind::Dir {
                dir: id.to_string(),
                label: id.to_string(),
                depth: 0,
                root: false,
                count: 1,
            },
            at,
            ..node(id, 0.0, 0.0, parent)
        }
    }

    fn link(id: &str, source: &str, target: &str) -> Link {
        Link {
            id: id.to_string(),
            source: source.to_string(),
            target: target.to_string(),
            from: source.to_string(),
            to: target.to_string(),
            uses: Vec::new(),
            added: Vec::new(),
            two_way: false,
        }
    }

    fn route(points: &[(f32, f32)], from: (f32, f32), to: (f32, f32)) -> Route {
        Route {
            points: points.to_vec(),
            from,
            to,
        }
    }

    fn world(nodes: Vec<Drawn>, links: Vec<Link>, routes: HashMap<String, Route>) -> World {
        World {
            bounds: crate::world::bounds(&nodes),
            nodes,
            links,
            routes,
            grouping: Grouping::Flow,
            direction: Direction::Right,
            still: false,
            code: Default::default(),
            row_lines: Vec::new(),
        }
    }

    /// Whether a stretch of the line passes through the inside of `r`.
    fn hits(points: &[(f32, f32)], r: Rect) -> bool {
        points.windows(2).any(|p| {
            let ((ax, ay), (bx, by)) = (p[0], p[1]);
            (0..=100).any(|n| {
                let t = n as f32 / 100.0;
                let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
                x > r.x && x < r.x + r.w && y > r.y && y < r.y + r.h
            })
        })
    }

    fn straight() -> HashMap<String, Route> {
        [(
            "l".to_string(),
            route(&[(240.0, 42.0), (400.0, 42.0)], (0.0, 0.0), (400.0, 0.0)),
        )]
        .into()
    }

    // Rerouting the lines of moved cards.

    #[test]
    fn keeps_routes_whose_cards_have_not_moved() {
        let nodes = [node("a", 0.0, 0.0, None), node("b", 400.0, 0.0, None)];
        assert_eq!(
            reroute(
                &nodes,
                &[link("l", "a", "b")],
                &straight(),
                Direction::Right
            ),
            None
        );
    }

    #[test]
    fn draws_a_new_line_when_a_card_moved() {
        // Regression: a dropped card's links turned into plain curves.
        let nodes = [node("a", 0.0, 0.0, None), node("b", 400.0, 300.0, None)];
        let next = reroute(
            &nodes,
            &[link("l", "a", "b")],
            &straight(),
            Direction::Right,
        )
        .expect("new lines");
        let line = &next["l"];
        assert_eq!(line.points.last(), Some(&(400.0, 342.0)));
        assert_eq!(line.to, (400.0, 300.0));
    }

    #[test]
    fn draws_a_new_line_when_a_card_moved_into_its_way() {
        let nodes = [
            node("a", 0.0, 0.0, None),
            node("b", 800.0, 0.0, None),
            node("c", 400.0, 0.0, None),
        ];
        let routes = [(
            "l".to_string(),
            route(&[(240.0, 42.0), (800.0, 42.0)], (0.0, 0.0), (800.0, 0.0)),
        )]
        .into();
        let next =
            reroute(&nodes, &[link("l", "a", "b")], &routes, Direction::Right).expect("new lines");
        assert!(!hits(&next["l"].points, nodes[2].at), "{:?}", next["l"]);
    }

    #[test]
    fn draws_lines_that_have_no_route_yet() {
        let nodes = [node("a", 0.0, 0.0, None), node("b", 400.0, 0.0, None)];
        let next = reroute(
            &nodes,
            &[link("l", "a", "b")],
            &HashMap::new(),
            Direction::Right,
        )
        .expect("new lines");
        assert!(next["l"].points.len() >= 2);
    }

    #[test]
    fn a_line_that_runs_down_goes_from_bottom_to_top_around_cards() {
        let nodes = [
            node("a", 0.0, 0.0, None),
            node("b", 0.0, 600.0, None),
            node("c", 0.0, 300.0, None),
        ];
        let next = reroute(
            &nodes,
            &[link("l", "a", "b")],
            &HashMap::new(),
            Direction::Down,
        )
        .expect("new lines");
        let line = &next["l"].points;
        assert_eq!(line.first(), Some(&(120.0, 84.0)));
        assert_eq!(line.last(), Some(&(120.0, 600.0)));
        assert!(!hits(line, nodes[2].at), "{line:?}");
        // It keeps its path until a card moves.
        assert_eq!(
            reroute(&nodes, &[link("l", "a", "b")], &next, Direction::Down),
            None
        );
    }

    // And the app's own.

    #[test]
    fn lines_run_inside_boxes() {
        // A box is no card: a line goes into it to reach its card.
        let holder = dir(
            "d",
            Rect {
                x: 380.0,
                y: -40.0,
                w: 300.0,
                h: 200.0,
            },
            None,
        );
        let nodes = [
            holder,
            node("a", 0.0, 0.0, None),
            node("b", 400.0, 0.0, Some(0)),
        ];
        let next = reroute(
            &nodes,
            &[link("l", "a", "b")],
            &HashMap::new(),
            Direction::Right,
        )
        .expect("new lines");
        assert_eq!(
            next["l"].points,
            [(240.0, 42.0), (400.0, 42.0)],
            "straight in"
        );
    }

    #[test]
    fn a_box_moves_with_all_it_holds() {
        let outer = Rect {
            x: 0.0,
            y: 0.0,
            w: 1000.0,
            h: 600.0,
        };
        let inner = Rect {
            x: 20.0,
            y: 40.0,
            w: 400.0,
            h: 200.0,
        };
        let nodes = [
            dir("outer", outer, None),
            dir("inner", inner, Some(0)),
            node("a", 40.0, 80.0, Some(1)),
            node("b", 600.0, 80.0, Some(0)),
            node("c", 2000.0, 0.0, None),
        ];
        assert_eq!(family(&nodes, 0), [0, 1, 2, 3]);
        assert_eq!(family(&nodes, 1), [1, 2]);
        assert_eq!(family(&nodes, 2), [2]);
        assert_eq!(family(&nodes, 4), [4]);
    }

    #[test]
    fn a_card_stays_inside_its_box() {
        let nodes = [
            dir(
                "d",
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 400.0,
                    h: 200.0,
                },
                None,
            ),
            node("a", 40.0, 60.0, Some(0)),
        ];
        assert_eq!(limit(&nodes, 1, (10.0, 10.0)), (10.0, 10.0));
        assert_eq!(limit(&nodes, 1, (500.0, 500.0)), (120.0, 56.0));
        assert_eq!(limit(&nodes, 1, (-500.0, -500.0)), (-40.0, -60.0));
        // A top box goes anywhere.
        assert_eq!(limit(&nodes, 0, (-500.0, 900.0)), (-500.0, 900.0));
    }

    #[test]
    fn grabs_the_card_over_its_box() {
        let nodes = [
            dir(
                "d",
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 400.0,
                    h: 200.0,
                },
                None,
            ),
            node("a", 40.0, 60.0, Some(0)),
        ];
        assert_eq!(grab_at(&nodes, 50.0, 70.0), Some(1));
        assert_eq!(grab_at(&nodes, 10.0, 10.0), Some(0));
        assert_eq!(grab_at(&nodes, 500.0, 10.0), None);
    }

    #[test]
    fn a_moved_box_takes_its_cards_and_their_lines() {
        let nodes = vec![
            dir(
                "d",
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 300.0,
                    h: 140.0,
                },
                None,
            ),
            node("a", 20.0, 40.0, Some(0)),
            node("b", 600.0, 40.0, None),
        ];
        let routes = [(
            "l".to_string(),
            route(&[(260.0, 82.0), (600.0, 82.0)], (20.0, 40.0), (600.0, 40.0)),
        )]
        .into();
        let w = world(nodes, vec![link("l", "a", "b")], routes);
        let next = moved(&w, &[0, 1], (0.0, 300.0));
        assert!(next.still);
        // What moved goes on top, its box still first.
        let ids: Vec<_> = next.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["b", "d", "a"]);
        assert_eq!(next.nodes[2].parent, Some(1));
        assert_eq!(next.nodes[2].at.y, 340.0);
        assert_eq!(next.bounds.h, 400.0);
        let line = &next.routes["l"];
        assert_eq!(line.points.first(), Some(&(260.0, 382.0)));
        assert_eq!(line.points.last(), Some(&(600.0, 82.0)));
    }

    #[test]
    fn a_new_layout_of_the_same_cards_keeps_them_where_they_were_moved() {
        let w = world(
            vec![node("a", 0.0, 0.0, None), node("b", 400.0, 0.0, None)],
            vec![link("l", "a", "b")],
            straight(),
        );
        let before = shape(&w);
        let offsets = [("b".to_string(), (0.0, 300.0))].into();
        let next = with_offsets(w, &offsets);
        assert_eq!(shape(&next), before);
        assert_eq!(next.nodes[1].at.y, 300.0);
        assert_eq!(next.routes["l"].points.last(), Some(&(400.0, 342.0)));
        // Another card makes another shape.
        let more = world(
            vec![node("a", 0.0, 0.0, None), node("c", 400.0, 0.0, None)],
            vec![link("l", "a", "c")],
            HashMap::new(),
        );
        assert_ne!(shape(&more), before);
    }

    #[test]
    fn moves_carry_over_to_a_layout_with_more_cards() {
        // The checked graph adds a card, and the layout moves `b` down.
        let w = world(
            vec![
                node("a", 0.0, 0.0, None),
                node("c", 0.0, 120.0, None),
                node("b", 400.0, 120.0, None),
            ],
            vec![link("l", "a", "b")],
            HashMap::new(),
        );
        let at = [("b".to_string(), (400.0, 500.0))].into();
        let offsets = offsets_to(&w, &at);
        assert_eq!(offsets, [("b".to_string(), (0.0, 380.0))].into());
        let next = with_offsets(w, &offsets);
        assert_eq!((next.nodes[2].at.x, next.nodes[2].at.y), (400.0, 500.0));
    }
}
