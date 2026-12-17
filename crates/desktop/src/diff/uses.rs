//! Where a name the open file defines is used: what ⌘+click on its
//! definition lists. In the diff first, then in files it didn't touch,
//! where a caller that wasn't updated hides. No GPUI.
//!
//! The graph knows the uses Tree-sitter matched by name, and the ones a
//! language server confirmed for changed symbols. A language server asked
//! on the click (see `/api/references`) confirms those, drops the name
//! matches it didn't find, and adds the ones it found that the graph
//! missed, like `x.method()` calls, which name matches leave out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use super::links::Definition;
use crate::graph::{Edge, FileNode, LineKind};

/// What the diff did to the line a use is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Removed,
    /// In a changed file, on a line the diff didn't touch.
    Unchanged,
    /// In a file the diff didn't touch.
    Outside,
}

/// One place where the name is used.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// A canvas path.
    pub path: String,
    /// From 1: in the new file, or in the old one for a removed line.
    pub line: u32,
    pub change: Change,
    /// The line's code, when the diff has it.
    pub text: Option<String>,
    /// A language server confirmed it. Otherwise it's a name match.
    pub confirmed: bool,
}

impl Place {
    /// In a file the diff changed.
    pub fn in_diff(&self) -> bool {
        self.change != Change::Outside
    }
}

/// The names the file defines, by the line they are defined on: what
/// ⌘+click on a definition looks up. Lines are in the new file.
pub fn defined_names(file: &FileNode) -> HashMap<u32, Vec<String>> {
    let mut out: HashMap<u32, Vec<String>> = HashMap::new();
    let Some(names) = &file.names else {
        return out;
    };
    for d in names.defines.iter().chain(&names.defines_types) {
        for &line in &d.lines {
            let at = out.entry(line).or_default();
            if !at.contains(&d.name) {
                at.push(d.name.clone());
            }
        }
    }
    out
}

/// The lines of changed files the diff has, by path, then by line on its
/// side: what changed, and the code.
struct Lines<'a> {
    by_path: HashMap<&'a str, &'a FileNode>,
}

impl<'a> Lines<'a> {
    fn of(files: &'a [Arc<FileNode>]) -> Lines<'a> {
        Lines {
            by_path: files.iter().map(|f| (f.path(), &**f)).collect(),
        }
    }

    fn has(&self, path: &str) -> bool {
        self.by_path.contains_key(path)
    }

    /// What the diff did to new line `line` of `path`, and its code.
    fn at(&self, path: &str, line: u32) -> (Change, Option<String>) {
        let Some(file) = self.by_path.get(path) else {
            return (Change::Outside, None);
        };
        // A deleted file's lines are on the old side.
        let deleted = file.new_path.is_none();
        let found = file.hunks.iter().flat_map(|h| &h.lines).find(|l| {
            if deleted {
                l.old_no == Some(line)
            } else {
                l.new_no == Some(line)
            }
        });
        match found {
            Some(l) => {
                let change = match l.kind {
                    LineKind::Added => Change::Added,
                    LineKind::Removed => Change::Removed,
                    LineKind::Context => Change::Unchanged,
                };
                (change, Some(l.content.clone()))
            }
            None => (Change::Unchanged, None),
        }
    }
}

/// Where `name`, defined on `line` of `file`, is used, as the graph
/// knows: calls in the file itself, uses in changed files that link to
/// it, and uses outside the diff a language server found. In order.
pub fn uses_of(
    files: &[Arc<FileNode>],
    edges: &[Edge],
    file: &FileNode,
    name: &str,
    line: u32,
) -> Vec<Place> {
    let here = file.path();
    let lines = Lines::of(files);
    // By (path, line): whether it was confirmed.
    let mut found: BTreeMap<(String, u32), bool> = BTreeMap::new();
    let mut add = |path: &str, at: u32, confirmed: bool| {
        let sure = found.entry((path.to_string(), at)).or_default();
        *sure |= confirmed;
    };

    // Calls in the file itself, and mentions of a type it defines, which
    // Tree-sitter matched by name.
    if let Some(names) = &file.names {
        let is_type = names.defines_types.iter().any(|d| d.name == name);
        let mentions = names.types.iter().filter(|_| is_type);
        for c in names
            .calls
            .iter()
            .chain(mentions)
            .filter(|c| c.name == name)
        {
            for &at in c.lines.iter().filter(|&&at| at != line) {
                add(here, at, false);
            }
        }
    }
    for e in edges.iter().filter(|e| e.to == here) {
        for u in e
            .uses
            .iter()
            .filter(|u| u.name == name && u.operation.is_none())
        {
            // A use of a name defined somewhere else in the file.
            if u.defined_at.is_some_and(|d| d != line) {
                continue;
            }
            for &at in &u.lines {
                add(&e.from, at, u.confirmed);
            }
        }
    }
    // A language server found these, for a changed symbol.
    for s in file.symbols.iter().filter(|s| s.name == name) {
        if !(s.start_line..=s.end_line).contains(&line) {
            continue;
        }
        for u in &s.used_elsewhere {
            for &at in &u.lines {
                add(&u.path, at, true);
            }
        }
    }

    let mut places: Vec<Place> = found
        .into_iter()
        .map(|((path, at), confirmed)| {
            let (change, text) = lines.at(&path, at);
            Place {
                path,
                line: at,
                change,
                text,
                confirmed,
            }
        })
        .collect();
    sort(&mut places, here);
    places
}

/// The places that serve an API call, each with where ⌘+click goes: in
/// the diff first, then by path and line. A server whose line wasn't
/// found shows at line 1, and opens at the top.
pub fn server_places(
    files: &[Arc<FileNode>],
    servers: Vec<Definition>,
) -> Vec<(Place, Definition)> {
    let lines = Lines::of(files);
    let mut out: Vec<(Place, Definition)> = servers
        .into_iter()
        .map(|def| {
            let at = def.line.unwrap_or(1);
            let (change, text) = lines.at(&def.path, at);
            let place = Place {
                path: def.path.clone(),
                line: at,
                change,
                text,
                confirmed: def.confirmed,
            };
            (place, def)
        })
        .collect();
    out.sort_by(|(a, _), (b, _)| {
        (!a.in_diff(), &a.path, a.line).cmp(&(!b.in_diff(), &b.path, b.line))
    });
    out
}

/// Adds what a language server found: `refs` are canvas paths and lines.
/// The places it found are confirmed, and the name matches it didn't
/// find are dropped: they use another name that is spelled the same.
/// The ones it confirmed before stay, as the graph checked them already.
pub fn checked(
    places: Vec<Place>,
    refs: &[(String, u32)],
    files: &[Arc<FileNode>],
    here: &str,
) -> Vec<Place> {
    let lines = Lines::of(files);
    let found: HashSet<(&str, u32)> = refs.iter().map(|(p, l)| (p.as_str(), *l)).collect();
    let mut out: Vec<Place> = places
        .into_iter()
        .filter_map(|mut p| {
            if found.contains(&(p.path.as_str(), p.line)) {
                p.confirmed = true;
            }
            p.confirmed.then_some(p)
        })
        .collect();
    let had: HashSet<(String, u32)> = out.iter().map(|p| (p.path.clone(), p.line)).collect();
    for (path, at) in refs {
        if had.contains(&(path.clone(), *at)) {
            continue;
        }
        let (change, text) = if lines.has(path) {
            lines.at(path, *at)
        } else {
            (Change::Outside, None)
        };
        out.push(Place {
            path: path.clone(),
            line: *at,
            change,
            text,
            confirmed: true,
        });
    }
    sort(&mut out, here);
    out.dedup_by(|a, b| a.path == b.path && a.line == b.line);
    out
}

/// In the diff first, then outside it. In each, the file itself first,
/// then by path and line.
fn sort(places: &mut [Place], here: &str) {
    places.sort_by(|a, b| {
        (!a.in_diff(), a.path != here, &a.path, a.line).cmp(&(
            !b.in_diff(),
            b.path != here,
            &b.path,
            b.line,
        ))
    });
}

/// The lines whose code the list doesn't have yet, by path: a file in
/// the diff and one outside it are read from different places.
pub fn missing(places: &[Place]) -> BTreeMap<String, (bool, Vec<u32>)> {
    let mut out: BTreeMap<String, (bool, Vec<u32>)> = BTreeMap::new();
    for p in places.iter().filter(|p| p.text.is_none()) {
        let (_, lines) = out
            .entry(p.path.clone())
            .or_insert_with(|| (p.in_diff(), Vec::new()));
        if !lines.contains(&p.line) {
            lines.push(p.line);
        }
    }
    out
}

/// Puts the code of `path`'s lines in the places that lack it.
pub fn fill(places: &mut [Place], path: &str, code: &HashMap<u32, String>) {
    for p in places
        .iter_mut()
        .filter(|p| p.path == path && p.text.is_none())
    {
        if let Some(text) = code.get(&p.line) {
            p.text = Some(text.clone());
        }
    }
}

/// What the list says when it has no places, or `None` when it has some.
pub fn empty_note(places: &[Place], checking: bool) -> Option<&'static str> {
    match (places.is_empty(), checking) {
        (false, _) => None,
        (true, true) => Some("Looking for uses…"),
        (true, false) => Some("No uses"),
    }
}

/// Like "3 in this diff · 2 elsewhere".
pub fn counts(places: &[Place]) -> String {
    let inside = places.iter().filter(|p| p.in_diff()).count();
    let outside = places.len() - inside;
    match (inside, outside) {
        (0, 0) => "No uses".into(),
        (i, 0) => format!("{i} in this diff"),
        (0, o) => format!("None in this diff · {o} elsewhere"),
        (i, o) => format!("{i} in this diff · {o} elsewhere"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{
        ChangedSymbol, CodeNames, Hunk, Line, NameAt, OutsideUse, SymbolChange, Use,
    };

    fn file(path: &str) -> FileNode {
        FileNode {
            status: "modified".into(),
            old_path: Some(path.into()),
            new_path: Some(path.into()),
            ..FileNode::default()
        }
    }

    fn names(defines: &[(&str, u32)], calls: &[(&str, &[u32])]) -> CodeNames {
        let at = |(name, lines): (&str, Vec<u32>)| NameAt {
            name: name.into(),
            lines,
        };
        CodeNames {
            defines: defines.iter().map(|(n, l)| at((n, vec![*l]))).collect(),
            calls: calls.iter().map(|(n, l)| at((n, l.to_vec()))).collect(),
            types: vec![],
            defines_types: vec![],
            call_spans: vec![],
        }
    }

    fn edge(from: &str, to: &str, name: &str, lines: &[u32], confirmed: bool) -> Edge {
        Edge {
            from: from.into(),
            to: to.into(),
            uses: vec![Use {
                name: name.into(),
                changed: true,
                confirmed,
                lines: lines.to_vec(),
                called: true,
                defined_at: Some(10),
                operation: None,
            }],
        }
    }

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>, content: &str) -> Line {
        Line {
            kind,
            old_no,
            new_no,
            content: content.into(),
        }
    }

    fn hunk(lines: Vec<Line>) -> Hunk {
        Hunk {
            old_start: 1,
            old_lines: 0,
            new_start: 1,
            new_lines: 0,
            lines,
        }
    }

    fn at(places: &[Place]) -> Vec<(&str, u32, Change, bool)> {
        places
            .iter()
            .map(|p| (p.path.as_str(), p.line, p.change, p.confirmed))
            .collect()
    }

    /// `lib.rs` defines `charge` on line 10 and calls it on 30. `a.rs`
    /// calls it on an added line 4 and an untouched line 40. Outside the
    /// diff, `far.rs` uses it on line 7.
    fn setup() -> (Vec<Arc<FileNode>>, Vec<Edge>) {
        let mut lib = file("lib.rs");
        lib.names = Some(names(&[("charge", 10)], &[("charge", &[10, 30])]));
        lib.symbols = vec![ChangedSymbol {
            name: "charge".into(),
            kind: "function".into(),
            change: SymbolChange::Modified,
            start_line: 10,
            end_line: 20,
            used_elsewhere: vec![OutsideUse {
                path: "far.rs".into(),
                lines: vec![7],
            }],
            unused: false,
            signature_changed: true,
            fields: vec![],
        }];
        let mut a = file("a.rs");
        a.hunks = vec![hunk(vec![
            line(LineKind::Removed, Some(4), None, "    charge(1);"),
            line(LineKind::Added, None, Some(4), "    charge(1, 2);"),
        ])];
        let edges = vec![edge("a.rs", "lib.rs", "charge", &[4, 40], true)];
        (vec![Arc::new(lib), Arc::new(a)], edges)
    }

    #[test]
    fn servers_of_an_api_call_list_the_diff_first_with_their_code() {
        let mut bff = file("bff/Orders.java");
        bff.hunks = vec![hunk(vec![line(
            LineKind::Added,
            None,
            Some(40),
            "public Order getOrder() {",
        )])];
        let files = vec![Arc::new(bff)];
        let def = |path: &str, line: Option<u32>| Definition {
            path: path.into(),
            name: "getOrder".into(),
            line,
            confirmed: true,
            operation: Some("GET /orders/{id}".into()),
        };
        let found = server_places(
            &files,
            vec![
                def("core/Orders.kt", None),
                def("bff/Orders.java", Some(40)),
            ],
        );
        assert_eq!(
            at(&found.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>()),
            [
                ("bff/Orders.java", 40, Change::Added, true),
                ("core/Orders.kt", 1, Change::Outside, true),
            ]
        );
        assert_eq!(
            found[0].0.text.as_deref(),
            Some("public Order getOrder() {")
        );
        // Where each goes keeps its own line: none opens at the top.
        assert_eq!(found[1].1.line, None);
    }

    #[test]
    fn a_definitions_lines_name_what_it_defines() {
        let (files, _) = setup();
        let found = defined_names(&files[0]);
        assert_eq!(found[&10], ["charge"]);
        assert!(!found.contains_key(&30));
        assert!(defined_names(&file("x.rs")).is_empty());
    }

    #[test]
    fn a_type_lists_where_its_file_mentions_it() {
        let mut model = file("model.rs");
        let mut n = names(&[("total", 20)], &[("Order", &[25])]);
        let at = |name: &str, lines: &[u32]| NameAt {
            name: name.into(),
            lines: lines.to_vec(),
        };
        n.defines_types = vec![at("Order", &[2])];
        n.types = vec![at("Order", &[2, 20]), at("Total", &[21])];
        model.names = Some(n);
        assert_eq!(defined_names(&model)[&2], ["Order"]);

        let files = vec![Arc::new(model)];
        let mut edges = vec![edge("a.rs", "model.rs", "Order", &[4], true)];
        edges[0].uses[0].defined_at = Some(2);
        let places = uses_of(&files, &edges, &files[0], "Order", 2);
        let lines: Vec<_> = places.iter().map(|p| (p.path.as_str(), p.line)).collect();
        assert_eq!(lines, [("model.rs", 20), ("model.rs", 25), ("a.rs", 4)]);
    }

    #[test]
    fn uses_list_the_diff_first_with_its_own_file_on_top_then_elsewhere() {
        let (files, edges) = setup();
        let places = uses_of(&files, &edges, &files[0], "charge", 10);
        assert_eq!(
            at(&places),
            [
                ("lib.rs", 30, Change::Unchanged, false),
                ("a.rs", 4, Change::Added, true),
                ("a.rs", 40, Change::Unchanged, true),
                ("far.rs", 7, Change::Outside, true),
            ]
        );
        assert_eq!(places[1].text.as_deref(), Some("    charge(1, 2);"));
        assert_eq!(places[2].text, None);
        assert_eq!(counts(&places), "3 in this diff · 1 elsewhere");
    }

    #[test]
    fn uses_of_another_definition_with_the_same_name_are_left_out() {
        let (files, mut edges) = setup();
        edges[0].uses[0].defined_at = Some(99);
        let places = uses_of(&files, &edges, &files[0], "charge", 10);
        assert!(places.iter().all(|p| p.path != "a.rs"));
        // Outside uses belong to the symbol around the line.
        let places = uses_of(&files, &edges, &files[0], "charge", 50);
        assert!(places.iter().all(|p| p.path != "far.rs"));
    }

    #[test]
    fn a_language_server_confirms_drops_name_matches_and_adds_what_was_missed() {
        let (files, edges) = setup();
        let places = uses_of(&files, &edges, &files[0], "charge", 10);
        let refs = vec![
            // A method call that name matches leave out.
            ("lib.rs".to_string(), 55),
            ("a.rs".to_string(), 4),
            ("other.rs".to_string(), 2),
        ];
        let out = checked(places, &refs, &files, "lib.rs");
        assert_eq!(
            at(&out),
            [
                // Line 30 was a name match the server didn't find.
                ("lib.rs", 55, Change::Unchanged, true),
                ("a.rs", 4, Change::Added, true),
                // Confirmed by the graph already: it stays.
                ("a.rs", 40, Change::Unchanged, true),
                ("far.rs", 7, Change::Outside, true),
                ("other.rs", 2, Change::Outside, true),
            ]
        );
    }

    #[test]
    fn the_code_it_lacks_is_asked_for_by_file_and_filled_in() {
        let (files, edges) = setup();
        let mut places = uses_of(&files, &edges, &files[0], "charge", 10);
        let wanted = missing(&places);
        assert_eq!(wanted["lib.rs"], (true, vec![30]));
        assert_eq!(wanted["a.rs"], (true, vec![40]));
        assert_eq!(wanted["far.rs"], (false, vec![7]));
        let code = HashMap::from([(40, "  charge(9)".to_string()), (41, "x".into())]);
        fill(&mut places, "a.rs", &code);
        assert_eq!(places[2].text.as_deref(), Some("  charge(9)"));
        // The diff's own code stays.
        assert_eq!(places[1].text.as_deref(), Some("    charge(1, 2);"));
        assert!(!missing(&places).contains_key("a.rs"));
    }

    #[test]
    fn the_empty_list_says_whether_it_is_still_looking() {
        assert_eq!(empty_note(&[], true), Some("Looking for uses…"));
        assert_eq!(empty_note(&[], false), Some("No uses"));
        assert_eq!(counts(&[]), "No uses");
        let p = Place {
            path: "x".into(),
            line: 1,
            change: Change::Outside,
            text: None,
            confirmed: true,
        };
        assert_eq!(empty_note(std::slice::from_ref(&p), false), None);
        assert_eq!(counts(&[p]), "None in this diff · 1 elsewhere");
    }
}
