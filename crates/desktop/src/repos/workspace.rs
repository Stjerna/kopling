//! Several repos on one canvas: each repo's graph with its key in front
//! of its paths, and all of them in one, with API calls linked across
//! them. No GPUI.

use std::sync::Arc;

use kopling_canvas as canvas;

use super::contracts::{self, ContractFile};
use crate::graph::{FileNode, Graph};

/// The folder's name at the end of `path`.
pub fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

/// Short, unique keys for repos: their folder names, numbered when two
/// match. Empty with one repo.
pub fn repo_keys(roots: &[&str]) -> Vec<String> {
    if roots.len() < 2 {
        return roots.iter().map(|_| String::new()).collect();
    }
    let mut seen: std::collections::HashMap<&str, usize> = Default::default();
    roots
        .iter()
        .map(|root| {
            let name = base_name(root);
            let n = seen.entry(name).or_default();
            *n += 1;
            match *n {
                1 => name.to_string(),
                n => format!("{name}-{n}"),
            }
        })
        .collect()
}

/// `path` with the repo's key in front, if it has one.
pub fn prefixed(key: &str, path: &str) -> String {
    match key {
        "" => path.to_string(),
        key => format!("{key}/{path}"),
    }
}

/// A canvas path's path in its repo: without the key in front.
pub fn own<'a>(key: &str, path: &'a str) -> &'a str {
    match key {
        "" => path,
        key => path
            .strip_prefix(key)
            .and_then(|p| p.strip_prefix('/'))
            .unwrap_or(path),
    }
}

/// The index of the repo a canvas path belongs to, of repos with these
/// keys.
pub fn part_of<S: AsRef<str>>(keys: &[S], path: &str) -> Option<usize> {
    if keys.len() == 1 {
        return Some(0);
    }
    keys.iter().position(|k| {
        let k = k.as_ref();
        path.len() > k.len() && path.starts_with(k) && path.as_bytes()[k.len()] == b'/'
    })
}

fn prefix_file(key: &str, file: &FileNode) -> FileNode {
    let mut f = file.clone();
    let p = |path: &mut String| *path = prefixed(key, path);
    f.old_path.iter_mut().for_each(p);
    f.new_path.iter_mut().for_each(p);
    f.tests.iter_mut().for_each(p);
    for note in &mut f.hunk_notes {
        for m in &mut note.moves {
            p(&mut m.path);
        }
    }
    for s in &mut f.symbols {
        for u in &mut s.used_elsewhere {
            p(&mut u.path);
        }
    }
    f
}

/// `graph` with `key` in front of every path in it. The same graph with
/// no key.
pub fn prefix_graph(key: &str, mut graph: Graph) -> Graph {
    if key.is_empty() {
        return graph;
    }
    let p = |path: &mut String| *path = prefixed(key, path);
    graph.files = graph
        .files
        .iter()
        .map(|f| Arc::new(prefix_file(key, f)))
        .collect();
    for e in &mut graph.edges {
        p(&mut e.from);
        p(&mut e.to);
    }
    graph.contracts.iter_mut().for_each(|c| p(&mut c.path));
    graph.endpoints.iter_mut().for_each(|e| p(&mut e.path));
    for s in &mut graph.same_edits {
        s.paths.iter_mut().for_each(p);
    }
    graph
}

/// The canvas crate's copy of a graph, with `key` in front of every path.
pub fn prefix_workspace(key: &str, mut ws: canvas::Workspace) -> canvas::Workspace {
    if key.is_empty() {
        return ws;
    }
    let p = |path: &mut String| *path = prefixed(key, path);
    for f in &mut ws.files {
        f.old_path.iter_mut().for_each(p);
        f.new_path.iter_mut().for_each(p);
        f.tests.iter_mut().for_each(p);
        for s in &mut f.symbols {
            for u in &mut s.used_elsewhere {
                p(&mut u.path);
            }
        }
    }
    for e in &mut ws.edges {
        p(&mut e.from);
        p(&mut e.to);
    }
    ws.endpoints.iter_mut().for_each(|e| p(&mut e.path));
    for s in &mut ws.same_edits {
        s.paths.iter_mut().for_each(p);
    }
    ws
}

/// The API links between the repos' files: from code that calls an
/// operation to the code that serves it. `graphs` have their keys in
/// front already.
pub fn api_links(graphs: &[&Graph], keys: &[String]) -> Vec<crate::graph::Edge> {
    let repo_of = |path: &str| {
        part_of(keys, path)
            .map(|i| keys[i].clone())
            .unwrap_or_default()
    };
    let mut files: Vec<ContractFile> = Vec::new();
    for g in graphs {
        files.extend(contracts::contract_files(&g.files, repo_of));
    }
    for g in graphs {
        files.extend(g.contracts.iter().map(|c| ContractFile {
            path: c.path.clone(),
            repo: repo_of(&c.path),
            contract: Some(&c.contract),
            names: None,
            routes: &[],
        }));
    }
    for g in graphs {
        files.extend(contracts::endpoint_files(&g.endpoints, repo_of));
    }
    contracts::api_edges(&files)
}

/// The repos' graphs in one, with API links. Files stay shared with the
/// repos' graphs. `graphs` have their keys in front already.
pub fn merge_graphs(graphs: &[&Graph], links: &[crate::graph::Edge]) -> Graph {
    let first = graphs.first();
    let mut edges: Vec<_> = graphs.iter().flat_map(|g| g.edges.clone()).collect();
    contracts::merge_edges(&mut edges, links.to_vec());
    Graph {
        repo_root: first.map(|g| g.repo_root.clone()).unwrap_or_default(),
        range: first.map(|g| g.range.clone()).unwrap_or_default(),
        files: graphs.iter().flat_map(|g| g.files.clone()).collect(),
        edges,
        lsp: graphs.iter().flat_map(|g| g.lsp.clone()).collect(),
        contracts: graphs.iter().flat_map(|g| g.contracts.clone()).collect(),
        endpoints: graphs.iter().flat_map(|g| g.endpoints.clone()).collect(),
        same_edits: graphs.iter().flat_map(|g| g.same_edits.clone()).collect(),
    }
}

/// The canvas crate's copies in one, with the same API links.
pub fn merge_workspaces(
    parts: Vec<canvas::Workspace>,
    repos: Vec<canvas::Repo>,
    links: &[crate::graph::Edge],
) -> canvas::Workspace {
    let mut out = canvas::Workspace {
        repos,
        ..Default::default()
    };
    for ws in parts {
        out.files.extend(ws.files);
        out.edges.extend(ws.edges);
        out.endpoints.extend(ws.endpoints);
        out.same_edits.extend(ws.same_edits);
    }
    for link in links {
        let uses = link.uses.iter().map(|u| canvas::Use {
            name: u.name.clone(),
            changed: u.changed,
            confirmed: u.confirmed,
            lines: u.lines.clone(),
            called: u.called,
            defined_at: u.defined_at,
            operation: u.operation.clone(),
        });
        match out
            .edges
            .iter_mut()
            .find(|e| e.from == link.from && e.to == link.to)
        {
            Some(same) => same.uses.extend(uses),
            None => out.edges.push(canvas::Edge {
                from: link.from.clone(),
                to: link.to.clone(),
                uses: uses.collect(),
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{
        ChangedSymbol, DiffRange, Edge, HunkKind, HunkNote, Move, MoveWay, OutsideUse, SameEdit,
        SymbolChange,
    };

    fn file(path: &str) -> FileNode {
        FileNode {
            status: "modified".into(),
            old_path: Some(path.into()),
            new_path: Some(path.into()),
            ..Default::default()
        }
    }

    fn graph(root: &str, files: Vec<FileNode>, edges: Vec<Edge>) -> Graph {
        Graph {
            repo_root: root.into(),
            range: DiffRange::default(),
            files: files.into_iter().map(Arc::new).collect(),
            edges,
            lsp: Vec::new(),
            contracts: Vec::new(),
            endpoints: Vec::new(),
            same_edits: Vec::new(),
        }
    }

    #[test]
    fn keys_are_empty_with_one_repo() {
        assert_eq!(repo_keys(&["/code/web"]), [""]);
    }

    #[test]
    fn keys_are_folder_names_numbered_when_two_match() {
        assert_eq!(
            repo_keys(&["/code/web", "/old/web/", "/code/api"]),
            ["web", "web-2", "api"]
        );
        assert_eq!(base_name("C:\\code\\api"), "api");
    }

    fn merged() -> (Graph, Vec<String>) {
        let mut app = file("app.ts");
        app.symbols = vec![ChangedSymbol {
            name: "a".into(),
            kind: "function".into(),
            change: SymbolChange::Modified,
            start_line: 1,
            end_line: 2,
            used_elsewhere: vec![OutsideUse {
                path: "x.ts".into(),
                lines: vec![1],
            }],
            unused: false,
            signature_changed: false,
            fields: Vec::new(),
        }];
        app.hunk_notes = vec![HunkNote {
            kind: HunkKind::Moved,
            rename: None,
            moves: vec![Move {
                way: MoveWay::To,
                lines: vec![1],
                path: "lib.ts".into(),
                there: vec![2],
            }],
        }];
        let edge = Edge {
            from: "app.ts".into(),
            to: "lib.ts".into(),
            uses: Vec::new(),
        };
        let web = graph("/code/web", vec![app], vec![edge]);
        let mut main = file("main.rs");
        main.tests = Some("lib.rs".into());
        let mut api = graph("/code/api", vec![main], Vec::new());
        api.same_edits = vec![SameEdit {
            label: "added `x`".into(),
            paths: vec!["a.rs".into(), "b.rs".into(), "c.rs".into()],
        }];
        let keys = repo_keys(&["/code/web", "/code/api"]);
        let web = prefix_graph(&keys[0], web);
        let api = prefix_graph(&keys[1], api);
        (merge_graphs(&[&web, &api], &[]), keys)
    }

    #[test]
    fn puts_each_repos_key_in_front_of_its_paths() {
        let (ws, _) = merged();
        let paths: Vec<_> = ws.files.iter().map(|f| f.path()).collect();
        assert_eq!(paths, ["web/app.ts", "api/main.rs"]);
        assert_eq!(ws.files[0].symbols[0].used_elsewhere[0].path, "web/x.ts");
        assert_eq!(ws.files[1].tests.as_deref(), Some("api/lib.rs"));
        assert_eq!(
            (ws.edges[0].from.as_str(), ws.edges[0].to.as_str()),
            ("web/app.ts", "web/lib.ts")
        );
        assert_eq!(ws.files[0].hunk_notes[0].moves[0].path, "web/lib.ts");
        assert_eq!(ws.same_edits[0].paths, ["api/a.rs", "api/b.rs", "api/c.rs"]);
    }

    #[test]
    fn finds_where_to_read_a_canvas_path_from() {
        let (_, keys) = merged();
        assert_eq!(part_of(&keys, "api/main.rs"), Some(1));
        assert_eq!(own(&keys[1], "api/main.rs"), "main.rs");
        assert_eq!(part_of(&keys, "other/x.ts"), None);
        // A key is a whole folder name, not the start of one.
        assert_eq!(part_of(&keys, "apix/main.rs"), None);
    }

    #[test]
    fn leaves_paths_alone_with_one_repo() {
        let web = graph("/code/web", vec![file("app.ts")], Vec::new());
        let keys = repo_keys(&["/code/web"]);
        let single = prefix_graph(&keys[0], web);
        assert_eq!(single.files[0].path(), "app.ts");
        assert_eq!(part_of(&keys, "app.ts"), Some(0));
        assert_eq!(own(&keys[0], "app.ts"), "app.ts");
    }
}
