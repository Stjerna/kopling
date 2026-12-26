//! The links to draw: between files, or between functions in opened
//! files.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::types::{Edge, File, SymbolChange, Use};

pub fn file_id(path: &str) -> String {
    format!("file:{path}")
}

pub fn symbol_id(path: &str, index: usize) -> String {
    format!("sym:{path}#{index}")
}

/// A drawn link.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub id: String,
    /// Canvas node ids: a file, or a function inside an opened file.
    pub source: String,
    pub target: String,
    /// The files at either end, for selection and dimming.
    pub from: String,
    pub to: String,
    pub uses: Vec<Use>,
    /// Names in `uses` the diff added to `to`: new code shared from it.
    pub added: Vec<String>,
    /// The two ends use each other. One line, with an arrow at each end,
    /// stands for both, and `uses` holds the names going both ways.
    pub two_way: bool,
}

impl Link {
    /// Whether it uses or is used by the changed function `name` of the
    /// file at `path`, on lines `start` to `end`.
    pub fn touches(&self, path: &str, name: &str, start: u32, end: u32) -> bool {
        let defined = self.to == path || (self.two_way && self.from == path);
        // A two-way link's lines may be in either file.
        let calls = self.from == path && !self.two_way;
        self.uses.iter().any(|u| {
            defined && u.name == name || calls && u.lines.iter().any(|l| (start..=end).contains(l))
        })
    }
}

/// True when the diff added a `name` symbol to `file`.
fn added_in(file: Option<&File>, name: &str) -> bool {
    file.is_some_and(|f| {
        f.symbols
            .iter()
            .any(|s| s.name == name && s.change == SymbolChange::Added)
    })
}

/// The innermost changed symbol around `line`, like a method inside a
/// class.
fn enclosing(file: &File, line: u32) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, s) in file.symbols.iter().enumerate() {
        if s.change == SymbolChange::Removed || line < s.start_line || line > s.end_line {
            continue;
        }
        let size = s.end_line - s.start_line;
        let smaller = best.is_none_or(|b| {
            let b = &file.symbols[b];
            size < b.end_line - b.start_line
        });
        if smaller {
            best = Some(i);
        }
    }
    best
}

/// The changed symbol named `name`, preferring one that still exists.
fn definition(file: &File, name: &str) -> Option<usize> {
    let symbols = &file.symbols;
    symbols
        .iter()
        .position(|s| s.name == name && s.change != SymbolChange::Removed)
        .or_else(|| symbols.iter().position(|s| s.name == name))
}

/// An opened file's calls to its own changed functions, as an edge from
/// the file to itself.
fn calls_inside(file: &File) -> Edge {
    let uses = file
        .calls
        .iter()
        .map(|c| Use {
            name: c.name.clone(),
            changed: true,
            confirmed: false,
            lines: c.lines.clone(),
            called: true,
            defined_at: definition(file, &c.name).map(|i| file.symbols[i].start_line),
            operation: None,
        })
        .collect();
    Edge {
        from: file.path().to_string(),
        to: file.path().to_string(),
        uses,
    }
}

/// The links to draw. For opened files, a link starts at the changed
/// function the use sits in and ends at the changed function it names.
/// Uses outside any changed function start at the file itself. Inside an
/// opened file, a changed function that calls another gets a link to it.
/// Two files that use each other get one two-way link, unless
/// `one_way`: then a link each way, so each knows which lines are whose.
pub fn links(
    files: &[File],
    edges: &[Edge],
    opened: &BTreeSet<String>,
    one_way: bool,
) -> Vec<Link> {
    let by_path: HashMap<&str, &File> = files.iter().map(|f| (f.path(), f)).collect();
    let inside: Vec<Edge> = files
        .iter()
        .filter(|f| !f.calls.is_empty() && opened.contains(f.path()))
        .map(calls_inside)
        .collect();
    let opened_file = |path: &str| {
        if opened.contains(path) {
            by_path.get(path).copied()
        } else {
            None
        }
    };
    let mut merged: Vec<Link> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for edge in edges.iter().chain(&inside) {
        let own = edge.from == edge.to;
        let from_file = opened_file(&edge.from);
        let to_file = opened_file(&edge.to);
        for u in &edge.uses {
            // An API call may end at code named differently from the
            // operation, like a route: then at the function around its line.
            let def = to_file.and_then(|f| {
                definition(f, &u.name).or_else(|| match (&u.operation, u.defined_at) {
                    (Some(_), Some(line)) => enclosing(f, line),
                    _ => None,
                })
            });
            let target = match def {
                Some(i) => symbol_id(&edge.to, i),
                None if own => continue,
                None => file_id(&edge.to),
            };
            let mut sources: Vec<String> = Vec::new();
            for &line in &u.lines {
                let source = match from_file.and_then(|f| enclosing(f, line)) {
                    Some(i) => symbol_id(&edge.from, i),
                    // A call inside a file joins two of its functions, or
                    // nothing: never the card to its own function.
                    None if own => continue,
                    None => file_id(&edge.from),
                };
                let to_itself = own && source == target;
                if !to_itself && !sources.contains(&source) {
                    sources.push(source);
                }
            }
            if sources.is_empty() && own {
                continue;
            }
            if sources.is_empty() {
                sources.push(file_id(&edge.from));
            }
            for source in sources {
                let id = format!("link:{source}->{target}");
                let at = *index.entry(id.clone()).or_insert_with(|| {
                    merged.push(Link {
                        id,
                        source,
                        target: target.clone(),
                        from: edge.from.clone(),
                        to: edge.to.clone(),
                        uses: Vec::new(),
                        added: Vec::new(),
                        two_way: false,
                    });
                    merged.len() - 1
                });
                let link = &mut merged[at];
                if !link.uses.iter().any(|x| x.name == u.name) {
                    link.uses.push(u.clone());
                    if added_in(by_path.get(edge.to.as_str()).copied(), &u.name) {
                        link.added.push(u.name.clone());
                    }
                }
            }
        }
    }
    if one_way {
        return merged;
    }
    // Two links between the same ends, one each way, become one, so the
    // layout doesn't turn one back around the cards.
    let mut out: Vec<Link> = Vec::new();
    let mut kept: HashMap<(String, String), usize> = HashMap::new();
    for link in merged {
        if let Some(&back) = kept.get(&(link.target.clone(), link.source.clone())) {
            let back = &mut out[back];
            back.two_way = true;
            for u in link.uses {
                if !back.uses.iter().any(|b| b.name == u.name) {
                    back.uses.push(u);
                }
            }
            for a in link.added {
                if !back.added.contains(&a) {
                    back.added.push(a);
                }
            }
            continue;
        }
        kept.insert((link.source.clone(), link.target.clone()), out.len());
        out.push(link);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{edge, file, symbol};
    use crate::types::Call;

    fn caller() -> File {
        let mut f = file("main.ts");
        f.symbols = vec![symbol("main", SymbolChange::Modified, 1, 5)];
        f
    }

    fn callee() -> File {
        let mut f = file("lib.ts");
        f.symbols = vec![
            symbol("old", SymbolChange::Removed, 1, 10),
            symbol("helper", SymbolChange::Added, 1, 10),
        ];
        f
    }

    fn opened(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn joins_files_while_they_are_closed() {
        let all = links(
            &[caller(), callee()],
            &[edge("main.ts", "lib.ts", &["helper"])],
            &opened(&[]),
            false,
        );
        assert_eq!(all[0].source, file_id("main.ts"));
        assert_eq!(all[0].target, file_id("lib.ts"));
        assert_eq!(all[0].added, ["helper"]);
        assert!(!all[0].two_way);
    }

    #[test]
    fn joins_the_functions_inside_opened_files() {
        let edges = [edge("main.ts", "lib.ts", &["helper"])];
        let all = links(
            &[caller(), callee()],
            &edges,
            &opened(&["main.ts", "lib.ts"]),
            false,
        );
        assert_eq!(all[0].source, symbol_id("main.ts", 0));
        assert_eq!(all[0].target, symbol_id("lib.ts", 1));
    }

    #[test]
    fn starts_at_the_file_for_uses_outside_any_changed_function() {
        let mut e = edge("main.ts", "lib.ts", &["helper"]);
        e.uses[0].lines = vec![9];
        let all = links(&[caller(), callee()], &[e], &opened(&["main.ts"]), false);
        assert_eq!(all[0].source, file_id("main.ts"));
    }

    #[test]
    fn ends_an_api_call_at_the_function_around_its_route() {
        let mut e = edge("main.ts", "lib.ts", &["getOrder"]);
        e.uses[0].operation = Some("GET /orders/{id}".into());
        e.uses[0].defined_at = Some(4);
        let all = links(&[caller(), callee()], &[e], &opened(&["lib.ts"]), false);
        assert_eq!(all[0].target, symbol_id("lib.ts", 1));
    }

    #[test]
    fn joins_functions_that_call_each_other_inside_an_opened_file() {
        let mut f = file("lib.ts");
        f.symbols = vec![
            symbol("run", SymbolChange::Modified, 1, 5),
            symbol("helper", SymbolChange::Added, 7, 9),
        ];
        f.calls = vec![
            Call {
                name: "helper".into(),
                lines: vec![3],
            },
            // A function calling itself gets no line.
            Call {
                name: "helper".into(),
                lines: vec![8],
            },
        ];
        let all = links(std::slice::from_ref(&f), &[], &opened(&["lib.ts"]), false);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].source, symbol_id("lib.ts", 0));
        assert_eq!(all[0].target, symbol_id("lib.ts", 1));
        assert_eq!(
            (all[0].from.as_str(), all[0].to.as_str()),
            ("lib.ts", "lib.ts")
        );

        assert!(links(&[f], &[], &opened(&[]), false).is_empty());
    }

    #[test]
    fn merges_names_that_run_between_the_same_two_ends() {
        let edges = [edge("main.ts", "lib.ts", &["helper", "other"])];
        let all = links(&[caller(), callee()], &edges, &opened(&[]), false);
        assert_eq!(all.len(), 1);
        let names: Vec<_> = all[0].uses.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["helper", "other"]);
    }

    #[test]
    fn draws_two_files_that_use_each_other_as_one_two_way_link() {
        let edges = [
            edge("main.ts", "lib.ts", &["helper"]),
            edge("lib.ts", "main.ts", &["main"]),
        ];
        let all = links(&[caller(), callee()], &edges, &opened(&[]), false);
        assert_eq!(all.len(), 1);
        assert!(all[0].two_way);
        let names: Vec<_> = all[0].uses.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["helper", "main"]);

        let both = links(&[caller(), callee()], &edges, &opened(&[]), true);
        assert_eq!(both.len(), 2);
        assert!(both.iter().all(|l| !l.two_way));
    }
}
