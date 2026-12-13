//! The file panel for a file outside the diff: one that uses changed
//! code (a dashed card), or a controller that changed code calls: the
//! files it links to, then the code around each line that uses changed
//! code, or that serves a called endpoint. No GPUI.

use std::collections::{BTreeMap, HashSet};

use kopling_canvas::view::{Ghost, View};

use super::data::Block;
use super::sections::{self, End, Item, Sections};
use crate::graph::{Edge, Graph, Use};

/// What the code rows of the excerpts need: each block's header, the
/// marked lines, and the names to outline on them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Excerpts {
    pub labels: Vec<String>,
    pub hits: HashSet<u32>,
    pub marks: Vec<String>,
}

/// Which kind of outside file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// It uses code the diff changed.
    Uses,
    /// A controller whose endpoints changed code calls.
    Provides,
    /// Opened from ⌘+click on a name it defines: the whole file shows,
    /// with no card on the canvas.
    Visit,
}

/// What the panel shows of a file outside the diff.
#[derive(Debug, Clone, PartialEq)]
pub struct Outside {
    pub path: String,
    pub kind: Kind,
    /// For `Uses`: from this file to each changed file it uses, with the
    /// names (Imports). For `Provides`: from the changed code that calls
    /// it (Provides).
    pub edges: Vec<Edge>,
    /// The lines to show, and what each uses: names, or the operations
    /// its endpoint serves.
    pub lines: BTreeMap<u32, Vec<String>>,
    /// The names to outline on those lines: what it uses.
    pub marks: Vec<String>,
}

impl Outside {
    /// A file that uses changed code. `defined` finds the line a name is
    /// defined at in a changed file, so a name opens it there.
    pub fn of_ghost(ghost: &Ghost, defined: impl Fn(&str, &str) -> Option<u32>) -> Outside {
        let mut lines: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        for (_, uses) in &ghost.uses {
            for u in uses {
                for line in &u.lines {
                    lines.entry(*line).or_default().push(u.name.clone());
                }
            }
        }
        let edges = ghost
            .uses
            .iter()
            .map(|(to, uses)| Edge {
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
                        defined_at: defined(to, &u.name),
                        operation: None,
                    })
                    .collect(),
            })
            .collect();
        Outside {
            path: ghost.path.clone(),
            kind: Kind::Uses,
            edges,
            lines,
            marks: crate::cards::face::ghost_names(ghost)
                .into_iter()
                .map(str::to_string)
                .collect(),
        }
    }

    /// A controller, and the changed code that calls it.
    pub fn of_server(path: &str, incoming: Vec<Edge>) -> Outside {
        let mut lines: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        for u in incoming.iter().flat_map(|e| &e.uses) {
            let (Some(line), Some(op)) = (u.defined_at, &u.operation) else {
                continue;
            };
            let ops = lines.entry(line).or_default();
            if !ops.contains(op) {
                ops.push(op.clone());
            }
        }
        Outside {
            path: path.to_string(),
            kind: Kind::Provides,
            edges: incoming,
            lines,
            marks: Vec::new(),
        }
    }

    /// A file ⌘+click opened at the line where it defines a name.
    pub fn visit(path: &str, line: Option<u32>) -> Outside {
        Outside {
            path: path.to_string(),
            kind: Kind::Visit,
            edges: Vec::new(),
            lines: line.map(|l| (l, Vec::new())).into_iter().collect(),
            marks: Vec::new(),
        }
    }

    /// The outside file at `path` on the canvas, if it is one.
    pub fn find(view: &View, graph: &Graph, path: &str) -> Option<Outside> {
        if let Some(ghost) = view.ghosts.iter().find(|g| g.path == path) {
            return Some(Outside::of_ghost(ghost, |file, name| {
                let s = graph.file(file)?.symbols.iter().find(|s| s.name == name)?;
                Some(s.start_line)
            }));
        }
        view.servers.iter().find(|s| s.path == path)?;
        // Calls from the changed files that show, as the canvas links them.
        let shown: HashSet<&str> = view.files.iter().map(|f| f.path()).collect();
        let incoming = graph
            .edges
            .iter()
            .filter(|e| e.to == path && shown.contains(e.from.as_str()))
            .cloned()
            .collect();
        Some(Outside::of_server(path, incoming))
    }

    /// What the header says under the name.
    pub fn sub(&self) -> &'static str {
        match self.kind {
            Kind::Uses => {
                "Not changed in this diff. It uses code that did change, so it may need a look too."
            }
            Kind::Provides => "Not changed in this diff, but changed code consumes its endpoints.",
            Kind::Visit => "Not changed in this diff.",
        }
    }

    /// Where the editor opens it: the first line it shows, else 1.
    pub fn first_line(&self) -> u32 {
        self.lines.keys().next().copied().unwrap_or(1)
    }

    /// The lines to ask the server for, in order.
    pub fn wanted(&self) -> Vec<u32> {
        self.lines.keys().copied().collect()
    }

    /// The header of a block, from its marked lines: "Lines 3, 5: uses
    /// a, b" for a file that uses changed code, or the operations for a
    /// controller.
    pub fn label(&self, hits: &[u32]) -> String {
        let used = hits
            .iter()
            .flat_map(|l| self.lines.get(l).into_iter().flatten());
        match self.kind {
            Kind::Uses => {
                let mut names: Vec<&str> = Vec::new();
                for name in used {
                    if !names.contains(&name.as_str()) {
                        names.push(name);
                    }
                }
                let nos: Vec<String> = hits.iter().map(u32::to_string).collect();
                format!(
                    "{} {}: uses {}",
                    if hits.len() == 1 { "Line" } else { "Lines" },
                    nos.join(", "),
                    names.join(", ")
                )
            }
            Kind::Provides => used.cloned().collect::<Vec<_>>().join(", "),
            Kind::Visit => String::new(),
        }
    }

    /// Each block's header, and the marked lines of all of them.
    pub fn labels(&self, blocks: &[Block]) -> (Vec<String>, HashSet<u32>) {
        let mut all = HashSet::new();
        let labels = blocks
            .iter()
            .map(|b| {
                let hits: Vec<u32> = b.lines.iter().filter(|l| l.hit).map(|l| l.no).collect();
                all.extend(hits.iter().copied());
                self.label(&hits)
            })
            .collect();
        (labels, all)
    }

    /// What the code rows need, from the excerpts the server sent.
    pub fn excerpts(&self, blocks: &[Block]) -> Excerpts {
        let (labels, hits) = self.labels(blocks);
        Excerpts {
            labels,
            hits,
            marks: self.marks.clone(),
        }
    }

    /// The rows above the code: the linked files, then the code's title.
    pub fn sections(&self, columns: usize) -> Sections {
        let mut out = Sections::default();
        let (title, end, code) = match self.kind {
            Kind::Uses => ("Imports", End::To, "References"),
            Kind::Provides => ("Provides", End::From, "Endpoints"),
            // The whole file: nothing above it.
            Kind::Visit => return out,
        };
        sections::push_list(&mut out, title, end, self.edges.clone(), columns);
        out.items.push(Item::Title(code));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::data::WholeLine;
    use kopling_canvas::view::GhostUse;

    fn ghost() -> Ghost {
        let used = |name: &str, lines: &[u32]| GhostUse {
            name: name.into(),
            lines: lines.to_vec(),
        };
        Ghost {
            path: "app/main.ts".into(),
            uses: vec![
                (
                    "lib/a.ts".into(),
                    vec![used("run", &[4, 9]), used("stop", &[9])],
                ),
                ("lib/b.ts".into(), vec![used("run", &[2])]),
            ],
        }
    }

    fn call(from: &str, op: &str, line: Option<u32>) -> Edge {
        Edge {
            from: from.into(),
            to: "api/Users.java".into(),
            uses: vec![Use {
                name: op.into(),
                changed: false,
                confirmed: true,
                lines: vec![7],
                called: true,
                defined_at: line,
                operation: Some(op.into()),
            }],
        }
    }

    #[test]
    fn a_file_that_uses_changed_code_lists_its_uses() {
        let o = Outside::of_ghost(&ghost(), |file, name| {
            (file == "lib/a.ts" && name == "run").then_some(12)
        });
        assert_eq!(o.kind, Kind::Uses);
        assert_eq!(o.wanted(), [2, 4, 9]);
        assert_eq!(o.first_line(), 2);
        assert_eq!(o.marks, ["run", "stop"]);
        assert_eq!(o.edges.len(), 2);
        assert_eq!(o.edges[0].to, "lib/a.ts");
        assert_eq!(o.edges[0].uses[0].defined_at, Some(12));
        assert_eq!(o.edges[0].uses[1].defined_at, None);
        assert!(o.edges[0].uses.iter().all(|u| u.changed));
        assert_eq!(o.label(&[9]), "Line 9: uses run, stop");
        assert_eq!(o.label(&[2, 4]), "Lines 2, 4: uses run");
    }

    #[test]
    fn its_sections_are_imports_then_references() {
        let o = Outside::of_ghost(&ghost(), |_, _| None);
        let s = o.sections(80);
        assert_eq!(s.items.first(), Some(&Item::Title("Imports")));
        assert_eq!(s.items.last(), Some(&Item::Title("References")));
        assert_eq!(s.lists[0].end, End::To);
        assert_eq!(s.lists[0].other(1), "lib/b.ts");
    }

    #[test]
    fn a_controller_lists_its_endpoints_by_line() {
        let o = Outside::of_server(
            "api/Users.java",
            vec![
                call("web/a.ts", "GET /users", Some(20)),
                call("web/b.ts", "GET /users", Some(20)),
                call("web/b.ts", "POST /users", Some(31)),
                call("web/c.ts", "DELETE /users", None),
            ],
        );
        assert_eq!(o.kind, Kind::Provides);
        assert_eq!(o.wanted(), [20, 31]);
        assert_eq!(o.label(&[20, 31]), "GET /users, POST /users");
        let s = o.sections(80);
        assert_eq!(s.items.first(), Some(&Item::Title("Provides")));
        assert_eq!(s.items.last(), Some(&Item::Title("Endpoints")));
        assert_eq!(s.lists[0].end, End::From);
    }

    #[test]
    fn a_controller_nobody_calls_on_a_line_opens_at_the_top() {
        let o = Outside::of_server("api/Users.java", vec![]);
        assert!(o.wanted().is_empty());
        assert_eq!(o.first_line(), 1);
        assert_eq!(o.sections(80).items, [Item::Title("Endpoints")]);
    }

    #[test]
    fn each_block_is_labelled_by_its_marked_lines() {
        let o = Outside::of_ghost(&ghost(), |_, _| None);
        let line = |no: u32, hit: bool| WholeLine {
            no,
            hit,
            ..Default::default()
        };
        let blocks = vec![
            Block {
                lines: vec![line(1, false), line(2, true), line(3, false), line(4, true)],
            },
            Block {
                lines: vec![line(9, true)],
            },
        ];
        let (labels, hits) = o.labels(&blocks);
        assert_eq!(labels, ["Lines 2, 4: uses run", "Line 9: uses run, stop"]);
        assert_eq!(hits, HashSet::from([2, 4, 9]));
    }
}
