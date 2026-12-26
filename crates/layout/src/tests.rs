use super::*;

fn card(id: &str) -> Node {
    Node {
        id: id.into(),
        width: 240.0,
        height: 84.0,
        ..Node::default()
    }
}

fn boxed(id: &str, children: Vec<Node>) -> Node {
    let padding = Padding {
        top: 40.0,
        left: 16.0,
        bottom: 16.0,
        right: 16.0,
    };
    Node {
        id: id.into(),
        padding,
        children,
        ..Node::default()
    }
}

fn edge(source: &str, target: &str) -> Edge {
    Edge {
        id: format!("{source}->{target}"),
        source: source.into(),
        target: target.into(),
        hidden: false,
    }
}

fn graph(children: Vec<Node>, edges: Vec<Edge>) -> Graph {
    Graph {
        children,
        edges,
        spacing: Spacing::default(),
        direction: Direction::Right,
    }
}

fn at<'a>(layout: &'a Layout, id: &str) -> &'a Placed {
    layout
        .nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

/// Where a node sits from the top left of the canvas.
fn absolute(layout: &Layout, g: &Graph, id: &str) -> (f64, f64) {
    fn path<'a>(nodes: &'a [Node], id: &str, out: &mut Vec<&'a str>) -> bool {
        for n in nodes {
            out.push(&n.id);
            if n.id == id || path(&n.children, id, out) {
                return true;
            }
            out.pop();
        }
        false
    }
    let mut ids = Vec::new();
    assert!(path(&g.children, id, &mut ids));
    ids.iter().fold((0.0, 0.0), |(x, y), i| {
        (x + at(layout, i).x, y + at(layout, i).y)
    })
}

#[test]
fn a_link_points_right_and_runs_straight() {
    let g = graph(vec![card("b"), card("a")], vec![edge("a", "b")]);
    let l = layout(&g);
    let (a, b) = (at(&l, "a"), at(&l, "b"));
    assert!(b.x >= a.x + a.width + 160.0, "{a:?} {b:?}");
    assert_eq!(a.y, b.y);
}

#[test]
fn a_narrow_card_lines_up_with_a_wide_box_in_its_column() {
    let wide = boxed("wide", vec![card("w1"), card("w2")]);
    let g = graph(
        vec![card("a"), wide, card("narrow")],
        vec![edge("a", "w1"), edge("a", "narrow"), edge("w1", "w2")],
    );
    let l = layout(&g);
    assert_eq!(at(&l, "narrow").x, at(&l, "wide").x);
}

#[test]
fn each_link_gets_a_line_from_card_to_card_but_a_hidden_one() {
    let mut hidden = edge("a", "c");
    hidden.hidden = true;
    let g = graph(
        vec![card("a"), boxed("box", vec![card("b")]), card("c")],
        vec![edge("a", "b"), hidden],
    );
    let l = layout(&g);
    assert_eq!(l.lines.len(), 1);
    let line = &l.lines[0];
    assert_eq!(line.id, "a->b");
    let (a, b) = (absolute(&l, &g, "a"), absolute(&l, &g, "b"));
    let (first, last) = (line.points[0], line.points[line.points.len() - 1]);
    assert_eq!((first.x, first.y), (a.0 + 240.0, a.1 + 42.0));
    assert_eq!((last.x, last.y), (b.0, b.1 + 42.0));
}

fn line<'a>(l: &'a Layout, id: &str) -> &'a [Point] {
    &l.lines
        .iter()
        .find(|line| line.id == id)
        .unwrap_or_else(|| panic!("no line {id}"))
        .points
}

/// Whether any stretch of `points` runs through the inside of a card.
fn through(points: &[Point], l: &Layout, g: &Graph, card: &str) -> bool {
    let (x, y) = absolute(l, g, card);
    let (w, h) = (at(l, card).width, at(l, card).height);
    points.windows(2).any(|p| {
        let (a, b) = (p[0], p[1]);
        let (lo_x, hi_x, lo_y, hi_y) = (a.x.min(b.x), a.x.max(b.x), a.y.min(b.y), a.y.max(b.y));
        lo_x < x + w - 1.0 && hi_x > x + 1.0 && lo_y < y + h - 1.0 && hi_y > y + 1.0
    })
}

#[test]
fn a_long_line_turns_only_between_columns() {
    // a → b → c, and a → c past b's column.
    let g = graph(
        vec![card("a"), card("b"), card("c"), card("d")],
        vec![
            edge("a", "b"),
            edge("b", "c"),
            edge("a", "c"),
            edge("d", "b"),
        ],
    );
    let l = layout(&g);
    let points = line(&l, "a->c");
    for p in points.windows(2).filter(|p| p[0].x == p[1].x) {
        for card in ["a", "b", "c", "d"] {
            let (x, w) = (absolute(&l, &g, card).0, at(&l, card).width);
            assert!(
                p[0].x <= x || p[0].x >= x + w,
                "turns inside {card}'s column: {points:?}"
            );
        }
    }
    assert!(!through(points, &l, &g, "b"), "{points:?}");
}

#[test]
fn a_line_that_points_back_goes_round_and_into_the_left_side() {
    let g = graph(
        vec![card("a"), card("b"), card("c")],
        vec![edge("a", "b"), edge("b", "c"), edge("c", "a")],
    );
    let l = layout(&g);
    let points = line(&l, "c->a");
    let (a, c) = (absolute(&l, &g, "a"), absolute(&l, &g, "c"));
    assert_eq!((points[0].x, points[0].y), (c.0 + 240.0, c.1 + 42.0));
    let end = points[points.len() - 1];
    assert_eq!((end.x, end.y), (a.0, a.1 + 42.0));
    // It leaves to the right, and comes in from the left.
    assert!(
        points[1].x > points[0].x && points[points.len() - 2].x < end.x,
        "{points:?}"
    );
    for card in ["a", "b", "c"] {
        assert!(!through(points, &l, &g, card), "{points:?}");
    }
}

#[test]
fn lines_into_the_same_card_share_a_lane() {
    let g = graph(
        vec![card("a"), card("b"), card("c")],
        vec![edge("a", "c"), edge("b", "c")],
    );
    let l = layout(&g);
    let lane = |id: &str| {
        line(&l, id)
            .windows(2)
            .find(|p| p[0].x == p[1].x)
            .map(|p| p[0].x)
    };
    let (a, b) = (lane("a->c"), lane("b->c"));
    assert!(a.is_some() || b.is_some());
    if let (Some(a), Some(b)) = (a, b) {
        assert_eq!(a, b);
    }
}

#[test]
fn a_circle_still_lays_out() {
    let g = graph(
        vec![card("a"), card("b"), card("c")],
        vec![edge("a", "b"), edge("b", "c"), edge("c", "a")],
    );
    let l = layout(&g);
    assert!(at(&l, "a").x < at(&l, "b").x && at(&l, "b").x < at(&l, "c").x);
}

#[test]
fn cards_in_a_column_dont_overlap() {
    let g = graph(
        vec![card("a"), card("b"), card("c"), card("d")],
        vec![edge("a", "d"), edge("b", "d"), edge("c", "d")],
    );
    let l = layout(&g);
    let mut ys: Vec<f64> = ["a", "b", "c"].iter().map(|id| at(&l, id).y).collect();
    ys.sort_by(f64::total_cmp);
    for pair in ys.windows(2) {
        assert!(pair[1] - pair[0] >= 84.0 + 32.0, "{ys:?}");
    }
}

#[test]
fn cards_with_no_links_pack_in_rows_in_order() {
    let ids = ["a", "b", "c", "d", "e", "f"];
    let g = graph(ids.iter().map(|id| card(id)).collect(), vec![]);
    let l = layout(&g);
    let (a, b) = (at(&l, "a"), at(&l, "b"));
    // Side by side, then on to the next row.
    assert!(a.y == b.y && a.x + 240.0 + 32.0 == b.x, "{l:?}");
    assert!(at(&l, "f").y > a.y, "{l:?}");
    // About a screen's shape, not one long row or column.
    assert!(l.width > l.height && l.width < 4.0 * l.height, "{l:?}");
}

#[test]
fn a_wide_card_doesnt_push_an_unlinked_group_aside() {
    // "wide" has no links. e → f is not linked to it.
    let wide = Node {
        id: "wide".into(),
        width: 2000.0,
        height: 84.0,
        ..Node::default()
    };
    let g = graph(vec![wide, card("e"), card("f")], vec![edge("e", "f")]);
    let l = layout(&g);
    // f sits right after e, not past the end of "wide".
    assert_eq!(at(&l, "f").x, at(&l, "e").x + 240.0 + 160.0, "{l:?}");
}

#[test]
fn groups_with_lines_through_the_sides_start_and_end_their_rows() {
    // In the box: "in" has a line from the left, "out" one to the right,
    // and cards with no links sit around them in the input.
    let free = ["p", "q", "r", "s", "t", "u", "v", "w", "x", "y"];
    for order in [
        [
            "p", "in", "q", "out", "r", "s", "t", "u", "v", "w", "x", "y",
        ],
        [
            "in", "out", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y",
        ],
    ] {
        let g = graph(
            vec![
                card("from"),
                boxed("box", order.map(card).to_vec()),
                card("to"),
            ],
            vec![edge("from", "in"), edge("out", "to")],
        );
        let l = layout(&g);
        assert_eq!(at(&l, "in").x, 16.0, "{order:?}: {l:?}");
        for id in order
            .iter()
            .filter(|&&id| id != "out" && at(&l, id).y == at(&l, "out").y)
        {
            assert!(
                at(&l, id).x < at(&l, "out").x,
                "{order:?}: {id} right of out: {l:?}"
            );
        }
        for card in free {
            for id in ["from->in", "out->to"] {
                assert!(
                    !through(line(&l, id), &l, &g, card),
                    "{order:?}: {id} through {card}"
                );
            }
        }
    }
}

#[test]
fn a_line_in_a_group_lower_down_turns_between_its_own_columns() {
    let g = graph(
        vec![card("a"), card("b"), card("c"), card("d"), card("e")],
        vec![edge("a", "b"), edge("b", "c"), edge("d", "e")],
    );
    let l = layout(&g);
    let points = line(&l, "d->e");
    let (d, e) = (absolute(&l, &g, "d"), absolute(&l, &g, "e"));
    assert_eq!((points[0].x, points[0].y), (d.0 + 240.0, d.1 + 42.0));
    let end = points[points.len() - 1];
    assert_eq!((end.x, end.y), (e.0, e.1 + 42.0));
    for p in points {
        assert!(p.x >= d.0 + 240.0 && p.x <= e.0, "{points:?}");
    }
}

#[test]
fn a_box_holds_its_cards_inside_its_padding() {
    let g = graph(
        vec![boxed("box", vec![card("a"), card("b")])],
        vec![edge("a", "b")],
    );
    let l = layout(&g);
    let bx = at(&l, "box");
    for id in ["a", "b"] {
        let c = at(&l, id);
        assert!(c.x >= 16.0 && c.y >= 40.0, "{c:?}");
        assert!(
            c.x + c.width <= bx.width - 16.0 && c.y + c.height <= bx.height - 16.0,
            "{c:?} in {bx:?}"
        );
    }
}

#[test]
fn a_box_is_at_least_its_least_size() {
    let mut opened = boxed(
        "open",
        vec![Node {
            id: "fn".into(),
            width: 10.0,
            height: 10.0,
            ..Node::default()
        }],
    );
    (opened.width, opened.height) = (240.0, 84.0);
    let l = layout(&graph(vec![opened], vec![]));
    assert_eq!((at(&l, "open").width, at(&l, "open").height), (240.0, 84.0));
}

#[test]
fn a_link_between_boxes_puts_the_boxes_in_order() {
    let g = graph(
        vec![
            boxed("right", vec![card("b")]),
            boxed("left", vec![card("a")]),
        ],
        vec![edge("a", "b")],
    );
    let l = layout(&g);
    assert!(
        at(&l, "left").x + at(&l, "left").width < at(&l, "right").x,
        "{:?}",
        l.nodes
    );
}

#[test]
fn a_card_with_links_out_of_its_box_sits_on_the_right() {
    // Inside: x → y → z and x → out. Outside: out → far, twice.
    let g = graph(
        vec![
            boxed("box", vec![card("x"), card("y"), card("z"), card("out")]),
            card("far"),
            card("far2"),
        ],
        vec![
            edge("x", "y"),
            edge("y", "z"),
            edge("x", "out"),
            edge("out", "far"),
            edge("out", "far2"),
        ],
    );
    let l = layout(&g);
    assert_eq!(at(&l, "out").x, at(&l, "z").x);
}

#[test]
fn a_link_into_its_own_box_is_left_out() {
    let g = graph(
        vec![boxed("box", vec![card("a")])],
        vec![edge("box", "a"), edge("a", "gone")],
    );
    let l = layout(&g);
    assert_eq!(l.nodes.len(), 2);
}

#[test]
fn nested_cards_line_up_across_boxes() {
    let g = graph(
        vec![
            boxed("left", vec![card("a")]),
            boxed("right", vec![card("b")]),
        ],
        vec![edge("a", "b")],
    );
    let l = layout(&g);
    assert_eq!(absolute(&l, &g, "a").1, absolute(&l, &g, "b").1);
}

#[test]
fn lists_every_box_before_what_it_holds() {
    let g = graph(
        vec![boxed("outer", vec![boxed("inner", vec![card("a")])])],
        vec![],
    );
    let l = layout(&g);
    let ids: Vec<&str> = l.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["outer", "inner", "a"]);
}

#[test]
fn reads_elk_style_json() {
    let g: Graph = serde_json::from_str(
        r#"{"children":[{"id":"a","width":240,"height":84},{"id":"b","width":240,"height":84}],
            "edges":[{"id":"e","source":"a","target":"b"}]}"#,
    )
    .unwrap();
    assert_eq!(layout(&g).nodes.len(), 2);
}

/// How big a card shows when the whole canvas fits a 1400 × 780 window.
fn at_fit(l: &Layout) -> f64 {
    (1400.0 / l.width).min(780.0 / l.height)
}

#[test]
fn real_changes_fit_the_window_at_least_as_big_as_before() {
    // Commits from this repo, as the canvas sends them, and how big their
    // cards showed at fit when the groups were first packed.
    for (name, json, least) in [
        (
            "github-login",
            include_str!("../fixtures/github-login.json"),
            0.64,
        ),
        ("settings", include_str!("../fixtures/settings.json"), 0.62),
        ("copilot", include_str!("../fixtures/copilot.json"), 0.43),
        (
            "agent-summary",
            include_str!("../fixtures/agent-summary.json"),
            0.09,
        ),
    ] {
        let g: Graph = serde_json::from_str(json).unwrap();
        let fit = at_fit(&layout(&g));
        assert!(fit >= least, "{name}: {fit:.3} at fit, was {least}");
    }
}

#[test]
fn lines_to_different_cards_dont_run_together() {
    // a → x and a → y, with x and y in a box behind a column: "t" uses x,
    // so it sits before the box, and both lines have to pass it. They
    // pass it apart, not as one line that splits later.
    let g = graph(
        vec![
            card("a"),
            boxed(
                "outer",
                vec![card("t"), boxed("inner", vec![card("x"), card("y")])],
            ),
        ],
        vec![edge("a", "x"), edge("a", "y"), edge("t", "x")],
    );
    let l = layout(&g);
    let (t, width) = (absolute(&l, &g, "t").0, at(&l, "t").width);
    let past = |id: &str| {
        let points = line(&l, id);
        points
            .windows(2)
            .find(|p| p[0].y == p[1].y && p[0].x <= t && p[1].x >= t + width)
            .map(|p| p[0].y)
            .unwrap_or_else(|| panic!("{id} doesn't pass t: {points:?}"))
    };
    assert_ne!(past("a->x"), past("a->y"));
}

#[test]
fn down_runs_top_to_bottom_with_upright_line_ends() {
    let mut g = graph(
        vec![boxed("in", vec![card("a")]), card("b"), card("c")],
        vec![edge("a", "b"), edge("a", "c")],
    );
    g.direction = Direction::Down;
    let l = layout(&g);
    let size = |id| (at(&l, id).width, at(&l, id).height);
    assert_eq!(size("a"), (240.0, 84.0));
    // The box's title keeps its room on top.
    assert_eq!((at(&l, "a").x, at(&l, "a").y), (16.0, 40.0));
    assert_eq!(size("in"), (272.0, 140.0));
    let (a, b, c) = (
        absolute(&l, &g, "a"),
        absolute(&l, &g, "b"),
        absolute(&l, &g, "c"),
    );
    assert!(b.1 > a.1 + 84.0);
    assert_eq!(b.1, c.1, "one row");
    assert!((b.0 - c.0).abs() >= 240.0, "side by side");
    assert_eq!(l.lines.len(), 2);
    for (line, to) in l.lines.iter().zip([b, c]) {
        let (first, last) = (line.points[0], *line.points.last().unwrap());
        assert_eq!((first.x, first.y), (a.0 + 120.0, a.1 + 84.0));
        assert_eq!((last.x, last.y), (to.0 + 120.0, to.1));
    }
}

#[test]
fn down_packs_groups_to_a_screens_shape() {
    let cards = (0..24).map(|i| card(&i.to_string())).collect();
    let mut g = graph(cards, vec![]);
    g.direction = Direction::Down;
    let l = layout(&g);
    let shape = l.width / l.height;
    assert!((1.0..3.0).contains(&shape), "{} x {}", l.width, l.height);
}
