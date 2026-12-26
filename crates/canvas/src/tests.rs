use std::collections::HashMap;

use serde::Deserialize;

use super::*;

/// A modified file at `path`.
pub(crate) fn file(path: &str) -> File {
    File {
        status: "modified".into(),
        old_path: Some(path.into()),
        new_path: Some(path.into()),
        additions: 1,
        ..Default::default()
    }
}

pub(crate) fn symbol(name: &str, change: SymbolChange, start_line: u32, end_line: u32) -> Symbol {
    Symbol {
        name: name.into(),
        change,
        start_line,
        end_line,
        used_elsewhere: Vec::new(),
    }
}

/// A link from `from` to `to`, using each name once.
pub(crate) fn edge(from: &str, to: &str, names: &[&str]) -> Edge {
    Edge {
        from: from.into(),
        to: to.into(),
        uses: names
            .iter()
            .map(|name| Use {
                name: name.to_string(),
                changed: true,
                confirmed: true,
                lines: vec![1],
                called: true,
                defined_at: Some(1),
                operation: None,
            })
            .collect(),
    }
}

fn repo(key: &str) -> Repo {
    Repo {
        repo: "/code/shop".into(),
        root: "/code/shop".into(),
        key: key.into(),
    }
}

fn shop_files() -> Vec<File> {
    let mut test = file("tests/layout.test.ts");
    test.tests = Some("ui/src/canvas/layout.ts".into());
    vec![
        file("README.md"),
        file("ui/src/canvas/layout.ts"),
        file("crates/graph/src/lib.rs"),
        file("crates/server/src/api.rs"),
        test,
    ]
}

/// Lays out `files` and returns the nodes by id, and in order.
fn lay(
    grouping: Grouping,
    repos: Vec<Repo>,
    files: Vec<File>,
) -> (HashMap<String, CanvasNode>, Vec<String>) {
    let graph = Workspace {
        repos,
        files,
        edges: vec![edge(
            "crates/server/src/api.rs",
            "crates/graph/src/lib.rs",
            &["helper"],
        )],
        ..Default::default()
    };
    let options = Options {
        show_generated: true,
        show_tests: true,
        show_outside: false,
        grouping,
    };
    let canvas = lay_out(&build_view(&graph, options).input(Vec::new(), Vec::new()));
    let order = canvas.nodes.iter().map(|n| n.id.clone()).collect();
    (
        canvas
            .nodes
            .into_iter()
            .map(|n| (n.id.clone(), n))
            .collect(),
        order,
    )
}

fn parent<'a>(nodes: &'a HashMap<String, CanvasNode>, id: &str) -> Option<&'a str> {
    nodes[id].parent.as_deref()
}

fn dir_label(nodes: &HashMap<String, CanvasNode>, id: &str) -> (String, usize, bool) {
    match &nodes[id].kind {
        NodeKind::Dir {
            label, depth, root, ..
        } => (label.clone(), *depth, *root),
        other => panic!("{id} is not a box: {other:?}"),
    }
}

#[test]
fn nests_folder_boxes_from_the_repo_root_down() {
    let (nodes, _) = lay(Grouping::Folder, vec![repo("")], shop_files());
    assert_eq!(dir_label(&nodes, "dir:"), ("shop".into(), 0, true));
    assert_eq!(parent(&nodes, "file:README.md"), Some("dir:"));
    assert_eq!(parent(&nodes, "dir:crates"), Some("dir:"));
    assert_eq!(
        dir_label(&nodes, "dir:crates/graph/src"),
        ("graph/src".into(), 2, false)
    );
    assert_eq!(
        parent(&nodes, "file:crates/graph/src/lib.rs"),
        Some("dir:crates/graph/src")
    );
    assert_eq!(parent(&nodes, "dir:crates/graph/src"), Some("dir:crates"));
    assert_eq!(
        dir_label(&nodes, "dir:ui/src/canvas"),
        ("ui/src/canvas".into(), 1, false)
    );
}

#[test]
fn puts_a_test_in_its_own_folder() {
    let (nodes, _) = lay(Grouping::Folder, vec![repo("")], shop_files());
    assert_eq!(
        parent(&nodes, "file:tests/layout.test.ts"),
        Some("dir:tests")
    );
}

#[test]
fn lists_every_box_before_what_it_holds() {
    let (nodes, order) = lay(Grouping::Folder, vec![repo("")], shop_files());
    for (i, id) in order.iter().enumerate() {
        if let Some(p) = &nodes[id].parent {
            assert!(
                order.iter().position(|o| o == p).unwrap() < i,
                "{id} before {p}"
            );
        }
    }
}

#[test]
fn uses_the_repo_box_as_the_root_with_several_repos() {
    let files = vec![
        file("web/README.md"),
        file("web/src/app/a.ts"),
        file("api/main.go"),
    ];
    let (nodes, _) = lay(Grouping::Folder, vec![repo("web"), repo("api")], files);
    assert!(!nodes.contains_key("dir:web"));
    assert_eq!(parent(&nodes, "file:web/README.md"), Some("repo:web"));
    assert_eq!(parent(&nodes, "dir:web/src/app"), Some("repo:web"));
    assert_eq!(
        dir_label(&nodes, "dir:web/src/app"),
        ("src/app".into(), 1, false)
    );
    assert_eq!(nodes["repo:api"].kind, NodeKind::Repo { index: 1 });
}

#[test]
fn flow_puts_cards_on_the_canvas_with_lone_ones_last() {
    let (nodes, order) = lay(Grouping::Flow, vec![repo("")], shop_files());
    assert!(nodes.values().all(|n| n.parent.is_none()));
    assert_eq!(
        order,
        [
            "file:ui/src/canvas/layout.ts",
            "file:crates/graph/src/lib.rs",
            "file:crates/server/src/api.rs",
            "file:tests/layout.test.ts",
            "file:README.md",
        ]
    );
}

#[test]
fn flow_keeps_cards_with_no_link_together() {
    // One file using eight makes a tall group. The cards with no link
    // used to fill the row beside it, then trail off below it.
    let used: Vec<String> = (0..8).map(|i| format!("lib/u{i}.ts")).collect();
    let lone: Vec<String> = (0..8).map(|i| format!("docs/d{i}.md")).collect();
    let files = std::iter::once("main.ts".to_string())
        .chain(used.iter().cloned())
        .chain(lone.iter().cloned())
        .map(|p| file(&p))
        .collect();
    let graph = Workspace {
        repos: vec![repo("")],
        files,
        edges: used.iter().map(|u| edge("main.ts", u, &["x"])).collect(),
        ..Default::default()
    };
    let options = Options {
        grouping: Grouping::Flow,
        ..Options::default()
    };
    let canvas = lay_out(&build_view(&graph, options).input(Vec::new(), Vec::new()));
    let at = |p: &str| canvas.nodes.iter().find(|n| n.id == file_id(p)).unwrap();
    let cards: Vec<_> = lone.iter().map(|p| at(p)).collect();
    let left = cards.iter().map(|n| n.x).fold(f64::MAX, f64::min);
    let top = cards.iter().map(|n| n.y).fold(f64::MAX, f64::min);
    let right = cards.iter().map(|n| n.x + n.width).fold(0.0, f64::max);
    let bottom = cards.iter().map(|n| n.y + n.height).fold(0.0, f64::max);
    for p in used.iter().map(String::as_str).chain(["main.ts"]) {
        let n = at(p);
        let apart = n.x + n.width <= left || n.x >= right || n.y + n.height <= top || n.y >= bottom;
        assert!(apart, "{p} sits among the cards with no link");
    }
    assert!(canvas.nodes.iter().all(|n| n.parent.is_none()));
}

#[test]
fn diff_sizes_cards_by_their_rows_and_has_no_boxes() {
    let graph = Workspace {
        repos: vec![repo("")],
        files: shop_files(),
        ..Default::default()
    };
    let options = Options {
        grouping: Grouping::Diff,
        ..Options::default()
    };
    let mut input = build_view(&graph, options).input(vec!["README.md".into()], Vec::new());
    input.rows = vec![("README.md".into(), 10)];
    input.wide = vec!["ui/src/canvas/layout.ts".into()];
    let canvas = lay_out(&input);
    let at = |p: &str| canvas.nodes.iter().find(|n| n.id == file_id(p)).unwrap();
    assert!(canvas.nodes.iter().all(|n| n.parent.is_none()));
    assert_eq!(at("README.md").width, DIFF_WIDTH);
    // Its blame column showing makes a card wider.
    assert_eq!(
        at("ui/src/canvas/layout.ts").width,
        DIFF_WIDTH + DIFF_BLAME_WIDTH
    );
    assert_eq!(at("README.md").height, diff_height(10));
    assert_eq!(at("ui/src/canvas/layout.ts").height, diff_height(0));
    // Opened or not, a card in Diff shows code, not functions.
    let NodeKind::File { opened, .. } = at("README.md").kind else {
        panic!("not a file");
    };
    assert!(!opened);
}

#[test]
fn diff_joins_cards_not_functions() {
    let mut lib = file("lib.ts");
    lib.symbols = vec![symbol("helper", SymbolChange::Added, 1, 10)];
    let graph = Workspace {
        repos: vec![repo("")],
        files: vec![file("main.ts"), lib],
        edges: vec![edge("main.ts", "lib.ts", &["helper"])],
        ..Default::default()
    };
    let options = Options {
        grouping: Grouping::Diff,
        ..Options::default()
    };
    let input = build_view(&graph, options).input(vec!["lib.ts".into()], Vec::new());
    let canvas = lay_out(&input);
    assert!(
        canvas
            .nodes
            .iter()
            .all(|n| !matches!(n.kind, NodeKind::Symbol { .. }))
    );
    assert_eq!(canvas.links[0].source, file_id("main.ts"));
    assert_eq!(canvas.links[0].target, file_id("lib.ts"));
    // The UI draws the lines from row to row: the layout routes none.
    assert!(canvas.routes.is_empty());
}

#[test]
fn flow_keeps_repo_boxes_and_nothing_else() {
    let files = vec![file("web/src/app/a.ts"), file("api/main.go")];
    let (nodes, _) = lay(Grouping::Flow, vec![repo("web"), repo("api")], files);
    assert_eq!(nodes.len(), 4);
    assert_eq!(parent(&nodes, "file:web/src/app/a.ts"), Some("repo:web"));
    assert_eq!(parent(&nodes, "file:api/main.go"), Some("repo:api"));
}

#[test]
fn opened_files_hold_their_functions_and_links_join_them() {
    let mut lib = file("lib.ts");
    lib.symbols = vec![symbol("helper", SymbolChange::Added, 1, 10)];
    let graph = Workspace {
        repos: vec![repo("")],
        files: vec![file("main.ts"), lib],
        edges: vec![edge("main.ts", "lib.ts", &["helper"])],
        ..Default::default()
    };
    let view = build_view(&graph, Options::default());
    let canvas = lay_out(&view.input(vec!["lib.ts".into()], Vec::new()));
    let sym = canvas
        .nodes
        .iter()
        .find(|n| n.id == "sym:lib.ts#0")
        .unwrap();
    assert_eq!(sym.parent.as_deref(), Some("file:lib.ts"));
    assert_eq!(canvas.links[0].target, "sym:lib.ts#0");
    let route = &canvas.routes[0];
    assert_eq!(route.id, canvas.links[0].id);
    assert!(route.points.len() >= 2);
}

#[test]
fn places_cards_apart() {
    let (nodes, _) = lay(Grouping::Folder, vec![repo("")], shop_files());
    let api = &nodes["file:crates/server/src/api.rs"];
    assert_eq!((api.width, api.height), (FILE_WIDTH, FILE_HEIGHT));
    let dir = &nodes["dir:"];
    assert!(dir.width > FILE_WIDTH && dir.height > FILE_HEIGHT);
}

/// A case in `fixtures/views.json`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewCase {
    name: String,
    workspace: Workspace,
    options: Options,
    view: View,
}

#[test]
fn builds_the_views_in_the_shared_fixtures() {
    let text = include_str!("../fixtures/views.json");
    let cases: Vec<ViewCase> = serde_json::from_str(text).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        assert_eq!(
            build_view(&case.workspace, case.options),
            case.view,
            "{}",
            case.name
        );
    }
}

/// Three files with the same rename, all using `lib.ts`, and one more file.
fn renamed_in_three() -> Workspace {
    let paths = ["a.ts", "b.ts", "c.ts"];
    Workspace {
        repos: vec![repo("")],
        files: paths
            .iter()
            .chain(&["lib.ts", "other.ts"])
            .map(|p| file(p))
            .collect(),
        edges: paths
            .iter()
            .map(|p| edge(p, "lib.ts", &["bar"]))
            .chain([edge("a.ts", "b.ts", &["x"])])
            .collect(),
        same_edits: vec![SameEdit {
            label: "renamed `foo` → `bar`".into(),
            paths: paths.iter().map(|p| p.to_string()).collect(),
        }],
        ..Default::default()
    }
}

fn flow() -> Options {
    Options {
        show_generated: true,
        show_tests: true,
        show_outside: false,
        grouping: Grouping::Flow,
    }
}

#[test]
fn a_closed_group_is_one_card_and_takes_its_files_links() {
    let view = build_view(&renamed_in_three(), flow());
    assert_eq!(view.batches.len(), 1);
    let canvas = lay_out(&view.input(Vec::new(), Vec::new()));
    let ids: Vec<&str> = canvas.nodes.iter().map(|n| n.id.as_str()).collect();
    assert!(ids.contains(&"batch:a.ts"));
    assert!(!ids.contains(&"file:a.ts"));
    assert!(!ids.contains(&"file:c.ts"));
    let card = canvas.nodes.iter().find(|n| n.id == "batch:a.ts").unwrap();
    assert_eq!(
        card.kind,
        NodeKind::Batch {
            key: "a.ts".into(),
            label: "renamed `foo` → `bar`".into(),
            count: 3,
            open: false,
        }
    );
    // One link from the group to lib.ts, and none within the group.
    let ends: Vec<(&str, &str)> = canvas
        .links
        .iter()
        .map(|l| (l.source.as_str(), l.target.as_str()))
        .collect();
    assert_eq!(ends, [("batch:a.ts", "file:lib.ts")]);
    assert!(canvas.routes.iter().any(|r| r.id == canvas.links[0].id));
}

#[test]
fn an_open_group_is_a_box_around_its_files() {
    let view = build_view(&renamed_in_three(), flow());
    let canvas = lay_out(&view.input(Vec::new(), vec!["a.ts".into()]));
    let nodes: HashMap<String, CanvasNode> = canvas
        .nodes
        .into_iter()
        .map(|n| (n.id.clone(), n))
        .collect();
    assert!(matches!(
        nodes["batch:a.ts"].kind,
        NodeKind::Batch { open: true, .. }
    ));
    for p in ["a.ts", "b.ts", "c.ts"] {
        assert_eq!(parent(&nodes, &file_id(p)), Some("batch:a.ts"));
    }
    assert_eq!(parent(&nodes, "file:lib.ts"), None);
    assert_eq!(canvas.links.len(), 4);
}

#[test]
fn groups_show_only_in_flow_and_with_three_shown_files() {
    let mut options = flow();
    options.grouping = Grouping::Folder;
    assert!(build_view(&renamed_in_three(), options).batches.is_empty());
    let mut ws = renamed_in_three();
    ws.files[2].generated = true;
    let mut options = flow();
    options.show_generated = false;
    assert!(build_view(&ws, options).batches.is_empty());
}

#[test]
fn a_saved_role_view_opens_in_flow() {
    let grouping: Grouping = serde_json::from_str(r#""role""#).unwrap();
    assert_eq!(grouping, Grouping::Flow);
}

#[test]
fn tests_hide_while_the_switch_is_off() {
    let mut ws = renamed_in_three();
    ws.files[1].test = true;
    let test = ws.files[1].path().to_string();
    let mut options = flow();
    assert!(
        build_view(&ws, options)
            .files
            .iter()
            .any(|f| f.path() == test)
    );
    options.show_tests = false;
    assert!(
        !build_view(&ws, options)
            .files
            .iter()
            .any(|f| f.path() == test)
    );
    assert!(Options::default().show_tests);
    // The browser sends no showTests, and sees its tests.
    let sent: Options =
        serde_json::from_str(r#"{"showGenerated":true,"showOutside":false,"grouping":"folder"}"#)
            .unwrap();
    assert!(sent.show_tests);
}

#[test]
fn down_puts_users_on_top_and_joins_opened_files_at_their_edge() {
    let mut lib = file("lib.ts");
    lib.symbols = vec![
        symbol("helper", SymbolChange::Added, 1, 10),
        symbol("inner", SymbolChange::Added, 12, 20),
    ];
    lib.calls = vec![Call {
        name: "inner".into(),
        lines: vec![5],
    }];
    let graph = Workspace {
        repos: vec![repo("")],
        files: vec![file("main.ts"), lib],
        edges: vec![edge("main.ts", "lib.ts", &["helper", "inner"])],
        ..Default::default()
    };
    for grouping in [Grouping::Flow, Grouping::Folder] {
        let options = Options {
            grouping,
            ..Options::default()
        };
        let mut input = build_view(&graph, options).input(vec!["lib.ts".into()], Vec::new());
        input.direction = Direction::Down;
        let canvas = lay_out(&input);
        let at = |id: &str| canvas.nodes.iter().find(|n| n.id == id).unwrap();
        let (main, lib) = (at("file:main.ts"), at("file:lib.ts"));
        assert!(lib.y >= main.y + main.height);
        // The functions sit in the card, below its header.
        for id in ["sym:lib.ts#0", "sym:lib.ts#1"] {
            let f = at(id);
            assert_eq!(f.parent.as_deref(), Some("file:lib.ts"));
            assert!(f.x >= 12.0 && f.x + f.width <= lib.width);
            assert!(f.y >= 64.0 && f.y + f.height <= lib.height);
        }
        // One link between the files, with both names, and one inside.
        assert_eq!(canvas.links.len(), 2);
        assert_eq!(canvas.links[0].target, "file:lib.ts");
        assert_eq!(canvas.links[0].uses.len(), 2);
        let route = |i: usize| {
            let id = &canvas.links[i].id;
            canvas.routes.iter().find(|r| r.id == *id).unwrap()
        };
        let end = *route(0).points.last().unwrap();
        let to = route(0).to;
        assert_eq!((end.x, end.y), (to.x + lib.width / 2.0, to.y));
        // The one inside runs from the caller's right to the other's left.
        let (call, inner) = (route(1), at("sym:lib.ts#1"));
        let end = *call.points.last().unwrap();
        assert_eq!((end.x, end.y), (call.to.x, call.to.y + inner.height / 2.0));
    }
}

#[test]
fn diff_never_runs_down() {
    let graph = Workspace {
        repos: vec![repo("")],
        files: vec![file("main.ts"), file("lib.ts")],
        edges: vec![edge("main.ts", "lib.ts", &["x"])],
        ..Default::default()
    };
    let options = Options {
        grouping: Grouping::Diff,
        ..Options::default()
    };
    let mut input = build_view(&graph, options).input(Vec::new(), Vec::new());
    let right = lay_out(&input);
    input.direction = Direction::Down;
    assert_eq!(lay_out(&input), right);
}
