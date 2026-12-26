//! What the canvas draws, after the toggles are applied.
//! `fixtures/views.json` holds the expected views, and `cargo test`
//! checks them.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::Input;
use crate::types::{Edge, File, Grouping, Repo, SameEdit, Use, Workspace, dir_of};

/// A group of files with the same edit needs this many shown files.
const BATCH_FILES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub show_generated: bool,
    /// Tests, fixtures, mocks and stories. Shown unless switched off,
    /// also when the browser doesn't send it.
    #[serde(default = "shown")]
    pub show_tests: bool,
    pub show_outside: bool,
    pub grouping: Grouping,
}

fn shown() -> bool {
    true
}

impl Default for Options {
    fn default() -> Self {
        Self {
            show_generated: false,
            show_tests: true,
            show_outside: false,
            grouping: Grouping::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct View {
    pub repos: Vec<Repo>,
    pub files: Vec<File>,
    pub ghosts: Vec<Ghost>,
    /// Controllers outside the diff that changed code calls, in any repo.
    pub servers: Vec<Server>,
    /// Links between changed files, plus ghost -> changed file links.
    pub edges: Vec<Edge>,
    pub grouping: Grouping,
    /// The box each file sits in, by path: a folder, or in Flow its
    /// repo's key, empty with one repo.
    pub homes: Vec<(String, String)>,
    /// In Flow, groups of files whose whole diff is the same edit, with
    /// only the files shown. Each has 3 or more. Empty in Folders.
    #[serde(default)]
    pub batches: Vec<SameEdit>,
}

/// A file outside the diff that uses changed code.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Ghost {
    pub path: String,
    /// Changed file -> the names this file uses from it, and where.
    pub uses: Vec<(String, Vec<GhostUse>)>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct GhostUse {
    pub name: String,
    /// Lines in the ghost file, from 1.
    pub lines: Vec<u32>,
}

/// A controller outside the diff, and the operations changed code calls
/// on it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Server {
    pub path: String,
    pub operations: Vec<String>,
}

/// The key of the repo with a box that `path` is in, or empty.
fn repo_key<'a>(repos: &'a [Repo], path: &str) -> &'a str {
    repo_of_path(repos, path).map_or("", |r| r.key.as_str())
}

/// The repo with a box that `path` is in, if the canvas shows several.
pub(crate) fn repo_of_path<'a>(repos: &'a [Repo], path: &str) -> Option<&'a Repo> {
    if repos.len() < 2 {
        return None;
    }
    repos
        .iter()
        .find(|r| path.starts_with(&format!("{}/", r.key)))
}

/// Where each file and outside file sits. See [`View::homes`].
pub fn homes_of(
    files: &[File],
    ghosts: &[Ghost],
    servers: &[Server],
    grouping: Grouping,
    repos: &[Repo],
) -> Vec<(String, String)> {
    match grouping {
        Grouping::Folder => files
            .iter()
            .map(|f| (f.path().to_string(), dir_of(f.path()).to_string()))
            .collect(),
        Grouping::Flow | Grouping::Diff => files
            .iter()
            .map(File::path)
            .chain(ghosts.iter().map(|g| g.path.as_str()))
            .chain(servers.iter().map(|s| s.path.as_str()))
            .map(|p| (p.to_string(), repo_key(repos, p).to_string()))
            .collect(),
    }
}

/// Files outside the diff that use changed symbols, sorted by path.
pub fn find_ghosts(files: &[File]) -> Vec<Ghost> {
    let mut ghosts: Vec<Ghost> = Vec::new();
    for file in files {
        for symbol in &file.symbols {
            for outside in &symbol.used_elsewhere {
                let at = match ghosts.iter().position(|g| g.path == outside.path) {
                    Some(at) => at,
                    None => {
                        ghosts.push(Ghost {
                            path: outside.path.clone(),
                            uses: Vec::new(),
                        });
                        ghosts.len() - 1
                    }
                };
                let ghost = &mut ghosts[at];
                let uses = match ghost.uses.iter().position(|(to, _)| to == file.path()) {
                    Some(i) => &mut ghost.uses[i].1,
                    None => {
                        ghost.uses.push((file.path().to_string(), Vec::new()));
                        &mut ghost.uses.last_mut().expect("pushed above").1
                    }
                };
                if !uses.iter().any(|u| u.name == symbol.name) {
                    uses.push(GhostUse {
                        name: symbol.name.clone(),
                        lines: outside.lines.clone(),
                    });
                }
            }
        }
    }
    ghosts.sort_by(|a, b| a.path.cmp(&b.path));
    ghosts
}

pub fn build_view(graph: &Workspace, options: Options) -> View {
    let files: Vec<File> = graph
        .files
        .iter()
        .filter(|f| options.show_generated || !f.generated)
        .filter(|f| options.show_tests || !f.test)
        .cloned()
        .collect();
    let mut visible: BTreeSet<&str> = files.iter().map(File::path).collect();
    // Controllers outside the diff show when visible code calls them.
    let mut servers: Vec<Server> = Vec::new();
    for edge in &graph.edges {
        if !graph.endpoints.iter().any(|e| e.path == edge.to)
            || !visible.contains(edge.from.as_str())
        {
            continue;
        }
        let at = match servers.iter().position(|s| s.path == edge.to) {
            Some(at) => at,
            None => {
                servers.push(Server {
                    path: edge.to.clone(),
                    operations: Vec::new(),
                });
                servers.len() - 1
            }
        };
        let ops = &mut servers[at].operations;
        for u in &edge.uses {
            if !ops.contains(&u.name) {
                ops.push(u.name.clone());
            }
        }
    }
    for server in &mut servers {
        server.operations.sort();
    }
    visible.extend(servers.iter().map(|s| s.path.as_str()));
    let mut edges: Vec<Edge> = graph
        .edges
        .iter()
        .filter(|e| visible.contains(e.from.as_str()) && visible.contains(e.to.as_str()))
        .cloned()
        .collect();

    let ghosts = if options.show_outside {
        find_ghosts(&graph.files)
    } else {
        Vec::new()
    };
    for ghost in &ghosts {
        for (to, uses) in &ghost.uses {
            edges.push(Edge {
                from: ghost.path.clone(),
                to: to.clone(),
                uses: uses
                    .iter()
                    .map(|u| Use {
                        name: u.name.clone(),
                        changed: true,
                        confirmed: true,
                        lines: u.lines.clone(),
                        called: false,
                        defined_at: None,
                        operation: None,
                    })
                    .collect(),
            });
        }
    }
    let homes = homes_of(&files, &ghosts, &servers, options.grouping, &graph.repos);
    let batches = match options.grouping {
        Grouping::Flow | Grouping::Diff => graph
            .same_edits
            .iter()
            .map(|s| SameEdit {
                label: s.label.clone(),
                paths: s
                    .paths
                    .iter()
                    .filter(|p| visible.contains(p.as_str()))
                    .cloned()
                    .collect(),
            })
            .filter(|s| s.paths.len() >= BATCH_FILES)
            .collect(),
        _ => Vec::new(),
    };
    View {
        repos: graph.repos.clone(),
        files,
        ghosts,
        servers,
        edges,
        grouping: options.grouping,
        homes,
        batches,
    }
}

impl View {
    /// What to lay out, with `opened` files showing their functions.
    pub fn input(&self, opened: Vec<String>, expanded: Vec<String>) -> Input {
        Input {
            repos: self.repos.clone(),
            files: self.files.clone(),
            ghosts: self.ghosts.iter().map(|g| g.path.clone()).collect(),
            servers: self.servers.iter().map(|s| s.path.clone()).collect(),
            edges: self.edges.clone(),
            grouping: self.grouping,
            homes: self.homes.clone(),
            batches: self.batches.clone(),
            opened,
            expanded,
            rows: Vec::new(),
            wide: Vec::new(),
            direction: Default::default(),
        }
    }
}
