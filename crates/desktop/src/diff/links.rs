//! What links the open file to others: where a name it uses is defined,
//! who calls a symbol whose head changed, and jumps to lines in another
//! file. No GPUI.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use crate::graph::{ChangedSymbol, Edge, FileNode, LineKind, SymbolChange};

pub use crate::diff::data::Side;

impl Side {
    /// The side a file's own lines count in: the new one, unless the file
    /// was deleted.
    pub fn of(file: &FileNode) -> Side {
        if file.new_path.is_none() {
            Side::Old
        } else {
            Side::New
        }
    }

    /// Where a symbol's lines count: in the old file for a removed one.
    pub fn of_symbol(symbol: &ChangedSymbol) -> Side {
        if symbol.change == SymbolChange::Removed {
            Side::Old
        } else {
            Side::New
        }
    }
}

/// A request to open a file at some lines, like where it uses a name or
/// defines it. They show in the file's code, flashed.
#[derive(Debug, Clone, PartialEq)]
pub struct Jump {
    pub path: String,
    /// Lines in `path`. Empty when they weren't found: the file opens at
    /// the top.
    pub lines: Vec<u32>,
    /// `None` takes the file's own side.
    pub side: Option<Side>,
}

/// Where a name used on a line is defined.
#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    pub path: String,
    pub name: String,
    /// `None` when the graph links the file but didn't find the line.
    pub line: Option<u32>,
    /// A language server confirmed it, not just a name match.
    pub confirmed: bool,
}

/// By line, then by name: where the name is defined.
pub type Definitions = HashMap<u32, HashMap<String, Definition>>;

/// The names in `file` that Ctrl+click can follow to their definition,
/// from what the graph knows already: calls to functions the file defines
/// itself, mentions of types it defines, and names it uses from the files
/// in `outgoing`. Lines are in
/// the new file, or the old one if it was deleted.
///
/// A name linked to two places keeps a confirmed link over a name match,
/// and its own file over another file's name match.
pub fn definitions<'a>(
    file: &FileNode,
    outgoing: impl IntoIterator<Item = &'a Edge>,
) -> Definitions {
    let mut found = Definitions::new();
    let mut add = |line: u32, def: Definition| {
        let names = found.entry(line).or_default();
        let better = names
            .get(&def.name)
            .is_none_or(|had| def.confirmed && !had.confirmed);
        if better {
            names.insert(def.name.clone(), def);
        }
    };

    let here = file.path();
    if let Some(names) = &file.names {
        let defines: HashMap<&str, u32> = names
            .defines
            .iter()
            .filter_map(|d| Some((d.name.as_str(), *d.lines.first()?)))
            .collect();
        for call in &names.calls {
            let Some(&line) = defines.get(call.name.as_str()) else {
                continue;
            };
            for &at in &call.lines {
                if at != line {
                    add(
                        at,
                        Definition {
                            path: here.to_string(),
                            name: call.name.clone(),
                            line: Some(line),
                            confirmed: false,
                        },
                    );
                }
            }
        }
        // Types are mentioned, not called: `fn total(o: &Order)`.
        let types: HashMap<&str, u32> = names
            .defines_types
            .iter()
            .filter_map(|d| Some((d.name.as_str(), *d.lines.first()?)))
            .collect();
        for mention in names.types.iter().chain(&names.calls) {
            let Some(&line) = types.get(mention.name.as_str()) else {
                continue;
            };
            for &at in mention.lines.iter().filter(|&&at| at != line) {
                add(
                    at,
                    Definition {
                        path: here.to_string(),
                        name: mention.name.clone(),
                        line: Some(line),
                        confirmed: false,
                    },
                );
            }
        }
    }

    for edge in outgoing {
        // An API call names an operation, not something in the code.
        for u in edge.uses.iter().filter(|u| u.operation.is_none()) {
            for &at in &u.lines {
                add(
                    at,
                    Definition {
                        path: edge.to.clone(),
                        name: u.name.clone(),
                        line: u.defined_at,
                        confirmed: u.confirmed,
                    },
                );
            }
        }
    }
    found
}

/// The types `file` mentions that nothing links yet, each with the first
/// line it is on: what to ask a language server about, for types defined
/// in files the diff didn't touch. Sorted by name.
pub fn unlinked_types(file: &FileNode, defs: &Definitions) -> Vec<(String, u32)> {
    let Some(names) = file.names.as_ref().filter(|_| file.new_path.is_some()) else {
        return Vec::new();
    };
    let own: HashSet<&str> = names
        .defines_types
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    let mut out: Vec<(String, u32)> = names
        .types
        .iter()
        .filter(|t| !own.contains(t.name.as_str()))
        .filter_map(|t| {
            let line = t
                .lines
                .iter()
                .copied()
                .find(|l| defs.get(l).is_none_or(|n| !n.contains_key(&t.name)))?;
            Some((t.name.clone(), line))
        })
        .collect();
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// `defs` with the places a language server found for the types `file`
/// mentions, on every line they are mentioned. A link it had stays.
pub fn add_found(defs: &mut Definitions, file: &FileNode, found: &[(String, String, u32)]) {
    let Some(names) = &file.names else {
        return;
    };
    let here = file.path();
    for (name, path, line) in found {
        let Some(mention) = names.types.iter().find(|t| &t.name == name) else {
            continue;
        };
        for &at in &mention.lines {
            // Not the definition itself.
            if path == here && at == *line {
                continue;
            }
            defs.entry(at)
                .or_default()
                .entry(name.clone())
                .or_insert_with(|| Definition {
                    path: path.clone(),
                    name: name.clone(),
                    line: Some(*line),
                    confirmed: true,
                });
        }
    }
}

/// The edges with only API calls (`api`), or only names.
pub fn only<'a>(edges: impl IntoIterator<Item = &'a Edge>, api: bool) -> Vec<Edge> {
    edges
        .into_iter()
        .map(|e| Edge {
            uses: e
                .uses
                .iter()
                .filter(|u| u.operation.is_some() == api)
                .cloned()
                .collect(),
            ..e.clone()
        })
        .filter(|e| !e.uses.is_empty())
        .collect()
}

/// Whole-word places of `names` in `text`, as byte ranges, in order and
/// apart. A word is made of ASCII letters, digits and `_`, as `\b` in
/// JavaScript. At one place the longest name wins.
pub fn name_places<'a>(text: &str, names: &[&'a str]) -> Vec<(Range<usize>, &'a str)> {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let starts_word = at == 0 || !word(bytes[at - 1]);
        let hit = starts_word
            .then(|| {
                names
                    .iter()
                    .filter(|n| !n.is_empty() && text[at..].starts_with(**n))
                    .filter(|n| bytes.get(at + n.len()).is_none_or(|&b| !word(b)))
                    .max_by_key(|n| n.len())
            })
            .flatten();
        match hit {
            Some(name) => {
                out.push((at..at + name.len(), *name));
                at += name.len();
            }
            None => {
                // On to the next character.
                at += text[at..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    out
}

/// The stretches of `colors` inside `range`, moved to start at 0: the
/// colors of one piece of a line.
pub fn clip<T: Copy>(colors: &[(Range<usize>, T)], range: Range<usize>) -> Vec<(Range<usize>, T)> {
    colors
        .iter()
        .filter_map(|(r, t)| {
            let (start, end) = (r.start.max(range.start), r.end.min(range.end));
            (start < end).then(|| (start - range.start..end - range.start, *t))
        })
        .collect()
}

/// A file that uses a symbol, and the lines where it does.
#[derive(Debug, Clone, PartialEq)]
pub struct Caller {
    pub path: String,
    pub lines: Vec<u32>,
}

/// A symbol whose head changed, and who calls it.
#[derive(Debug, Clone, PartialEq)]
pub struct Broken {
    /// Callers the diff didn't touch where they use it. They may break.
    pub stale: Vec<Caller>,
    /// Callers in the diff whose uses of it all changed too.
    pub updated: Vec<Caller>,
}

/// Where the diff changed a file, on the new side.
#[derive(Default)]
struct Touched {
    /// Lines it added.
    added: HashSet<u32>,
    /// Where it removed lines: the new line just before each cut, 0 at
    /// the top.
    cuts: Vec<u32>,
}

impl Touched {
    fn of(file: &FileNode) -> Touched {
        let mut touched = Touched::default();
        for h in &file.hunks {
            let mut before = h.new_start.saturating_sub(1);
            for l in &h.lines {
                if l.kind == LineKind::Removed {
                    if touched.cuts.last() != Some(&before) {
                        touched.cuts.push(before);
                    }
                    continue;
                }
                let Some(no) = l.new_no else { continue };
                if l.kind == LineKind::Added {
                    touched.added.insert(no);
                }
                before = no;
            }
        }
        touched
    }

    /// The diff added a line from `start` to `end`, or removed one
    /// between them.
    fn changed_in(&self, start: u32, end: u32) -> bool {
        (start..=end).any(|l| self.added.contains(&l))
            || self.cuts.iter().any(|&c| c >= start && c < end)
    }
}

/// Who calls each of `path`'s symbols whose head changed, by name:
/// changed files that link to its name, and files outside the diff. A
/// caller is updated when the diff changed every call to the name (or
/// every use, if no call was seen). A call over several lines, like a
/// JSX tag, changes when any line in it does. Callers of a removed symbol
/// are never updated: they still use it.
pub fn head_callers(
    files: &[Arc<FileNode>],
    edges: &[Edge],
    path: &str,
) -> HashMap<String, Broken> {
    let mut out = HashMap::new();
    let Some(file) = files.iter().find(|f| f.path() == path) else {
        return out;
    };
    let by_path: HashMap<&str, &FileNode> = files.iter().map(|f| (f.path(), &**f)).collect();
    let mut touched: HashMap<&str, Touched> = HashMap::new();
    for symbol in file.symbols.iter().filter(|s| s.signature_changed) {
        let mut broken = Broken {
            stale: Vec::new(),
            updated: Vec::new(),
        };
        for e in edges.iter().filter(|e| e.to == path) {
            let Some(from) = by_path.get(e.from.as_str()) else {
                continue;
            };
            for u in e.uses.iter().filter(|u| u.name == symbol.name) {
                let names = from.names.as_ref();
                // Where it is called, when Tree-sitter saw a call: an
                // import line needs no change when a signature does.
                let calls: HashSet<u32> = names
                    .and_then(|n| n.calls.iter().find(|c| c.name == u.name))
                    .map(|c| c.lines.iter().copied().collect())
                    .unwrap_or_default();
                let called: Vec<u32> = u
                    .lines
                    .iter()
                    .copied()
                    .filter(|l| calls.contains(l))
                    .collect();
                let sites = if called.is_empty() {
                    u.lines.clone()
                } else {
                    called
                };
                let spans: HashMap<u32, u32> = names
                    .map(|n| {
                        n.call_spans
                            .iter()
                            .filter(|c| c.name == u.name)
                            .map(|c| (c.start, c.end))
                            .collect()
                    })
                    .unwrap_or_default();
                let there = touched
                    .entry(e.from.as_str())
                    .or_insert_with(|| Touched::of(from));
                let done = symbol.change != SymbolChange::Removed
                    && !sites.is_empty()
                    && sites
                        .iter()
                        .all(|&l| there.changed_in(l, spans.get(&l).copied().unwrap_or(l)));
                let caller = Caller {
                    path: e.from.clone(),
                    lines: sites,
                };
                if done {
                    broken.updated.push(caller);
                } else {
                    broken.stale.push(caller);
                }
            }
        }
        for u in &symbol.used_elsewhere {
            broken.stale.push(Caller {
                path: u.path.clone(),
                lines: u.lines.clone(),
            });
        }
        out.insert(symbol.name.clone(), broken);
    }
    out
}

/// How many places callers use the name, and how many of those the diff
/// updated: their lines, at least one each.
pub fn call_sites(b: &Broken) -> (usize, usize) {
    let sites =
        |callers: &[Caller]| -> usize { callers.iter().map(|c| c.lines.len().max(1)).sum() };
    let updated = sites(&b.updated);
    (updated + sites(&b.stale), updated)
}

/// Like "1 call site" or "3 call sites".
pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// After "signature changed": how many call sites, and how many the diff
/// updated.
pub fn call_count(callers: Option<&Broken>) -> String {
    let Some(callers) = callers else {
        return String::new();
    };
    match call_sites(callers) {
        (0, _) => " · no call sites found".into(),
        (all, updated) => format!(
            " · {}, {updated} updated",
            plural(all, "call site", "call sites")
        ),
    }
}

/// The file's name, from its path.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// For each path: when another path in `paths` has the same file name,
/// just enough of its folder to tell them apart, like `a/`. Else empty.
pub fn folder_hints(paths: &[&str]) -> HashMap<String, String> {
    let parts: Vec<(&str, Vec<&str>)> =
        paths.iter().map(|p| (*p, p.split('/').collect())).collect();
    let tail = |segs: &[&str], n: usize| segs[segs.len().saturating_sub(n)..].join("/");
    parts
        .iter()
        .map(|(path, segs)| {
            let clashes = |n: usize| {
                parts
                    .iter()
                    .any(|(other, o)| other != path && tail(o, n) == tail(segs, n))
            };
            let mut take = 1;
            while take < segs.len() && clashes(take) {
                take += 1;
            }
            let hint = if take > 1 {
                format!("{}/", segs[segs.len() - take..segs.len() - 1].join("/"))
            } else {
                String::new()
            };
            (path.to_string(), hint)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{CallSpan, CodeNames, Hunk, Line, NameAt, OutsideUse, Use};

    fn file(path: &str) -> FileNode {
        FileNode {
            status: "modified".into(),
            old_path: Some(path.into()),
            new_path: Some(path.into()),
            ..FileNode::default()
        }
    }

    fn names(defines: &[(&str, u32)], calls: &[(&str, &[u32])]) -> CodeNames {
        CodeNames {
            defines: defines
                .iter()
                .map(|(name, line)| NameAt {
                    name: name.to_string(),
                    lines: vec![*line],
                })
                .collect(),
            calls: calls
                .iter()
                .map(|(name, lines)| NameAt {
                    name: name.to_string(),
                    lines: lines.to_vec(),
                })
                .collect(),
            types: vec![],
            defines_types: vec![],
            call_spans: vec![],
        }
    }

    fn edge(from: &str, to: &str, name: &str, lines: &[u32]) -> Edge {
        Edge {
            from: from.into(),
            to: to.into(),
            uses: vec![Use {
                name: name.into(),
                changed: true,
                confirmed: true,
                lines: lines.to_vec(),
                called: false,
                defined_at: Some(1),
                operation: None,
            }],
        }
    }

    fn symbol(name: &str) -> ChangedSymbol {
        ChangedSymbol {
            name: name.into(),
            kind: "function".into(),
            change: SymbolChange::Modified,
            start_line: 1,
            end_line: 1,
            used_elsewhere: vec![],
            unused: false,
            signature_changed: true,
            fields: vec![],
        }
    }

    fn hunk(lines: Vec<Line>) -> Hunk {
        Hunk {
            old_start: 1,
            old_lines: lines.iter().filter(|l| l.old_no.is_some()).count() as u32,
            new_start: 1,
            new_lines: lines.iter().filter(|l| l.new_no.is_some()).count() as u32,
            lines,
        }
    }

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>) -> Line {
        Line {
            kind,
            old_no,
            new_no,
            content: String::new(),
        }
    }

    #[test]
    fn definitions_link_calls_to_functions_the_file_defines_itself() {
        let mut f = file("a.ts");
        f.names = Some(names(&[("build", 10)], &[("build", &[3, 10, 20])]));
        let found = definitions(&f, []);
        assert_eq!(
            found[&3]["build"],
            Definition {
                path: "a.ts".into(),
                name: "build".into(),
                line: Some(10),
                confirmed: false
            }
        );
        assert_eq!(found[&20]["build"].line, Some(10));
        // Not the definition itself.
        assert!(!found.contains_key(&10));
    }

    #[test]
    fn definitions_link_mentions_of_types_the_file_defines_itself() {
        let mut f = file("model.rs");
        let mut n = names(&[], &[("Order", &[12])]);
        let at = |name: &str, lines: &[u32]| NameAt {
            name: name.into(),
            lines: lines.to_vec(),
        };
        n.defines_types = vec![at("Order", &[2])];
        n.types = vec![at("Order", &[2, 8]), at("String", &[3])];
        f.names = Some(n);
        let found = definitions(&f, []);
        // A type annotation, and a call like `Order(...)`.
        for line in [8, 12] {
            assert_eq!(
                found[&line]["Order"],
                Definition {
                    path: "model.rs".into(),
                    name: "Order".into(),
                    line: Some(2),
                    confirmed: false
                }
            );
        }
        // Not the definition itself, nor a type defined somewhere else.
        assert!(!found.contains_key(&2));
        assert!(!found.contains_key(&3));
    }

    #[test]
    fn unlinked_types_are_asked_about_once_each() {
        let at = |name: &str, lines: &[u32]| NameAt {
            name: name.into(),
            lines: lines.to_vec(),
        };
        let mut f = file("handler.rs");
        let mut n = names(&[], &[]);
        n.defines_types = vec![at("Local", &[1])];
        n.types = vec![
            at("Order", &[4, 9]),
            at("Local", &[1, 6]),
            at("Linked", &[7]),
            at("Item", &[3]),
        ];
        f.names = Some(n);
        let mut defs = Definitions::new();
        defs.entry(7).or_default().insert(
            "Linked".into(),
            Definition {
                path: "lib.rs".into(),
                name: "Linked".into(),
                line: Some(2),
                confirmed: true,
            },
        );
        // Not its own types, nor ones linked already.
        assert_eq!(
            unlinked_types(&f, &defs),
            [("Item".to_string(), 3), ("Order".to_string(), 4)]
        );
        // A deleted file's names aren't on the new side.
        f.new_path = None;
        assert!(unlinked_types(&f, &defs).is_empty());
    }

    #[test]
    fn found_types_link_every_line_they_are_mentioned_on() {
        let mut f = file("handler.rs");
        let mut n = names(&[], &[]);
        n.types = vec![NameAt {
            name: "Order".into(),
            lines: vec![4, 9],
        }];
        f.names = Some(n);
        let mut defs = Definitions::new();
        add_found(
            &mut defs,
            &f,
            &[
                ("Order".into(), "models/order.rs".into(), 3),
                ("Gone".into(), "x.rs".into(), 1),
            ],
        );
        for line in [4, 9] {
            assert_eq!(
                defs[&line]["Order"],
                Definition {
                    path: "models/order.rs".into(),
                    name: "Order".into(),
                    line: Some(3),
                    confirmed: true
                }
            );
        }
        assert_eq!(defs.len(), 2);
    }

    #[test]
    fn definitions_leave_out_calls_to_functions_defined_somewhere_unknown() {
        let mut f = file("a.ts");
        f.names = Some(names(&[], &[("fetch", &[3])]));
        assert!(definitions(&f, []).is_empty());
    }

    #[test]
    fn definitions_link_names_used_from_other_files() {
        let mut e = edge("a.ts", "b.ts", "helper", &[4, 7]);
        e.uses[0].defined_at = Some(12);
        let found = definitions(&file("a.ts"), [&e]);
        assert_eq!(
            found[&4]["helper"],
            Definition {
                path: "b.ts".into(),
                name: "helper".into(),
                line: Some(12),
                confirmed: true
            }
        );
        assert_eq!(found[&7]["helper"].path, "b.ts");
    }

    #[test]
    fn definitions_skip_api_calls_which_name_an_operation() {
        let mut e = edge("a.ts", "api.yaml", "getOrder", &[3]);
        e.uses[0].operation = Some("GET /orders".into());
        assert!(definitions(&file("a.ts"), [&e]).is_empty());
    }

    #[test]
    fn definitions_prefer_a_confirmed_link_then_the_files_own() {
        let mut f = file("a.ts");
        f.names = Some(names(&[("parse", 9)], &[("parse", &[2])]));
        let mut guess = edge("a.ts", "b.ts", "parse", &[2]);
        guess.uses[0].confirmed = false;
        assert_eq!(definitions(&f, [&guess])[&2]["parse"].path, "a.ts");
        let sure = edge("a.ts", "c.ts", "parse", &[2]);
        assert_eq!(definitions(&f, [&guess, &sure])[&2]["parse"].path, "c.ts");
    }

    #[test]
    fn only_splits_api_calls_from_names() {
        let mut e = edge("a.ts", "b.ts", "x", &[1]);
        let mut api = e.uses[0].clone();
        api.operation = Some("GET /x".into());
        e.uses.push(api);
        assert_eq!(only([&e], true)[0].uses.len(), 1);
        assert_eq!(only([&e], false)[0].uses[0].operation, None);
        assert!(only([&edge("a", "b", "x", &[1])], true).is_empty());
    }

    #[test]
    fn names_are_found_as_whole_words() {
        let text = "let charged = charge(x) + recharge(y); charge_it(); charge";
        let places = name_places(text, &["charge"]);
        let found: Vec<&str> = places.iter().map(|(r, _)| &text[r.clone()]).collect();
        assert_eq!(found, ["charge", "charge"]);
        assert_eq!(places[0].0.start, 14);
        // Bytes after letters outside ASCII, and the longest name first.
        let places = name_places("é→ ab abc", &["ab", "abc"]);
        assert_eq!(places, [(6..8, "ab"), (9..12, "abc")]);
        assert!(name_places("x", &[""]).is_empty());
    }

    #[test]
    fn a_pieces_colors_are_clipped_to_it() {
        let colors = [(0..3, 'k'), (4..9, 's'), (10..12, 'n')];
        assert_eq!(clip(&colors, 2..6), [(0..1, 'k'), (2..4, 's')]);
        assert_eq!(clip(&colors, 9..10), []);
    }

    #[test]
    fn head_callers_count_call_sites_and_the_ones_the_diff_updated() {
        let mut run = symbol("run");
        run.used_elsewhere = vec![OutsideUse {
            path: "far.ts".into(),
            lines: vec![7, 9],
        }];
        let mut lib = file("lib.ts");
        lib.symbols = vec![
            run,
            ChangedSymbol {
                signature_changed: false,
                ..symbol("body")
            },
        ];
        let mut new = file("new.ts");
        new.hunks = vec![hunk(vec![line(LineKind::Added, None, Some(1))])];
        let mut old = file("old.ts");
        old.hunks = vec![hunk(vec![line(LineKind::Context, Some(1), Some(1))])];
        let files = vec![Arc::new(lib), Arc::new(new), Arc::new(old)];
        let edges = [
            edge("new.ts", "lib.ts", "run", &[1]),
            edge("old.ts", "lib.ts", "run", &[1]),
        ];
        let heads = head_callers(&files, &edges, "lib.ts");
        assert_eq!(heads.keys().collect::<Vec<_>>(), ["run"]);
        assert_eq!(call_sites(&heads["run"]), (4, 1));
        assert_eq!(
            call_count(Some(&heads["run"])),
            " · 4 call sites, 1 updated"
        );
        assert_eq!(call_count(None), "");
    }

    #[test]
    fn callers_count_only_the_lines_that_call_the_name_not_its_import() {
        let mut lib = file("lib.ts");
        lib.symbols = vec![symbol("run")];
        let mut user = file("use.ts");
        user.names = Some(names(&[], &[("run", &[1])]));
        user.hunks = vec![hunk(vec![line(LineKind::Added, None, Some(1))])];
        let files = vec![Arc::new(lib), Arc::new(user)];
        // Line 9 is the import, which the diff didn't touch.
        let edges = [edge("use.ts", "lib.ts", "run", &[1, 9])];
        assert_eq!(
            call_sites(&head_callers(&files, &edges, "lib.ts")["run"]),
            (1, 1)
        );
    }

    #[test]
    fn calls_over_several_lines_change_when_a_line_inside_them_goes() {
        // Lines 1 to 4, with the old line 3 removed and none added.
        let cut = hunk(vec![
            line(LineKind::Context, Some(1), Some(1)),
            line(LineKind::Context, Some(2), Some(2)),
            line(LineKind::Removed, Some(3), None),
            line(LineKind::Context, Some(4), Some(3)),
        ]);
        let sites = |end: u32| {
            let mut panel = file("Panel.tsx");
            panel.symbols = vec![symbol("Panel")];
            let mut user = file("use.tsx");
            let mut n = names(&[], &[("Panel", &[1])]);
            n.call_spans = vec![CallSpan {
                name: "Panel".into(),
                start: 1,
                end,
            }];
            user.names = Some(n);
            user.hunks = vec![cut.clone()];
            let files = vec![Arc::new(panel), Arc::new(user)];
            let edges = [edge("use.tsx", "Panel.tsx", "Panel", &[1])];
            call_sites(&head_callers(&files, &edges, "Panel.tsx")["Panel"])
        };
        assert_eq!(sites(3), (1, 1));
        // Not a removed line just past their end.
        assert_eq!(sites(2), (1, 0));
    }

    #[test]
    fn callers_of_a_removed_symbol_are_never_updated() {
        let mut lib = file("lib.ts");
        lib.symbols = vec![ChangedSymbol {
            change: SymbolChange::Removed,
            ..symbol("run")
        }];
        let mut user = file("use.ts");
        user.hunks = vec![hunk(vec![line(LineKind::Added, None, Some(1))])];
        let files = vec![Arc::new(lib), Arc::new(user)];
        let edges = [edge("use.ts", "lib.ts", "run", &[1])];
        assert_eq!(
            call_sites(&head_callers(&files, &edges, "lib.ts")["run"]),
            (1, 0)
        );
        assert_eq!(
            call_count(Some(&Broken {
                stale: vec![],
                updated: vec![]
            })),
            " · no call sites found"
        );
    }

    #[test]
    fn folder_hints_tell_files_with_the_same_name_apart() {
        let hints = folder_hints(&[
            "src/a/index.ts",
            "src/b/index.ts",
            "src/lib.ts",
            "x/y/index.ts",
        ]);
        assert_eq!(hints["src/a/index.ts"], "a/");
        assert_eq!(hints["x/y/index.ts"], "y/");
        assert_eq!(hints["src/lib.ts"], "");
        let deep = folder_hints(&["p/a/x.ts", "q/a/x.ts"]);
        assert_eq!(deep["p/a/x.ts"], "p/a/");
        assert_eq!(file_name("src/a/index.ts"), "index.ts");
    }
}
