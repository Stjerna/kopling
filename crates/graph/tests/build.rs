#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::fs;
use std::path::Path;

use git2::Repository;
use kopling_git::DiffRange;
use kopling_graph::{Graph, SymbolChange, build};
use kopling_test_support::commit_all;

fn repo_with(files: &[(&str, &str)]) -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    for (name, body) in files {
        fs::write(dir.path().join(name), body).unwrap();
    }
    commit_all(&repo, "commit");
    (dir, repo)
}

fn symbols<'g>(graph: &'g Graph, path: &str) -> Vec<(&'g str, SymbolChange)> {
    graph
        .files
        .iter()
        .find(|f| f.change.path() == Path::new(path))
        .unwrap()
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.change))
        .collect()
}

#[test]
fn links_a_caller_to_the_changed_definition() {
    let (dir, repo) = repo_with(&[
        (
            "lib.rs",
            "pub fn helper() -> u32 {\n    1\n}\n\nfn untouched() {}\n",
        ),
        ("main.rs", "fn main() {\n    helper();\n}\n"),
    ]);
    fs::write(
        dir.path().join("lib.rs"),
        "pub fn helper() -> u32 {\n    2\n}\n\nfn untouched() {}\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("main.rs"),
        "fn main() {\n    helper();\n    helper();\n}\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();

    assert_eq!(
        symbols(&graph, "lib.rs"),
        [("helper", SymbolChange::Modified)]
    );
    assert_eq!(
        symbols(&graph, "main.rs"),
        [("main", SymbolChange::Modified)]
    );

    assert_eq!(graph.edges.len(), 1);
    let edge = &graph.edges[0];
    assert_eq!(edge.from, Path::new("main.rs"));
    assert_eq!(edge.to, Path::new("lib.rs"));
    assert_eq!(edge.uses[0].name, "helper");
    assert!(edge.uses[0].changed);
    assert_eq!(edge.uses[0].lines, [2, 3]);
    assert_eq!(edge.uses[0].defined_at, Some(1));
}

#[test]
fn links_know_calls_from_other_uses() {
    let (dir, repo) = repo_with(&[
        (
            "lib.rs",
            "pub fn helper() {}

pub struct Config;
",
        ),
        (
            "main.rs",
            "fn main() {}
",
        ),
    ]);
    fs::write(
        dir.path().join("lib.rs"),
        "pub fn helper() {
}

pub struct Config {}
",
    )
    .unwrap();
    fs::write(
        dir.path().join("main.rs"),
        "fn main() {
    helper();
}

fn load(config: Config) {}
",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();

    let uses = &graph.edges[0].uses;
    let called = |name: &str| uses.iter().find(|u| u.name == name).unwrap().called;
    assert!(called("helper"));
    assert!(!called("Config"));
}

#[test]
fn links_know_where_unchanged_names_are_defined() {
    let (dir, repo) = repo_with(&[
        (
            "lib.rs",
            "fn other() {}

pub fn target() {}
",
        ),
        (
            "main.rs",
            "fn main() {}
",
        ),
    ]);
    fs::write(
        dir.path().join("lib.rs"),
        "fn other() { let _ = 1; }

pub fn target() {}
",
    )
    .unwrap();
    fs::write(
        dir.path().join("main.rs"),
        "fn main() {
    target();
}
",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    let edge = &graph.edges[0];
    assert_eq!(
        (edge.from.as_path(), edge.to.as_path()),
        (Path::new("main.rs"), Path::new("lib.rs"))
    );
    let used = &edge.uses[0];
    assert_eq!((used.name.as_str(), used.changed), ("target", false));
    assert_eq!(used.defined_at, Some(3));
}

#[test]
fn flags_symbols_whose_signature_changed() {
    let (dir, repo) = repo_with(&[(
        "lib.rs",
        "pub fn body(n: u32) -> u32 {\n    n\n}\n\n\
         pub fn head(n: u32) -> u32 {\n    n\n}\n\n\
         pub fn layout(n: u32) -> u32 {\n    n\n}\n\n\
         pub fn note(n: u32) -> u32 {\n    n\n}\n",
    )]);
    fs::write(
        dir.path().join("lib.rs"),
        "pub fn body(n: u32) -> u32 {\n    n + 1\n}\n\n\
         pub fn head(n: u32, m: u32) -> u32 {\n    n + m\n}\n\n\
         pub fn layout(\n    n: u32,\n) -> u32 {\n    n + 2\n}\n\n\
         pub fn note(\n    n: u32, // a count\n) -> u32 {\n    n\n}\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();

    let file = &graph.files[0];
    let flags: Vec<_> = file
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.signature_changed))
        .collect();
    assert_eq!(
        flags,
        [
            ("body", false),
            ("head", true),
            ("layout", false),
            ("note", false)
        ]
    );
}

#[test]
fn lists_the_fields_a_type_gained_lost_or_changed() {
    let (dir, repo) = repo_with(&[(
        "order.ts",
        "export interface Order {\n  id: number;\n  note: string;\n  total: number;\n}\n",
    )]);
    fs::write(
        dir.path().join("order.ts"),
        "export interface Order {\n  id: string;\n  total: number;\n  paid?: boolean;\n}\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();

    let order = &graph.files[0].symbols[0];
    let rows: Vec<_> = order
        .fields
        .iter()
        .map(|f| {
            (
                f.name.as_str(),
                f.change,
                f.old_type.as_deref(),
                f.new_type.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("id", SymbolChange::Modified, Some("number"), Some("string")),
            ("paid", SymbolChange::Added, None, Some("optional boolean")),
            ("note", SymbolChange::Removed, Some("string"), None),
        ]
    );
}

#[test]
fn finds_calls_between_changed_functions_in_one_file() {
    let (dir, repo) = repo_with(&[(
        "lib.rs",
        "pub fn run() -> u32 {\n    1\n}\n\nfn helper() -> u32 {\n    2\n}\n\nfn quiet() {}\n",
    )]);
    fs::write(
        dir.path().join("lib.rs"),
        "pub fn run() -> u32 {\n    helper() + 1\n}\n\nfn helper() -> u32 {\n    3\n}\n\nfn quiet() { run(); }\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();

    let calls: Vec<_> = graph.files[0]
        .calls
        .iter()
        .map(|c| (c.name.as_str(), c.lines.clone()))
        .collect();
    assert_eq!(calls, [("helper", vec![2]), ("run", vec![9])]);
}

#[test]
fn deleted_definitions_still_get_edges() {
    let (dir, repo) = repo_with(&[
        ("old.rs", "pub fn gone() {}\n"),
        ("user.rs", "fn run() {\n    gone();\n}\n"),
    ]);
    fs::remove_file(dir.path().join("old.rs")).unwrap();
    fs::write(
        dir.path().join("user.rs"),
        "fn run() {\n    gone();\n    other();\n}\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();

    assert_eq!(symbols(&graph, "old.rs"), [("gone", SymbolChange::Removed)]);
    assert!(
        graph
            .edges
            .iter()
            .any(|e| e.from == Path::new("user.rs") && e.to == Path::new("old.rs"))
    );
}

#[test]
fn removing_lines_inside_a_function_marks_it_modified() {
    let (dir, repo) = repo_with(&[(
        "a.py",
        "def keep():\n    pass\n\ndef shrink():\n    a = 1\n    b = 2\n    return a\n",
    )]);
    fs::write(
        dir.path().join("a.py"),
        "def keep():\n    pass\n\ndef shrink():\n    a = 1\n    return a\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    assert_eq!(
        symbols(&graph, "a.py"),
        [("shrink", SymbolChange::Modified)]
    );
}

#[test]
fn files_without_a_grammar_have_no_symbols() {
    let (dir, repo) = repo_with(&[("notes.txt", "# hi\n")]);
    fs::write(dir.path().join("notes.txt"), "# hello\n").unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    assert!(graph.files[0].language.is_none());
    assert!(graph.files[0].symbols.is_empty());
}

#[test]
fn no_links_across_languages() {
    let (dir, repo) = repo_with(&[
        ("types.ts", "export interface Config {}\n"),
        ("main.rs", "fn main() {}\n"),
    ]);
    fs::write(
        dir.path().join("types.ts"),
        "export interface Config { a: number }\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("main.rs"),
        "fn main() {\n    let c: Config = load();\n}\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    assert!(graph.edges.is_empty(), "{:?}", graph.edges);
}

#[test]
fn lock_files_and_marked_files_are_generated() {
    let (dir, repo) = repo_with(&[
        ("Cargo.lock", "a\n"),
        ("schema.rs", "fn a() {}\n"),
        ("real.rs", "fn b() {}\n"),
        (".gitattributes", "schema.rs linguist-generated\n"),
    ]);
    fs::write(dir.path().join("Cargo.lock"), "b\n").unwrap();
    fs::write(dir.path().join("schema.rs"), "fn a2() {}\n").unwrap();
    fs::write(dir.path().join("real.rs"), "fn b2() {}\n").unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    let generated = |path: &str| {
        let file = graph
            .files
            .iter()
            .find(|f| f.change.path() == Path::new(path))
            .unwrap();
        (file.generated, file.symbols.len())
    };
    assert_eq!(generated("Cargo.lock"), (true, 0));
    assert_eq!(generated("schema.rs"), (true, 0));
    assert_eq!(generated("real.rs"), (false, 2));
}

#[test]
fn diff_lines_get_highlights_from_the_right_side() {
    let (dir, repo) = repo_with(&[("a.rs", "fn old_name() {}\n")]);
    fs::write(dir.path().join("a.rs"), "fn new_name() {}\n").unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    let file = &graph.files[0];
    let hunk = &file.change.hunks[0];
    let colored: Vec<_> = hunk
        .lines
        .iter()
        .zip(&file.highlights[0])
        .map(|(line, spans)| {
            let function = spans.iter().find(|s| s.2 == "function").unwrap();
            line.content[function.0 as usize..function.1 as usize].to_string()
        })
        .collect();
    assert_eq!(colored, ["old_name", "new_name"]);
}

#[test]
fn pairs_tests_with_their_code() {
    let (dir, repo) = repo_with(&[("README.md", "hi\n")]);
    let files = [
        ("src/billing/invoice.py", "def total():\n    return 1\n"),
        (
            "tests/billing/test_invoice.py",
            "def test_total():\n    pass\n",
        ),
    ];
    for (name, body) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    let file = |path: &str| {
        graph
            .files
            .iter()
            .find(|f| f.change.path() == Path::new(path))
            .unwrap()
    };

    let test = file("tests/billing/test_invoice.py");
    assert!(test.test);
    assert_eq!(
        test.tests.as_deref(),
        Some(Path::new("src/billing/invoice.py"))
    );
    assert!(!file("src/billing/invoice.py").test);
}

/// Writes `files` into the repo at `root`, making folders as needed.
fn put(root: &Path, files: &[(&str, &str)]) {
    for (name, body) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
}

fn linked(graph: &Graph, from: &str, to: &str) -> bool {
    graph
        .edges
        .iter()
        .any(|e| e.from == Path::new(from) && e.to == Path::new(to))
}

#[test]
fn names_in_tests_make_no_links() {
    let (dir, repo) = repo_with(&[("README.md", "hi\n")]);
    put(
        dir.path(),
        &[
            (
                "src/main.rs",
                "fn main() {\n    helper();\n    shared();\n}\n",
            ),
            ("src/util.rs", "pub fn shared() {}\n"),
            // Tests: a test folder, and fixtures.
            ("tests/common.rs", "pub fn helper() {}\n"),
            ("fixtures/data.rs", "pub fn helper() {}\n"),
        ],
    );

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    assert!(linked(&graph, "src/main.rs", "src/util.rs"));
    assert!(!linked(&graph, "src/main.rs", "tests/common.rs"));
    assert!(!linked(&graph, "src/main.rs", "fixtures/data.rs"));
}

#[test]
fn contracts_show_their_changed_operations() {
    let spec = "openapi: 3.0.0\ninfo:\n  title: Orders\n  version: 1.0.0\npaths:\n  /orders/{id}:\n    get:\n      operationId: getOrder\n      responses: {}\n";
    let (dir, repo) = repo_with(&[("orders.yaml", spec), ("ci.yaml", "on: push\n")]);
    let more = spec.replace(
        "      responses: {}\n",
        "      responses: {}\n    put:\n      operationId: setStatus\n      responses: {}\n",
    );
    fs::write(dir.path().join("orders.yaml"), more).unwrap();
    fs::write(dir.path().join("ci.yaml"), "on: pull_request\n").unwrap();
    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();

    assert_eq!(
        symbols(&graph, "orders.yaml"),
        [("setStatus", SymbolChange::Added)]
    );
    let file = |p: &str| {
        graph
            .files
            .iter()
            .find(|f| f.change.path() == Path::new(p))
            .unwrap()
    };
    let contract = file("orders.yaml").contract.as_ref().unwrap();
    assert_eq!(contract.operations.len(), 2);
    assert!(file("ci.yaml").contract.is_none());
}

#[test]
fn unchanged_contracts_are_listed_too() {
    let spec = "openapi: 3.0.0\ninfo:\n  title: Orders\n  version: 1.0.0\npaths:\n  /orders:\n    get:\n      operationId: listOrders\n";
    let (dir, repo) = repo_with(&[
        ("orders.yaml", spec),
        ("package.json", "{\"name\": \"x\"}"),
        ("Order.kt", "class Order\n"),
    ]);
    fs::write(dir.path().join("Order.kt"), "class Order(val id: Long)\n").unwrap();
    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    let paths: Vec<_> = graph
        .contracts
        .iter()
        .map(|c| c.path.to_str().unwrap())
        .collect();
    assert_eq!(paths, ["orders.yaml"]);
    assert_eq!(graph.contracts[0].contract.operations[0].name, "listOrders");
}

#[test]
fn unchanged_controllers_are_listed_with_their_endpoints() {
    let controller = "@Controller(\"/orders\")\nclass OrderController {\n    @Get(\"/{id}\")\n    fun getOrder(id: Long) = id\n}\n";
    let client = "@Client(\"/orders\")\ninterface Orders {\n    @Get(\"/{id}\")\n    fun getOrder(id: Long): Long\n}\n";
    let (dir, repo) = repo_with(&[
        ("OrderController.kt", controller),
        ("Orders.kt", client),
        ("Changed.kt", "class Changed\n"),
    ]);
    fs::write(
        dir.path().join("Changed.kt"),
        "class Changed(val id: Long)\n",
    )
    .unwrap();
    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    // The client only calls, so it isn't listed.
    let found: Vec<_> = graph
        .endpoints
        .iter()
        .map(|e| (e.path.to_str().unwrap(), e.routes.len()))
        .collect();
    assert_eq!(found, [("OrderController.kt", 1)]);
    assert_eq!(graph.endpoints[0].routes[0].path, "/orders/{id}");
}

#[test]
fn names_list_the_types_a_file_defines() {
    let (dir, repo) = repo_with(&[
        ("model.rs", "pub fn run() {}\n"),
        ("model.ts", "export function run() {}\n"),
        ("model.py", "def run():\n    pass\n"),
    ]);
    fs::write(
        dir.path().join("model.rs"),
        "pub struct Order {\n    pub total: u32,\n}\n\npub enum State {\n    Open,\n}\n\npub trait Priced {}\n\npub fn run(o: Order) {}\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("model.ts"),
        "export interface Order {\n  total: number;\n}\n\nexport class Cart {}\n\nexport function run(o: Order) {}\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("model.py"),
        "class Order:\n    pass\n\ndef run(o: Order):\n    pass\n",
    )
    .unwrap();

    let graph = build(&repo, &DiffRange::Uncommitted, None).unwrap();
    let types = |path: &str| -> Vec<(String, Vec<u32>)> {
        let file = graph
            .files
            .iter()
            .find(|f| f.change.path() == Path::new(path))
            .unwrap();
        let mut found: Vec<_> = file
            .names
            .as_ref()
            .unwrap()
            .defines_types
            .iter()
            .map(|n| (n.name.clone(), n.lines.clone()))
            .collect();
        found.sort();
        found
    };

    assert_eq!(
        types("model.rs"),
        [
            ("Order".to_string(), vec![1]),
            ("Priced".to_string(), vec![9]),
            ("State".to_string(), vec![5]),
        ]
    );
    assert_eq!(
        types("model.ts"),
        [
            ("Cart".to_string(), vec![5]),
            ("Order".to_string(), vec![1])
        ]
    );
    assert_eq!(types("model.py"), [("Order".to_string(), vec![1])]);
}
