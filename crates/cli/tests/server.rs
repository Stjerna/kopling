//! The server, over HTTP, as the page uses it.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

mod common;

use std::path::Path;

use common::{Fixture, commit_all, encode};

const LIB: &str = "pub fn helper() -> u32 {\n    1\n}\n";
const MAIN: &str = "fn main() {\n    helper();\n}\n";

/// A repo where `main.rs` calls `helper` in `lib.rs`.
fn calls() -> Fixture {
    Fixture::with(&[("lib.rs", LIB), ("main.rs", MAIN)])
}

/// `/api/...?repo=<root>` plus `rest`.
fn at(fixture: &Fixture, route: &str, rest: &str) -> String {
    let repo = encode(&fixture.root().to_string_lossy());
    format!("/api/{route}?repo={repo}{rest}")
}

fn same_dir(a: &str, b: &Path) -> bool {
    Path::new(a).canonicalize().unwrap() == b.canonicalize().unwrap()
}

#[test]
fn the_address_holds_no_secret() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    assert_eq!(server.url, format!("http://127.0.0.1:{}/", server.port));
}

#[test]
fn a_session_comes_as_a_token_and_a_cookie() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let session = server.request("POST", "/api/session", &[], "");
    let token = session.json()["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 32);
    let cookie = session.header("set-cookie").unwrap();
    let name = format!("canvas-session-{}={token};", server.port);
    assert!(cookie.starts_with(&name), "{cookie}");
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );
    assert_ne!(server.session(), token);
}

#[test]
fn requests_without_a_session_are_refused() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let path = at(&fixture, "repo", "");

    let none = server.request("GET", &path, &[], "");
    assert_eq!(none.status, 401);
    assert!(none.body.contains("/api/session"), "{}", none.body);
    let wrong = server.request("GET", &path, &["x-canvas-token: nope"], "");
    assert_eq!(wrong.status, 401);
    // Only the cookie for this port counts.
    let other_port = format!("cookie: canvas-session-1={}", server.token);
    assert_eq!(server.request("GET", &path, &[&other_port], "").status, 401);

    assert_eq!(server.get(&path).status, 200);
    let cookie = format!(
        "cookie: a=b; canvas-session-{}={}",
        server.port, server.token
    );
    assert_eq!(server.request("GET", &path, &[&cookie], "").status, 200);
}

#[test]
fn sessions_end_with_the_server() {
    let fixture = calls();
    let first = fixture.serve(&[]);
    let second = fixture.serve(&[]);
    let token = format!("x-canvas-token: {}", first.token);
    let path = at(&fixture, "repo", "");
    assert_eq!(second.request("GET", &path, &[&token], "").status, 401);
}

#[test]
fn other_websites_cant_start_a_session() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let ours = format!("origin: http://localhost:{}", server.port);
    // Another localhost port is another site too: it might be anyone's.
    let other_port = format!("origin: http://127.0.0.1:{}", server.port + 1);
    for (headers, status) in [
        (vec!["sec-fetch-site: cross-site"], 403),
        (vec!["sec-fetch-site: same-site"], 403),
        (vec!["origin: http://evil.example"], 403),
        (vec!["origin: null"], 403),
        (vec![other_port.as_str()], 403),
        (vec!["sec-fetch-site: same-origin", ours.as_str()], 200),
        (vec!["sec-fetch-site: none"], 200),
    ] {
        let session = server.request("POST", "/api/session", &headers, "");
        assert_eq!(session.status, status, "{headers:?}: {}", session.body);
    }
}

#[test]
fn other_websites_cant_use_a_session() {
    // The tab's cookie goes along with requests from other localhost ports.
    let fixture = calls();
    let server = fixture.serve(&[]);
    let cookie = format!("cookie: canvas-session-{}={}", server.port, server.token);
    let path = at(&fixture, "repo", "");
    let other = server.request("GET", &path, &[&cookie, "sec-fetch-site: same-site"], "");
    assert_eq!(other.status, 403);
    let ours = server.request("GET", &path, &[&cookie, "sec-fetch-site: same-origin"], "");
    assert_eq!(ours.status, 200);
}

#[test]
fn the_event_stream_needs_a_session() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let path = at(&fixture, "events", "");
    assert_eq!(server.request("GET", &path, &[], "").status, 401);
    let mut events = server.events(fixture.root());
    events.next("repo");
}

#[test]
fn requests_for_another_host_are_refused() {
    // A website could point its own name at 127.0.0.1: DNS rebinding.
    let fixture = calls();
    let server = fixture.serve(&[]);
    let token = format!("x-canvas-token: {}", server.token);
    let path = at(&fixture, "repo", "");
    let other = server.request("GET", &path, &["host: evil.example", &token], "");
    assert_eq!(other.status, 403);
    // The page itself too, not only the API.
    let page = server.request("GET", "/", &["host: evil.example"], "");
    assert_eq!(page.status, 403);

    let localhost = format!("host: localhost:{}", server.port);
    let named = server.request("GET", &path, &[&localhost, &token], "");
    assert_eq!(named.status, 200);
}

#[test]
fn repo_info_describes_the_repo() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let info = server.get(&at(&fixture, "repo", "")).json();
    assert!(same_dir(
        info["repo_root"].as_str().unwrap(),
        fixture.root()
    ));
    assert_eq!(info["branch"], "main");
    assert_eq!(info["dirty"], false);
    assert_eq!(info["branches"], serde_json::json!(["main"]));
    // No range flag: uncommitted changes, even with none yet.
    assert_eq!(info["range"]["kind"], "uncommitted");

    fixture.write("main.rs", "fn main() {}\n");
    let info = server.get(&at(&fixture, "repo", "")).json();
    assert_eq!(info["dirty"], true);
}

#[test]
fn repo_info_uses_the_range_from_the_command_line() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    commit_all(&fixture.repo, "second");
    let server = fixture.serve(&["--last", "1"]);
    let info = server.get(&at(&fixture, "repo", "")).json();
    assert_eq!(
        info["range"],
        serde_json::json!({"kind": "last_commits", "n": 1})
    );
}

#[test]
fn the_graph_links_a_caller_to_the_changed_definition() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    fixture.write("main.rs", "fn main() {\n    helper();\n    helper();\n}\n");
    let server = fixture.serve(&[]);

    let graph = server
        .get(&at(&fixture, "graph", "&kind=uncommitted"))
        .json();
    let mut paths: Vec<_> = graph["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["new_path"].as_str().unwrap())
        .collect();
    paths.sort();
    assert_eq!(paths, ["lib.rs", "main.rs"]);
    let edges = graph["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["from"], "main.rs");
    assert_eq!(edges[0]["to"], "lib.rs");
    assert_eq!(edges[0]["uses"][0]["name"], "helper");
}

#[test]
fn the_graph_reads_into_the_canvas_and_lays_out() {
    // The desktop app reads `/api/graph` into the canvas crate's types,
    // and the page sends them back to `/api/canvas`.
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    fixture.write("main.rs", "fn main() {\n    helper();\n    helper();\n}\n");
    let server = fixture.serve(&[]);

    let body = server.get(&at(&fixture, "graph", "&kind=uncommitted")).body;
    let mut graph: kopling_canvas::Workspace = serde_json::from_str(&body).unwrap();
    let root = fixture.root().to_string_lossy().into_owned();
    graph.repos = vec![kopling_canvas::Repo {
        repo: root.clone(),
        root,
        key: String::new(),
    }];
    assert_eq!(graph.files.len(), 2);
    assert!(!graph.files[0].symbols.is_empty());

    let view = kopling_canvas::build_view(&graph, kopling_canvas::Options::default());
    let input = serde_json::to_string(&view.input(vec!["lib.rs".into()], Vec::new())).unwrap();
    let laid = server.post("/api/canvas", &input);
    assert_eq!(laid.status, 200, "{}", laid.body);
    let canvas: kopling_canvas::Canvas = serde_json::from_str(&laid.body).unwrap();
    let ids: Vec<_> = canvas.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["file:lib.rs", "sym:lib.rs#0", "file:main.rs"]);
    assert_eq!(canvas.links[0].source, "file:main.rs");
    assert_eq!(canvas.links[0].target, "sym:lib.rs#0");
    assert_eq!(canvas.routes.len(), 1);
}

#[path = "../../desktop/src/diff/data.rs"]
#[allow(dead_code)]
mod desktop_diff;
/// The types the desktop app reads the server into. The app is not in
/// this workspace, so its files are taken in as modules: the tests below
/// read a real server's answers into them, and the files' own tests run
/// here too. `data.rs` uses `crate::graph`, so `graph` sits here, at the
/// top.
#[path = "../../desktop/src/graph.rs"]
#[allow(dead_code)]
mod graph;

/// Code hosts' names: `graph.rs` and the comments' types use
/// `crate::hosts`.
#[path = "../../desktop/src/hosts.rs"]
#[allow(dead_code)]
mod hosts;

/// The range picker's types. `lanes.rs` uses `crate::graph` too.
#[path = "../../desktop/src/range/lanes.rs"]
#[allow(dead_code)]
mod desktop_lanes;

/// The editor picker's types: `/api/editors` and `/api/editor`.
#[path = "../../desktop/src/editor/data.rs"]
#[allow(dead_code)]
mod desktop_editor;

#[test]
fn excerpts_read_into_the_desktop_apps_rows() {
    use desktop_diff::{Row, Snippets};
    let fixture = calls();
    let server = fixture.serve(&[]);
    let body = server
        .get(&at(&fixture, "snippets", "&path=main.rs&lines=2"))
        .body;
    let snippets: Snippets = serde_json::from_str(&body).unwrap();
    let [block] = snippets.blocks.as_slice() else {
        panic!("{body}");
    };
    let hits: Vec<u32> = block.lines.iter().filter(|l| l.hit).map(|l| l.no).collect();
    assert_eq!(hits, [2]);
    assert_eq!(block.lines[0].no, 1);
    let rows = desktop_diff::snippet_rows(&snippets.blocks);
    assert!(matches!(
        rows[0],
        Row::Hunk {
            from: 1,
            hunk: 0,
            ..
        }
    ));
    let hit = rows.iter().find_map(|r| match r {
        Row::Code(c) if c.new_no == Some(2) => Some(c.text.clone()),
        _ => None,
    });
    assert!(hit.unwrap().contains("helper()"));
}

#[test]
fn the_editor_pick_reads_into_the_desktop_apps_types_and_opens_a_file() {
    use desktop_editor::{CUSTOM, Choice, Editors};
    let fixture = calls();
    // A pretend editor: it writes what it was asked to open.
    let opened = fixture.home.path().join("opened.txt");
    let script = fixture.home.path().join("editor.sh");
    std::fs::write(
        &script,
        format!("#!/bin/sh\necho \"$@\" > '{}'\n", opened.display()),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let server = fixture.serve(&[]);

    let editors: Editors = serde_json::from_str(&server.get("/api/editors").body).unwrap();
    assert!(editors.chosen.is_none());
    assert!(!editors.editors.is_empty());

    let choice = Choice {
        id: CUSTOM.into(),
        command: Some(format!("{} {{file}} {{line}}", script.display())),
    };
    let saved = server.post("/api/editor", &serde_json::to_string(&choice).unwrap());
    assert_eq!(saved.status, 200, "{}", saved.body);
    let editors: Editors = serde_json::from_str(&saved.body).unwrap();
    assert_eq!(editors.chosen, Some(choice));
    assert_eq!(editors.chosen_name, None);

    let open = server.post(
        &at(&fixture, "open", ""),
        r#"{"path": "main.rs", "line": 2}"#,
    );
    assert_eq!(open.status, 200, "{}", open.body);
    let said = std::fs::read_to_string(&opened).unwrap();
    assert!(said.trim().ends_with("main.rs 2"), "{said}");
}

/// The comments' types: `/api/comments` and `/api/sent`.
#[path = "../../desktop/src/comments/data.rs"]
#[allow(dead_code)]
mod desktop_comments;

#[test]
fn comments_read_into_the_desktop_apps_types() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    let server = fixture.serve(&[]);
    let add = r#"{"range":{"kind":"uncommitted"},"label":"Uncommitted changes",
        "comment":{"path":"lib.rs","line":2,"side":"old","body":"Why `1`?"}}"#;
    let res = server.post(&at(&fixture, "comments/add", ""), add);
    assert_eq!(res.status, 200, "{}", res.body);
    let res = server.post("/api/comments/reply", r#"{"to":1,"body":"It was wrong."}"#);
    assert_eq!(res.status, 200, "{}", res.body);

    let body = server.get(&at(&fixture, "comments", "")).body;
    let threads: Vec<desktop_comments::Thread> = serde_json::from_str(&body).unwrap();
    let [thread] = threads.as_slice() else {
        panic!("{body}");
    };
    let root = thread.root();
    assert_eq!((root.path.as_str(), root.line), ("lib.rs", 2));
    assert_eq!(root.side, desktop_comments::CommentSide::Old);
    assert_eq!(root.range, "Uncommitted changes");
    assert_eq!(root.author, "you");
    assert!(!thread.resolved());
    assert_eq!(thread.comments[1].reply_to, Some(1));
    assert_eq!(thread.comments[1].body, "It was wrong.");
}

/// The summary's types: `/api/summary` and `/api/summary/plan`.
#[path = "../../desktop/src/summary/data.rs"]
#[allow(dead_code)]
mod desktop_summary;

#[test]
fn a_summary_reads_into_the_desktop_apps_types() {
    use std::io::Write as _;
    use std::process::Stdio;

    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    let json = r#"{"body": "See [lib](lib.rs#L2).",
        "flags": [{"path": "lib.rs", "line": 2, "level": "must", "reason": "New `2`."}]}"#;
    let mut set = fixture
        .command(&["summary", "set", "--json", "--as", "bot"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    set.stdin
        .take()
        .unwrap()
        .write_all(json.as_bytes())
        .unwrap();
    assert!(set.wait().unwrap().success());
    let server = fixture.serve(&[]);

    let body = server
        .get(&at(&fixture, "summary", "&kind=uncommitted"))
        .body;
    let view: Option<desktop_summary::View> = serde_json::from_str(&body).unwrap();
    let view = view.unwrap_or_else(|| panic!("{body}"));
    assert_eq!(view.author, "bot");
    assert_eq!(view.body, "See [lib](lib.rs#L2).");
    assert!(!view.out_of_date);
    let [flag] = view.flags.as_slice() else {
        panic!("{body}");
    };
    assert_eq!((flag.path.as_str(), flag.line), ("lib.rs", Some(2)));
    assert_eq!(flag.level, desktop_summary::Level::Must);

    let none = fixture.run(&["summary", "clear"]);
    assert!(none.status.success());
    let body = server
        .get(&at(&fixture, "summary", "&kind=uncommitted"))
        .body;
    let view: Option<desktop_summary::View> = serde_json::from_str(&body).unwrap();
    assert_eq!(view, None);
}

/// Git's types: `sync` in `/api/repo`, and what the actions answer.
#[path = "../../desktop/src/git/data.rs"]
#[allow(dead_code)]
mod desktop_git;

#[test]
fn git_answers_read_into_the_desktop_apps_types() {
    #[derive(serde::Deserialize)]
    struct Info {
        sync: desktop_git::SyncState,
    }
    let fixture = calls();
    let server = fixture.serve(&[]);
    let info: Info = serde_json::from_str(&server.get(&at(&fixture, "repo", "")).body).unwrap();
    assert_eq!(info.sync, desktop_git::SyncState::default());

    let changed = "pub fn helper() -> u32 {\n    2\n}\n";
    fixture.write("lib.rs", changed);
    let res = server.post(&at(&fixture, "git/discard", ""), r#"{"paths":["lib.rs"]}"#);
    assert_eq!(res.status, 200, "{}", res.body);
    let done: desktop_git::Done = serde_json::from_str(&res.body).unwrap();
    assert!(done.undo, "{}", res.body);
    assert!(!done.message.is_empty());

    let res = server.post(&at(&fixture, "git/undo-discard", ""), "{}");
    assert_eq!(res.status, 200, "{}", res.body);
    let done: desktop_git::Done = serde_json::from_str(&res.body).unwrap();
    assert!(!done.undo);
    assert_eq!(
        std::fs::read_to_string(fixture.root().join("lib.rs")).unwrap(),
        changed
    );

    for (key, value) in [("user.name", "Test"), ("user.email", "t@example.com")] {
        let set = std::process::Command::new("git")
            .args(["config", key, value])
            .current_dir(fixture.root())
            .status()
            .unwrap();
        assert!(set.success());
    }
    let body = r#"{"paths":["lib.rs"],"message":"Return 2"}"#;
    let res = server.post(&at(&fixture, "git/commit", ""), body);
    assert_eq!(res.status, 200, "{}", res.body);
    let done: desktop_git::Done = serde_json::from_str(&res.body).unwrap();
    assert!(done.message.starts_with("Committed 1 file"), "{}", res.body);
}

#[test]
fn the_history_and_worktrees_read_into_the_desktop_apps_types() {
    let fixture = calls();
    let server = fixture.serve(&[]);

    let body = server.get(&at(&fixture, "history", "&limit=10")).body;
    let history: desktop_lanes::History = serde_json::from_str(&body).unwrap();
    let head = history.head.clone().expect("the fixture has a commit");
    assert_eq!(history.commits[0].id, head);
    assert!(!history.commits[0].short.is_empty());
    assert!(history.refs.iter().any(|r| r.target == head));
    let index = desktop_lanes::CommitIndex::new(&history);
    assert_eq!(
        index.single(&head),
        Some(graph::DiffRange::LastCommits { n: 1 })
    );

    let body = server.get(&at(&fixture, "git/worktrees", "")).body;
    let worktrees: Vec<desktop_lanes::Worktree> = serde_json::from_str(&body).unwrap();
    assert!(worktrees[0].current);
    assert!(same_dir(&worktrees[0].path, fixture.root()));
}

#[test]
fn the_graph_reads_into_the_desktop_apps_types() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper(n: u32) -> u32 {\n    n\n}\n");
    fixture.write("main.rs", "fn main() {\n    helper(1);\n}\n");
    let server = fixture.serve(&[]);

    let body = server.get(&at(&fixture, "graph", "&kind=uncommitted")).body;
    let graph: graph::Graph = serde_json::from_str(&body).unwrap();
    assert_eq!(graph.range, graph::DiffRange::Uncommitted);
    assert!(same_dir(&graph.repo_root, fixture.root()));
    let lib = graph.file("lib.rs").expect("lib.rs is in the graph");
    assert_eq!(lib.language.as_deref(), Some("rust"));
    assert_eq!(lib.hunk_notes.len(), lib.hunks.len());
    let helper = &lib.symbols[0];
    assert_eq!(
        (helper.name.as_str(), helper.kind.as_str()),
        ("helper", "function")
    );
    assert_eq!(helper.change, graph::SymbolChange::Modified);
    assert!(helper.signature_changed);
    let names = lib.names.as_ref().expect("a code file has names");
    assert_eq!(names.defines[0].name, "helper");
    let edge = &graph.edges[0];
    assert_eq!(
        (edge.from.as_str(), edge.to.as_str()),
        ("main.rs", "lib.rs")
    );
    assert!(edge.uses[0].called);
    assert_eq!(edge.uses[0].defined_at, Some(1));
}

#[test]
fn the_graph_and_a_whole_file_read_into_the_desktop_apps_diff() {
    use desktop_diff::{Code, LineKind, Row, Snippets, Syntax};
    let fixture = calls();
    // `é` is one UTF-16 unit and two bytes, so the colors after it are
    // only right if the columns are read as UTF-16.
    let new = "pub fn helper() -> u32 {\n    let s = \"é\"; // two\n    2\n}\n";
    fixture.write("lib.rs", new);
    let server = fixture.serve(&[]);
    let code = |rows: &[Row]| -> Vec<Code> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Code(code) => Some(code.clone()),
                _ => None,
            })
            .collect()
    };

    let body = server.get(&at(&fixture, "graph", "&kind=uncommitted")).body;
    let graph: graph::Graph = serde_json::from_str(&body).unwrap();
    let [file] = graph.files.as_slice() else {
        panic!("{} files", graph.files.len());
    };
    assert_eq!(file.path(), "lib.rs");
    assert_eq!(file.status, "modified");
    assert_eq!(file.language.as_deref(), Some("rust"));
    assert_eq!((file.additions, file.deletions), (2, 1));
    assert!(!file.binary && !file.generated && file.has_whole());

    let rows = desktop_diff::rows(file);
    assert_eq!(
        rows[0],
        Row::Hunk {
            from: 1,
            to: 4,
            hunk: 0
        }
    );
    let lines = code(&rows);
    let texts: Vec<_> = lines.iter().map(|c| (c.kind, c.text.as_str())).collect();
    assert_eq!(
        texts,
        [
            (LineKind::Context, "pub fn helper() -> u32 {"),
            (LineKind::Removed, "    1"),
            (LineKind::Added, "    let s = \"é\"; // two"),
            (LineKind::Added, "    2"),
            (LineKind::Context, "}"),
        ]
    );
    let added = &lines[2];
    assert_eq!((added.old_no, added.new_no), (None, Some(2)));
    let colored: Vec<_> = added
        .colors
        .iter()
        .map(|(range, syntax)| (&added.text[range.clone()], *syntax))
        .collect();
    for stretch in [
        ("let", Syntax::Keyword),
        ("\"é\"", Syntax::String),
        ("// two", Syntax::Comment),
    ] {
        assert!(colored.contains(&stretch), "{stretch:?} not in {colored:?}");
    }

    // The whole file: its lines now, with the removed one in place.
    let path = at(
        &fixture,
        "snippets",
        "&path=lib.rs&whole=true&kind=uncommitted",
    );
    let whole: Snippets = serde_json::from_str(&server.get(&path).body).unwrap();
    let whole = whole.lines();
    assert_eq!(whole.len(), 4);
    assert_eq!(code(&desktop_diff::whole_rows(&whole, file)), lines);
}

#[test]
fn the_graph_reads_the_repo_fresh_each_time() {
    // Live mode reloads the graph and must see the new edit.
    let fixture = calls();
    let server = fixture.serve(&[]);
    let path = at(&fixture, "graph", "&kind=uncommitted");
    assert_eq!(server.get(&path).json()["files"], serde_json::json!([]));

    fixture.write("main.rs", "fn main() {}\n");
    let graph = server.get(&path).json();
    assert_eq!(graph["files"][0]["new_path"], "main.rs");
}

#[test]
fn a_bad_range_is_a_bad_request() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    for rest in [
        "",
        "&kind=last_commits",
        "&kind=refs&from=HEAD",
        "&kind=nope",
    ] {
        let graph = server.get(&at(&fixture, "graph", rest));
        assert_eq!(graph.status, 400, "graph{rest}");
        let commits = server.get(&at(&fixture, "commits", rest));
        assert_eq!(commits.status, 400, "commits{rest}");
    }
    let missing = server.get(&at(&fixture, "graph", "&kind=branch&base=nope"));
    assert_eq!(missing.status, 400);
}

#[test]
fn commits_lists_a_range_oldest_first() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    commit_all(&fixture.repo, "second");
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    3\n}\n");
    commit_all(&fixture.repo, "third");
    let server = fixture.serve(&[]);

    let commits = server
        .get(&at(&fixture, "commits", "&kind=last_commits&n=2"))
        .json();
    let summaries: Vec<_> = commits
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["summary"].as_str().unwrap())
        .collect();
    assert_eq!(summaries, ["second", "third"]);

    let none = server
        .get(&at(&fixture, "commits", "&kind=uncommitted"))
        .json();
    assert_eq!(none, serde_json::json!([]));
}

#[test]
fn a_step_shows_the_range_up_to_that_commit() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    commit_all(&fixture.repo, "second");
    fixture.write("main.rs", "fn main() {}\n");
    commit_all(&fixture.repo, "third");
    let server = fixture.serve(&[]);

    let commits = server
        .get(&at(&fixture, "commits", "&kind=last_commits&n=2"))
        .json();
    let first = commits[0]["id"].as_str().unwrap();
    let graph = server
        .get(&at(
            &fixture,
            "graph",
            &format!("&kind=last_commits&n=2&step={first}"),
        ))
        .json();
    assert_eq!(graph["files"].as_array().unwrap().len(), 1);
    assert_eq!(graph["files"][0]["new_path"], "lib.rs");

    // Up to the second step: both commits. Alone: only its own change.
    let second = commits[1]["id"].as_str().unwrap();
    let paths = |extra: &str| -> Vec<String> {
        let graph = server
            .get(&at(
                &fixture,
                "graph",
                &format!("&kind=last_commits&n=2&step={second}{extra}"),
            ))
            .json();
        let mut paths: Vec<String> = graph["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["new_path"].as_str().unwrap().to_string())
            .collect();
        paths.sort();
        paths
    };
    assert_eq!(paths(""), ["lib.rs", "main.rs"]);
    assert_eq!(paths("&alone=true"), ["main.rs"]);
}

#[test]
fn history_lists_commits_newest_first() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    commit_all(&fixture.repo, "second");
    let server = fixture.serve(&[]);

    let history = server.get(&at(&fixture, "history", "")).json();
    let commits = history["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(history["head"], commits[0]["id"]);
    assert_eq!(history["more"], false);

    let one = server.get(&at(&fixture, "history", "&limit=1")).json();
    assert_eq!(one["commits"].as_array().unwrap().len(), 1);
    assert_eq!(one["more"], true);
}

#[test]
fn snippets_show_lines_around_a_use() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let snippets = server
        .get(&at(&fixture, "snippets", "&path=main.rs&lines=2"))
        .json();
    let text = snippets.to_string();
    assert!(text.contains("helper();"), "{text}");
}

#[test]
fn snippets_stay_inside_the_repo() {
    let fixture = calls();
    let outside = fixture.home.path().join("secret.txt");
    std::fs::write(&outside, "secret").unwrap();
    let server = fixture.serve(&[]);

    let up = server.get(&at(&fixture, "snippets", "&path=../secret.txt&whole=true"));
    assert_eq!(up.status, 400);
    let full = encode(&outside.to_string_lossy());
    let absolute = server.get(&at(
        &fixture,
        "snippets",
        &format!("&path={full}&whole=true"),
    ));
    assert_eq!(absolute.status, 400);
    assert!(!absolute.body.contains("secret\""), "{}", absolute.body);
}

#[test]
fn snippets_read_the_file_at_the_end_of_the_range() {
    let fixture = calls();
    fixture.write("main.rs", "fn main() {\n    helper();\n    helper();\n}\n");
    commit_all(&fixture.repo, "second");
    // On disk it is different again.
    fixture.write("main.rs", "fn main() {}\n");
    let server = fixture.serve(&[]);

    let range = "&kind=last_commits&n=1&path=main.rs&whole=true";
    let text = server
        .get(&at(&fixture, "snippets", range))
        .json()
        .to_string();
    assert_eq!(text.matches("helper();").count(), 2, "{text}");
}

#[test]
fn live_events_follow_edits() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let mut events = server.events(fixture.root());
    let first = events.next("repo");

    fixture.write("main.rs", "fn main() {}\n");
    let second = events.next("repo");
    assert_ne!(first, second);
}

#[test]
fn unknown_repos_get_an_error() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let nowhere = fixture.home.path().join("not-a-repo");
    std::fs::create_dir(&nowhere).unwrap();
    let path = format!("/api/repo?repo={}", encode(&nowhere.to_string_lossy()));
    assert_eq!(server.get(&path).status, 500);
}

/// A port nothing listens on right now.
fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

#[test]
fn the_port_comes_from_the_settings_file() {
    let fixture = calls();
    let port = free_port();
    fixture.settings(&format!(r#"{{"port":{port}}}"#));
    assert_eq!(fixture.serve(&[]).port, port);
}

#[test]
fn the_port_flag_wins_over_the_settings_file() {
    let fixture = calls();
    fixture.settings(&format!(r#"{{"port":{}}}"#, free_port()));
    let port = free_port();
    let server = fixture.serve(&["--port", &port.to_string()]);
    assert_eq!(server.port, port);
}

#[test]
fn a_taken_port_you_picked_fails_with_what_to_do() {
    let fixture = calls();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let out = fixture.run(&["--no-open", "--no-lsp", "--foreground", "--port", &port]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(&port) && err.contains("--port"), "{err}");
}

#[test]
fn the_default_port_is_used_unless_it_is_taken() {
    let fixture = calls();
    fixture.settings("");
    let default = kopling_server::DEFAULT_PORT;
    // Held by something else, maybe a canvas you have open: any free port.
    let held = std::net::TcpListener::bind(("127.0.0.1", default));
    let server = fixture.serve(&[]);
    assert_ne!(server.port, default);
    drop(server);
    if let Ok(held) = held {
        drop(held);
        assert_eq!(fixture.serve(&[]).port, default);
    }
}

#[test]
fn the_view_is_saved_in_the_settings_file() {
    let fixture = calls();
    fixture.settings(r#"{"port":0,"view":{"live":false,"widths":{"files":700,"filters":300}}}"#);
    let server = fixture.serve(&[]);
    let body = r#"{"group_by":"folder","widths":{"history":400},"reset_widths":["filters"]}"#;
    assert_eq!(server.post("/api/view", body).status, 200);
    let file = fixture
        .home
        .path()
        .join("config")
        .join("kopling/settings.json");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(saved["port"], 0);
    let widths = serde_json::json!({"files": 700, "history": 400});
    assert_eq!(
        saved["view"],
        serde_json::json!({"live": false, "group_by": "folder", "widths": widths})
    );
    // The desktop app reads it back.
    assert_eq!(server.get("/api/view").json(), saved["view"]);
    let bad = server.post("/api/view", r#"{"group_by":"tree"}"#);
    assert_eq!(bad.status, 422);
    // The Standard view, its file order and the tree's width.
    let body = r#"{"standard":true,"file_order":"reading","widths":{"tree":320}}"#;
    assert_eq!(server.post("/api/view", body).status, 200);
    let view = server.get("/api/view").json();
    assert_eq!(view["standard"], true);
    assert_eq!(view["file_order"], "reading");
    assert_eq!(view["widths"]["tree"], 320);
    assert_eq!(view["group_by"], "folder");
}

#[test]
fn reviewed_marks_are_kept_per_repo() {
    let fixture = calls();
    let server = fixture.serve(&[]);
    let path = at(&fixture, "reviewed", "");
    assert_eq!(server.get(&path).json(), serde_json::json!({}));
    let set = r#"{"set":{"lib.rs":"abc","main.rs":"def"}}"#;
    assert_eq!(server.post(&path, set).status, 200);
    let off = server.post(&path, r#"{"set":{"main.rs":null}}"#);
    assert_eq!(off.json(), serde_json::json!({"lib.rs": "abc"}));
    // Another page, or the desktop app, reads them back.
    assert_eq!(
        server.get(&path).json(),
        serde_json::json!({"lib.rs": "abc"})
    );
}

#[test]
fn the_ui_learns_which_modules_are_built_in() {
    let fixture = calls();
    // `gh` and `glab` that say no one is logged in, at once: the real
    // ones may ask the network, and wait.
    let bin = fixture.home.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["gh", "glab"] {
        let script = bin.join(name);
        std::fs::write(&script, "#!/bin/sh\necho 'not logged in' >&2\nexit 1\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut path = std::ffi::OsString::from(&bin);
    path.push(":/usr/bin:/bin");
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);
    let features = server.get("/api/features").json();
    let github = server.get("/api/github").status;
    let gitlab = server.get("/api/gitlab").status;
    let mut built = Vec::new();
    if cfg!(feature = "github") {
        built.push("github");
    }
    if cfg!(feature = "gitlab") {
        built.push("gitlab");
    }
    assert_eq!(features, serde_json::json!(built));
    assert_eq!(github, if cfg!(feature = "github") { 200 } else { 404 });
    assert_eq!(gitlab, if cfg!(feature = "gitlab") { 200 } else { 404 });
}

/// What `/api/lsp` answers, as the desktop app reads it.
#[path = "../../desktop/src/lsp/data.rs"]
#[allow(dead_code)]
mod desktop_lsp;

/// What `/api/whats-new` answers, as the desktop app reads it.
#[path = "../../desktop/src/whats_new/data.rs"]
#[allow(dead_code)]
mod desktop_whats_new;

#[test]
fn a_checked_graph_and_the_lsp_answers_read_into_the_desktop_apps_types() {
    let fixture = calls();
    fixture.write("lib.rs", "pub fn helper() -> u32 {\n    2\n}\n");
    // No server on PATH, none installed: Rust's shows as missing.
    let empty = fixture.home.path().join("empty");
    let server = fixture.serve_lsp(
        &["--lsp-timeout", "5"],
        &[
            ("KOPLING_SERVERS_DIR", empty.as_os_str()),
            ("PATH", empty.as_os_str()),
        ],
    );

    let body = server
        .get(&at(&fixture, "graph", "&kind=uncommitted&precise=true"))
        .body;
    let graph: graph::Graph = serde_json::from_str(&body).unwrap();
    let rust = graph
        .lsp
        .iter()
        .find(|s| s.language == "Rust")
        .unwrap_or_else(|| panic!("no Rust status in {body}"));
    assert!(
        matches!(rust.state, graph::LspState::Missing { .. }),
        "{rust:?}"
    );
    // Without precise, no server is asked.
    let quick = server.get(&at(&fixture, "graph", "&kind=uncommitted")).body;
    let quick: graph::Graph = serde_json::from_str(&quick).unwrap();
    assert!(quick.lsp.is_empty());

    let plan = server.get("/api/lsp/plan?language=Rust");
    assert_eq!(plan.status, 200, "{}", plan.body);
    let plan: desktop_lsp::InstallPlan = serde_json::from_str(&plan.body).unwrap();
    assert_eq!(plan.server, "rust-analyzer");
    let installs: Vec<desktop_lsp::ServerInstall> =
        serde_json::from_str(&server.get("/api/lsp/installs").body).unwrap();
    assert!(installs.is_empty());

    let all: Vec<desktop_whats_new::Section> =
        serde_json::from_str(&server.get("/api/whats-new?all=true").body).unwrap();
    assert!(all[0].version.starts_with('v'), "{:?}", all[0]);
    assert!(!all[0].body.is_empty());
}

/// Settings' types: `/api/settings`.
#[path = "../../desktop/src/settings/data.rs"]
#[allow(dead_code)]
mod desktop_settings;

/// Themes' types: `/api/theme`, and the built-in themes.
#[path = "../../desktop/src/themes/logic.rs"]
#[allow(dead_code)]
mod desktop_themes;

#[test]
fn settings_and_themes_read_into_the_desktop_apps_types() {
    let fixture = calls();
    let server = fixture.serve(&[]);

    let res = server.post("/api/settings", r#"{"key":"lsp_timeout","value":300}"#);
    assert_eq!(res.status, 200, "{}", res.body);
    let status: desktop_settings::Status = serde_json::from_str(&res.body).unwrap();
    let timeout = status
        .settings
        .iter()
        .find(|s| s.key == "lsp_timeout")
        .unwrap_or_else(|| panic!("{}", res.body));
    assert_eq!(timeout.kind(), desktop_settings::Kind::Number);
    assert_eq!(timeout.text(), "300");
    assert!(timeout.restart);
    assert!(status.file.is_some());
    let dir = status
        .settings
        .iter()
        .find(|s| s.key == "clone_dir")
        .unwrap();
    assert_eq!(dir.kind(), desktop_settings::Kind::Text);
    assert_eq!(dir.default, None);

    let new = r##"{"name":"My Nord","base":"dark","colors":{"bg":"#101010"}}"##;
    let res = server.post("/api/theme/save", new);
    assert_eq!(res.status, 200, "{}", res.body);
    let themes: desktop_themes::Themes = serde_json::from_str(&res.body).unwrap();
    assert_eq!(themes.choice.chosen, "file:my-nord");
    let [file] = themes.files.as_slice() else {
        panic!("{}", res.body);
    };
    assert_eq!(file.base, desktop_themes::Scheme::Dark);
    assert!(themes.folder.is_some());

    let choice = desktop_themes::set_color(
        &desktop_themes::Choice {
            chosen: "nord".into(),
            custom: Default::default(),
        },
        "nord",
        "accent",
        Some("orange".into()),
    );
    let res = server.post("/api/theme", &serde_json::to_string(&choice).unwrap());
    assert_eq!(res.status, 200, "{}", res.body);
    let body = server.get("/api/theme").body;
    let themes: desktop_themes::Themes = serde_json::from_str(&body).unwrap();
    assert_eq!(themes.choice, choice);
    let all = desktop_themes::all_themes(Some(&themes));
    let shown = desktop_themes::active_theme(&themes.choice.chosen, &all, false);
    assert_eq!(shown.id, "nord");
    let colors = desktop_themes::resolve(shown, themes.choice.custom.get("nord"));
    assert_eq!(
        colors["accent"],
        desktop_themes::parse_color("orange").unwrap()
    );
}

/// The first-run setup, and the agent setup from the page.
#[test]
fn onboarding_shows_once_and_lists_the_agents() {
    let fixture = calls();
    let server = fixture.serve(&[]);

    let status = server.get("/api/onboarding").json();
    assert_eq!(status["show"], true);
    // The setup asks about the tour itself, so the tour prompt waits.
    assert_eq!(server.get("/api/tutorial").json()["asked"], true);

    server.post("/api/onboarding/seen", "{}").json();
    assert_eq!(server.get("/api/onboarding").json()["show"], false);

    let tools = server.get("/api/agent-setup").json();
    let tools = tools.as_array().unwrap();
    assert_eq!(tools.len(), 4);
    assert_eq!(tools[0]["tool"], "claude_code");
    assert_eq!(tools[0]["name"], "Claude Code");

    let none = server.post("/api/agent-setup/plan", r#"{"tools":[]}"#);
    assert_eq!(none.status, 400);
    assert!(none.body.contains("no tools picked"), "{}", none.body);

    // Not `/api/agent-setup/run`: it would run the tools' own commands.
    let plan = server.post("/api/agent-setup/plan", r#"{"tools":["pi"]}"#);
    assert_eq!(plan.status, 200, "{}", plan.body);
    let plan: serde_json::Value = serde_json::from_str(&plan.body).unwrap();
    let steps = plan["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["tool"], "pi");
    assert!(plan["rules"].as_str().unwrap().contains("ready_for_review"));
}

/// GitHub's types in the app: `/api/github` and the home screen's lists.
#[cfg(feature = "github")]
#[path = "../../desktop/src/github/data.rs"]
#[allow(dead_code)]
mod desktop_github;

/// A fake `gh`, logged in to one Enterprise host, with one repo and one
/// pull request waiting for review. It never reaches a network.
#[cfg(feature = "github")]
const FAKE_GH: &str = r#"#!/bin/sh
case "$*" in
  --version) echo "gh version 2.0.0" ;;
  "auth status --json hosts")
    echo '{"hosts":{"ghe.example.com":[{"state":"success","active":true,"host":"ghe.example.com","login":"me"}]}}' ;;
  "api --hostname ghe.example.com user/repos?"*)
    echo '[{"full_name":"me/app","description":"The app","private":true,"fork":false,"pushed_at":"2026-10-24T09:30:00Z","html_url":"https://ghe.example.com/me/app"}]' ;;
  "api graphql --hostname ghe.example.com "*"review-requested:@me "*)
    echo '{"data":{"search":{"nodes":[{"number":7,"title":"Fix `it`","author":{"login":"ann"},"repository":{"nameWithOwner":"me/app"},"isDraft":true,"url":"https://ghe.example.com/me/app/pull/7","updatedAt":"2026-10-24T09:30:00Z",
           "headRefOid":"new","latestOpinionatedReviews":{"nodes":[{"state":"APPROVED","author":{"login":"bob"},"commit":{"oid":"old"}}]}}]}}}' ;;
  "api graphql --hostname ghe.example.com "*"author:@me "*) echo '{"data":{"search":{"nodes":[]}}}' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

#[cfg(feature = "github")]
#[test]
fn github_reads_into_the_desktop_apps_types() {
    use std::os::unix::fs::PermissionsExt;

    use desktop_github::{
        CloneDir, LoginState, MyPullRequests, PullRequestFilters, Repo, Status, Verdict,
    };

    let fixture = calls();
    // A user who has been through the first-run setup, which asks about
    // GitHub itself.
    fixture.state_file("onboarding-seen", "");
    let bin = fixture.home.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    std::fs::write(&gh, FAKE_GH).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(&bin);
    path.push(":/usr/bin:/bin");
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);

    let status: Status = serde_json::from_str(&server.get("/api/github").body).unwrap();
    assert!(status.installed);
    assert!(!status.asked);
    assert_eq!(status.account_on("ghe.example.com").unwrap().login, "me");

    let body = server.get("/api/github/home/repos").body;
    let repos: Vec<Repo> = serde_json::from_str(&body).unwrap();
    assert_eq!(repos[0].repo, "me/app", "{body}");
    assert!(repos[0].private);
    assert_eq!(repos[0].local, None);

    let body = server.get("/api/github/home/pull-requests").body;
    let prs: MyPullRequests = serde_json::from_str(&body).unwrap();
    let pr = &prs.review_requested[0];
    assert_eq!(
        (pr.number, pr.draft, pr.title.as_str()),
        (7, true, "Fix `it`")
    );
    assert_eq!(pr.reviews[0].state, Verdict::Approved);
    assert!(pr.reviews[0].outdated);
    assert!(prs.authored.is_empty());

    // The app's filters go in, and come back as it reads them.
    let filters = PullRequestFilters {
        hide_drafts: true,
        hide_authors: vec!["app/dependabot".into()],
        ..Default::default()
    };
    let saved = server.post(
        "/api/github/home/filters",
        &serde_json::to_string(&filters).unwrap(),
    );
    assert_eq!(saved.status, 200, "{}", saved.body);
    let read: PullRequestFilters =
        serde_json::from_str(&server.get("/api/github/home/filters").body).unwrap();
    assert_eq!(read, filters);

    let dir: CloneDir =
        serde_json::from_str(&server.get("/api/github/home/clone-dir").body).unwrap();
    assert!(dir.path.is_some());

    // No login runs: the server says so, and the app reads it as an error.
    let state = server.get("/api/github/login");
    assert_eq!(state.status, 409);
    assert!(serde_json::from_str::<LoginState>(&state.body).is_err());
}

/// A fake `gh` for a pull request under review: its reviews, its line
/// comments with a reaction and a resolved thread, the repo's open pull
/// requests, and a review sent back. It never reaches a network.
#[cfg(feature = "github")]
const FAKE_REVIEW_GH: &str = r#"#!/bin/sh
case "$*" in
  *"--input -"*) cat > /dev/null ;;
esac
case "$*" in
  "api graphql --hostname ghe.example.com "*"viewer { login }"*)
    echo '{"data":{"viewer":{"login":"me"},"repository":{"pullRequest":{"number":7,"title":"Fix `it`","url":"https://ghe.example.com/me/app/pull/7","author":{"login":"ann"},"state":"OPEN","isDraft":false,"headRefName":"fix","baseRefName":"main","headRefOid":"new","latestOpinionatedReviews":{"nodes":[{"state":"CHANGES_REQUESTED","author":{"login":"cy"},"commit":{"oid":"new"}}]}}}}}' ;;
  "api graphql --hostname ghe.example.com "*"pullRequests(states: OPEN"*)
    echo '{"data":{"repository":{"pullRequests":{"nodes":[{"number":7,"title":"Fix it","author":{"login":"ann"},"headRefName":"fix","baseRefName":"main","isDraft":true,"url":"https://ghe.example.com/me/app/pull/7","updatedAt":"2026-11-14T09:00:00Z","headRefOid":"new","latestOpinionatedReviews":{"nodes":[]}}]}}}}' ;;
  "api --hostname ghe.example.com --paginate repos/me/app/pulls/7/comments"*)
    echo '{"id":1,"in_reply_to_id":null,"path":"lib.rs","line":2,"side":"RIGHT","body":"Why?","user":{"login":"bob"},"created_at":"2026-11-14T09:00:00Z","html_url":"https://ghe.example.com/me/app/pull/7#discussion_r1","reactions":{"total_count":2,"+1":2,"heart":0}}'
    echo '{"id":2,"in_reply_to_id":1,"path":"lib.rs","line":2,"side":"RIGHT","body":"Because.","user":{"login":"ann"},"created_at":"2026-11-14T10:00:00Z","html_url":"https://ghe.example.com/me/app/pull/7#discussion_r2","reactions":{}}' ;;
  "api --hostname ghe.example.com graphql "*"reviewThreads"*)
    echo '{"id":1,"resolved":true,"mine":["THUMBS_UP"]}'
    echo '{"id":2,"resolved":true,"mine":[]}' ;;
  "api --hostname ghe.example.com --method POST repos/me/app/pulls/7/reviews "*) echo '{}' ;;
  "api --hostname ghe.example.com --method POST repos/me/app/pulls/7/comments --input -")
    echo '{"id":3,"in_reply_to_id":null,"path":"lib.rs","line":1,"side":"LEFT","body":"Gone?","user":{"login":"me"},"created_at":"2026-11-15T09:00:00Z","html_url":"https://ghe.example.com/me/app/pull/7#discussion_r3"}' ;;
  *) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

#[cfg(feature = "github")]
#[test]
fn a_pull_request_review_reads_into_the_desktop_apps_types() {
    use std::os::unix::fs::PermissionsExt;

    use desktop_comments::{Comment, ReactionKind};
    use desktop_github::{Done, RepoPull, ReviewInfo, Verdict};

    let fixture = calls();
    let root = fixture.root();
    common::git(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://ghe.example.com/me/app.git",
        ],
    );
    common::git(root, &["update-ref", "refs/kopling/pr/7", "HEAD"]);
    let bin = fixture.home.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let gh = bin.join("gh");
    std::fs::write(&gh, FAKE_REVIEW_GH).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(&bin);
    path.push(":/usr/bin:/bin");
    let server = fixture.serve_with_env(&[], &[("PATH", &path)]);

    let body = server
        .get(&at(&fixture, "host/review-info", "&number=7"))
        .body;
    let info: ReviewInfo = serde_json::from_str(&body).expect(&body);
    assert_eq!((info.number, info.viewer.as_str()), (7, "me"));
    assert_eq!(info.title, "Fix `it`");
    // The downloaded commit isn't GitHub's newest.
    assert!(!info.up_to_date);
    assert_eq!(info.reviews[0].state, Verdict::ChangesRequested);

    let body = server.get(&at(&fixture, "host/change-requests", "")).body;
    let pulls: Vec<RepoPull> = serde_json::from_str(&body).expect(&body);
    assert_eq!((pulls[0].number, pulls[0].draft), (7, true));
    assert_eq!(
        (pulls[0].head.as_str(), pulls[0].base.as_str()),
        ("fix", "main")
    );

    let body = server.get(&at(&fixture, "host/comments", "&number=7")).body;
    let comments: Vec<Comment> = serde_json::from_str(&body).expect(&body);
    assert_eq!(comments.len(), 2);
    let (root_c, answer) = (&comments[0], &comments[1]);
    assert!(root_c.resolved, "a resolved thread, on its first comment");
    assert!(!answer.resolved);
    assert_eq!(answer.reply_to, Some(1));
    assert_eq!(root_c.reactions[0].kind, ReactionKind::ThumbsUp);
    assert_eq!(
        (root_c.reactions[0].count, root_c.reactions[0].mine),
        (2, true)
    );
    assert!(root_c.url.ends_with("discussion_r1"));

    let posted = server.post(
        &at(&fixture, "host/comment-on-line", ""),
        r#"{"number":7,"comment":{"path":"lib.rs","line":1,"side":"old","body":"Gone?"}}"#,
    );
    let posted: Comment = serde_json::from_str(&posted.body).expect(&posted.body);
    assert_eq!(posted.side, desktop_comments::CommentSide::Old);
    assert_eq!(posted.author, "me");

    let done = server.post(
        &at(&fixture, "host/review", ""),
        r#"{"number":7,"verdict":"approve","body":""}"#,
    );
    let done: Done = serde_json::from_str(&done.body).expect(&done.body);
    assert_eq!(done.message, "Approved #7.");
}
