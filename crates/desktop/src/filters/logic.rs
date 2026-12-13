//! What the filters leave on the canvas, with no GPUI.
//!
//! The canvas's view (`kopling_canvas::View`) has the files, the links
//! and the outside files. What it lacks, like a file's language or its
//! symbols' kinds, comes from the typed graph, as [`Facts`] per path.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};

use kopling_canvas::view::homes_of;
use kopling_canvas::{Edge, SameEdit, Use, View};

use crate::graph::{FileNode, LineKind, Span, SymbolChange};

/// The kind key for files that change no functions, classes or other
/// symbols.
pub const NO_SYMBOLS: &str = "";
/// Files without colors or links.
pub const OTHER_LANGUAGE: &str = "Other";
/// A link that calls at least one name.
pub const CALL: &str = "call";
/// A link that only uses names as types, imports or values.
pub const OTHER: &str = "other";
/// A group of files with the same edit needs this many files, as in
/// `kopling_canvas::view`.
const BATCH_FILES: usize = 3;

/// Only files at most `hops` links away from `path`, either way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    pub path: String,
    pub hops: usize,
}

/// What the filter panel narrows the canvas to. The sets list what is
/// left out, so a kind of file that shows up later is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    /// Like `added`.
    pub statuses: BTreeSet<String>,
    /// Names, like `Rust`: see [`language_of`].
    pub languages: BTreeSet<String>,
    pub folders: BTreeSet<String>,
    /// Symbol kinds, like `function`. [`NO_SYMBOLS`] is files without any.
    pub kinds: BTreeSet<String>,
    /// Symbol changes: `added`, `modified`, `removed`.
    pub changes: BTreeSet<String>,
    /// Link kinds: [`CALL`] and [`OTHER`].
    pub links: BTreeSet<String>,
    /// Only files whose changed code at least this many files use.
    pub min_users: usize,
    pub hide_reviewed: bool,
    pub hide_comment_only: bool,
    /// Only files with changed code a language server found no use of.
    pub only_unused: bool,
    pub focus: Option<Focus>,
    /// Take filtered-out files off the canvas, instead of fading them.
    pub hide: bool,
}

impl Filters {
    /// No filters, fading or hiding what later ones leave out.
    pub fn none(hide: bool) -> Filters {
        Filters {
            hide,
            ..Filters::default()
        }
    }

    /// True when any filter leaves something out.
    pub fn filtering(&self) -> bool {
        self.statuses.len()
            + self.languages.len()
            + self.folders.len()
            + self.kinds.len()
            + self.changes.len()
            + self.links.len()
            > 0
            || self.min_users > 0
            || self.hide_reviewed
            || self.hide_comment_only
            || self.only_unused
            || self.focus.is_some()
    }
}

/// The filters close-up mode uses: `filters`, with a focus on the
/// open file, one hop out, hiding what else is left out. With no file
/// open, `filters` as they are.
pub fn close_up(filters: &Filters, open: Option<&str>) -> Filters {
    match open {
        Some(path) => Filters {
            focus: Some(Focus {
                path: path.to_string(),
                hops: 1,
            }),
            hide: true,
            ..filters.clone()
        },
        None => filters.clone(),
    }
}

/// What the filters need to know of a changed file that the canvas's
/// view doesn't say. Worked out once per graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Like `modified`.
    pub status: String,
    /// See [`language_of`].
    pub language: String,
    /// Each changed symbol's kind and change, like `("function", "added")`.
    pub symbols: Vec<(String, &'static str)>,
    /// A language server found no use of some changed code in it.
    pub unused: bool,
    /// Only comments and blank lines changed. See [`comment_only`].
    pub comment_only: bool,
}

impl Facts {
    pub fn of(file: &FileNode) -> Facts {
        Facts {
            status: file.status.clone(),
            language: language_of(file.language.as_deref()),
            symbols: file
                .symbols
                .iter()
                .map(|s| (s.kind.clone(), change_key(s.change)))
                .collect(),
            unused: file.symbols.iter().any(|s| s.unused),
            comment_only: comment_only(file),
        }
    }

    /// The symbol kinds it changes, or [`NO_SYMBOLS`].
    pub fn kinds(&self) -> Vec<String> {
        if self.symbols.is_empty() {
            return vec![NO_SYMBOLS.to_string()];
        }
        self.symbols.iter().map(|(k, _)| k.clone()).collect()
    }

    /// How its symbols changed: `added`, `modified` or `removed`.
    pub fn changes(&self) -> Vec<String> {
        self.symbols.iter().map(|(_, c)| c.to_string()).collect()
    }

    /// Whether its changes pass the kind and change filters together.
    fn symbols_pass(&self, filters: &Filters) -> bool {
        if self.symbols.is_empty() {
            return !filters.kinds.contains(NO_SYMBOLS);
        }
        self.symbols
            .iter()
            .any(|(k, c)| !filters.kinds.contains(k) && !filters.changes.contains(*c))
    }
}

/// A symbol change as a key, as the server names it.
pub fn change_key(change: SymbolChange) -> &'static str {
    match change {
        SymbolChange::Added => "added",
        SymbolChange::Modified => "modified",
        SymbolChange::Removed => "removed",
    }
}

/// A file's language by name, which the language filter goes by. TSX
/// counts as TypeScript. The ids are crates/syntax's.
pub fn language_of(id: Option<&str>) -> String {
    let Some(id) = id else {
        return OTHER_LANGUAGE.to_string();
    };
    let name = match id {
        "rust" => "Rust",
        "python" => "Python",
        "java_script" => "JavaScript",
        "type_script" | "tsx" => "TypeScript",
        "go" => "Go",
        "java" => "Java",
        "c" => "C",
        "cpp" => "C++",
        "ruby" => "Ruby",
        "c_sharp" => "C#",
        "php" => "PHP",
        "kotlin" => "Kotlin",
        "swift" => "Swift",
        "scala" => "Scala",
        "lua" => "Lua",
        "bash" => "Bash",
        "elixir" => "Elixir",
        "zig" => "Zig",
        "haskell" => "Haskell",
        "hcl" => "HCL",
        "sql" => "SQL",
        "css" => "CSS",
        "html" => "HTML",
        "json" => "JSON",
        other => other,
    };
    name.to_string()
}

/// The folder a path is in. Empty at the repo root.
pub fn dir_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

/// A link calls at least one name, or only uses names as types, imports
/// or values.
pub fn link_kind(uses: &[Use]) -> &'static str {
    if uses.iter().any(|u| u.called) {
        CALL
    } else {
        OTHER
    }
}

/// The changed files' paths.
fn changed_paths(view: &View) -> HashSet<&str> {
    view.files.iter().map(|f| f.path()).collect()
}

/// `view` without links of the kinds in `hidden`. Outside users' links
/// stay.
pub fn drop_links<'a>(view: &'a View, hidden: &BTreeSet<String>) -> Cow<'a, View> {
    if hidden.is_empty() {
        return Cow::Borrowed(view);
    }
    let changed = changed_paths(view);
    let edges = view
        .edges
        .iter()
        .filter(|e| !changed.contains(e.from.as_str()) || !hidden.contains(link_kind(&e.uses)))
        .cloned()
        .collect();
    Cow::Owned(View {
        edges,
        ..view.clone()
    })
}

/// How many files use each changed file's changed code: changed files
/// that link to a changed name in it, and files outside the diff.
pub fn users_of(view: &View) -> HashMap<String, usize> {
    let changed = changed_paths(view);
    let mut users: HashMap<&str, HashSet<&str>> = HashMap::new();
    for e in &view.edges {
        if changed.contains(e.from.as_str()) && e.uses.iter().any(|u| u.changed) {
            users.entry(&e.to).or_default().insert(&e.from);
        }
    }
    for file in &view.files {
        for s in &file.symbols {
            for used in &s.used_elsewhere {
                users.entry(file.path()).or_default().insert(&used.path);
            }
        }
    }
    users
        .into_iter()
        .map(|(path, set)| (path.to_string(), set.len()))
        .collect()
}

/// True when every non-blank character of `text` is in a comment. The
/// spans count UTF-16 units, as JavaScript does.
fn comment_line(text: &str, spans: &[Span]) -> bool {
    let covered = |at: u32| {
        spans
            .iter()
            .any(|Span(start, end, kind)| kind.starts_with("comment") && *start <= at && at < *end)
    };
    let mut at = 0u32;
    text.chars().all(|c| {
        let ok = c.is_whitespace() || covered(at);
        at += c.len_utf16() as u32;
        ok
    })
}

/// True when the diff only touches comments and blank lines.
pub fn comment_only(file: &FileNode) -> bool {
    let mut changed = 0;
    for (i, hunk) in file.hunks.iter().enumerate() {
        for (j, line) in hunk.lines.iter().enumerate() {
            if line.kind == LineKind::Context {
                continue;
            }
            changed += 1;
            let spans = file
                .highlights
                .get(i)
                .and_then(|h| h.get(j))
                .map_or(&[][..], |s| s.as_slice());
            if !comment_line(&line.content, spans) {
                return false;
            }
        }
    }
    changed > 0
}

/// Paths at most `hops` links from `start`, either way, `start` included.
pub fn within(edges: &[Edge], start: &str, hops: usize) -> HashSet<String> {
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in edges {
        next.entry(&e.from).or_default().push(&e.to);
        next.entry(&e.to).or_default().push(&e.from);
    }
    let mut seen: HashSet<&str> = HashSet::from([start]);
    let mut ring = vec![start];
    for _ in 0..hops {
        if ring.is_empty() {
            break;
        }
        let mut out = Vec::new();
        for p in ring {
            for &q in next.get(p).map_or(&[][..], |v| v.as_slice()) {
                if seen.insert(q) {
                    out.push(q);
                }
            }
        }
        ring = out;
    }
    seen.into_iter().map(str::to_string).collect()
}

/// What [`matching`] needs besides the view and the filters.
#[derive(Clone, Copy, Default)]
pub struct Given<'a> {
    /// The files marked as reviewed.
    pub reviewed: Option<&'a HashSet<String>>,
    /// From [`users_of`], on the canvas before link filters.
    pub users: Option<&'a HashMap<String, usize>>,
    /// The open file, which always passes, so it never vanishes.
    pub keep: Option<&'a str>,
    /// The changed files of the part being reviewed. Others don't pass.
    pub part: Option<&'a HashSet<String>>,
}

/// The paths in `view` that pass the filters, and are in `part` if one
/// is picked. A changed file must pass each one. An outside file must be
/// in focus and use a changed file that passes. `facts` has each changed
/// file's [`Facts`], by its path on the canvas.
pub fn matching(
    view: &View,
    facts: &HashMap<String, Facts>,
    filters: &Filters,
    given: Given,
) -> HashSet<String> {
    let near = filters
        .focus
        .as_ref()
        .map(|f| within(&view.edges, &f.path, f.hops));
    let in_focus = |path: &str| near.as_ref().is_none_or(|n| n.contains(path));
    let blank = Facts::default();
    let mut shown: HashSet<String> = HashSet::new();
    for file in &view.files {
        let path = file.path();
        let f = facts.get(path).unwrap_or(&blank);
        let users = given.users.and_then(|u| u.get(path)).copied().unwrap_or(0);
        let left_out = filters.statuses.contains(&f.status)
            || filters.languages.contains(&f.language)
            || filters.folders.contains(dir_of(path))
            || !f.symbols_pass(filters)
            || users < filters.min_users
            || (filters.hide_reviewed && given.reviewed.is_some_and(|r| r.contains(path)))
            || (filters.hide_comment_only && f.comment_only)
            || (filters.only_unused && !f.unused)
            || !in_focus(path)
            || given.part.is_some_and(|p| !p.contains(path));
        if !left_out {
            shown.insert(path.to_string());
        }
    }
    let mut outside = Vec::new();
    for ghost in &view.ghosts {
        if in_focus(&ghost.path) && ghost.uses.iter().any(|(to, _)| shown.contains(to)) {
            outside.push(ghost.path.clone());
        }
    }
    // Controllers outside the diff stay while code that calls them does.
    for server in &view.servers {
        if in_focus(&server.path)
            && view
                .edges
                .iter()
                .any(|e| e.to == server.path && shown.contains(&e.from))
        {
            outside.push(server.path.clone());
        }
    }
    shown.extend(outside);
    if let Some(keep) = given.keep {
        shown.insert(keep.to_string());
    }
    shown
}

/// `view` with only the paths in `shown`, and the links between them.
/// A group of files with the same edit keeps only its shown files, and
/// goes when fewer than three are left.
pub fn narrow(view: &View, shown: &HashSet<String>) -> View {
    let has = |p: &str| shown.contains(p);
    let files: Vec<_> = view
        .files
        .iter()
        .filter(|f| has(f.path()))
        .cloned()
        .collect();
    let ghosts: Vec<_> = view
        .ghosts
        .iter()
        .filter(|g| has(&g.path))
        .cloned()
        .collect();
    let servers: Vec<_> = view
        .servers
        .iter()
        .filter(|s| has(&s.path))
        .cloned()
        .collect();
    let homes = homes_of(&files, &ghosts, &servers, view.grouping, &view.repos);
    let batches = view
        .batches
        .iter()
        .map(|b| SameEdit {
            label: b.label.clone(),
            paths: b.paths.iter().filter(|p| has(p)).cloned().collect(),
        })
        .filter(|b| b.paths.len() >= BATCH_FILES)
        .collect();
    View {
        repos: view.repos.clone(),
        edges: view
            .edges
            .iter()
            .filter(|e| has(&e.from) && has(&e.to))
            .cloned()
            .collect(),
        files,
        ghosts,
        servers,
        grouping: view.grouping,
        homes,
        batches,
    }
}

/// Text in about the order JavaScript's `localeCompare` puts it: case
/// comes second.
fn locale_cmp(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

/// How many items have each value `key` gives, most first, then by
/// name. An item with several values counts once for each.
pub fn tally<T>(items: &[T], key: impl Fn(&T) -> Vec<String>) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for item in items {
        let keys: BTreeSet<String> = key(item).into_iter().collect();
        for k in keys {
            *counts.entry(k).or_default() += 1;
        }
    }
    let mut out: Vec<_> = counts.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| locale_cmp(&a.0, &b.0)));
    out
}

/// What the filters leave out, like "3 files faded", for the panel and
/// the menu. `None` when they leave nothing out.
pub fn left_out_label(files: usize, links: usize, hide: bool) -> Option<String> {
    let how = if hide { "hidden" } else { "faded" };
    match (files, links) {
        (0, 0) => None,
        (1, _) => Some(format!("1 file {how}")),
        (0, 1) => Some(format!("1 dependency {how}")),
        (0, n) => Some(format!("{n} dependencies {how}")),
        (n, _) => Some(format!("{n} files {how}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{ChangedSymbol, Hunk, Line, OutsideUse};
    use kopling_canvas::{Options, Workspace, build_view};

    /// A modified file at `path`, with one added line.
    fn file(path: &str) -> FileNode {
        FileNode {
            language: if path.ends_with(".rs") {
                Some("rust".into())
            } else if path.ends_with(".ts") {
                Some("type_script".into())
            } else {
                None
            },
            status: "modified".into(),
            old_path: Some(path.into()),
            new_path: Some(path.into()),
            additions: 1,
            hunks: vec![hunk(vec![added("changed")])],
            ..FileNode::default()
        }
    }

    fn hunk(lines: Vec<Line>) -> Hunk {
        Hunk {
            old_start: 1,
            old_lines: lines.len() as u32,
            new_start: 1,
            new_lines: lines.len() as u32,
            lines,
        }
    }

    fn added(content: &str) -> Line {
        Line {
            kind: LineKind::Added,
            old_no: None,
            new_no: Some(1),
            content: content.into(),
        }
    }

    fn context(content: &str) -> Line {
        Line {
            kind: LineKind::Context,
            old_no: Some(1),
            new_no: Some(1),
            content: content.into(),
        }
    }

    fn symbol(name: &str) -> ChangedSymbol {
        ChangedSymbol {
            name: name.into(),
            kind: "function".into(),
            change: SymbolChange::Modified,
            start_line: 1,
            end_line: 10,
            used_elsewhere: Vec::new(),
            unused: false,
            signature_changed: false,
            fields: Vec::new(),
        }
    }

    fn edge(from: &str, to: &str) -> Edge {
        edge_with(from, to, &["helper"], true, true)
    }

    fn edge_with(from: &str, to: &str, names: &[&str], changed: bool, called: bool) -> Edge {
        Edge {
            from: from.into(),
            to: to.into(),
            uses: names
                .iter()
                .map(|n| Use {
                    name: n.to_string(),
                    changed,
                    confirmed: true,
                    lines: vec![1],
                    called,
                    defined_at: Some(1),
                    operation: None,
                })
                .collect(),
        }
    }

    /// A graph file in the canvas crate's types.
    fn canvas_file(f: &FileNode) -> kopling_canvas::File {
        kopling_canvas::File {
            status: f.status.clone(),
            old_path: f.old_path.clone(),
            new_path: f.new_path.clone(),
            additions: f.additions,
            deletions: f.deletions,
            generated: f.generated,
            test: f.test,
            tests: f.tests.clone(),
            symbols: f
                .symbols
                .iter()
                .map(|s| kopling_canvas::Symbol {
                    name: s.name.clone(),
                    change: match s.change {
                        SymbolChange::Added => kopling_canvas::SymbolChange::Added,
                        SymbolChange::Modified => kopling_canvas::SymbolChange::Modified,
                        SymbolChange::Removed => kopling_canvas::SymbolChange::Removed,
                    },
                    start_line: s.start_line,
                    end_line: s.end_line,
                    used_elsewhere: s
                        .used_elsewhere
                        .iter()
                        .map(|u| kopling_canvas::OutsideUse {
                            path: u.path.clone(),
                            lines: u.lines.clone(),
                        })
                        .collect(),
                })
                .collect(),
            calls: Vec::new(),
        }
    }

    /// The canvas of `files`, grouped by folder, and each file's facts.
    fn view_of(
        files: &[FileNode],
        edges: Vec<Edge>,
        show_outside: bool,
    ) -> (View, HashMap<String, Facts>) {
        let workspace = Workspace {
            repos: vec![kopling_canvas::Repo {
                repo: "/repo".into(),
                root: "/repo".into(),
                key: String::new(),
            }],
            files: files.iter().map(canvas_file).collect(),
            edges,
            ..Workspace::default()
        };
        let view = build_view(
            &workspace,
            Options {
                show_generated: true,
                show_tests: true,
                show_outside,
                grouping: kopling_canvas::Grouping::Folder,
            },
        );
        let facts = files
            .iter()
            .map(|f| (f.path().to_string(), Facts::of(f)))
            .collect();
        (view, facts)
    }

    fn set(paths: &[&str]) -> HashSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    fn names(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn filtering_is_off_with_no_filters_and_on_with_any() {
        assert!(!Filters::none(false).filtering());
        assert!(!Filters::none(true).filtering());
        let statuses = Filters {
            statuses: names(&["added"]),
            ..Filters::none(false)
        };
        assert!(statuses.filtering());
        let users = Filters {
            min_users: 1,
            ..Filters::none(false)
        };
        assert!(users.filtering());
        let focus = Filters {
            focus: Some(Focus {
                path: "a.ts".into(),
                hops: 1,
            }),
            ..Filters::none(false)
        };
        assert!(focus.filtering());
    }

    #[test]
    fn language_of_gives_readable_names_and_counts_tsx_as_typescript() {
        assert_eq!(language_of(Some("rust")), "Rust");
        assert_eq!(language_of(Some("tsx")), "TypeScript");
        assert_eq!(language_of(None), OTHER_LANGUAGE);
    }

    /// The three files `matching`'s tests share.
    fn three() -> Vec<FileNode> {
        let mut a = file("src/a.ts");
        a.symbols = vec![symbol("a")];
        let mut b = file("src/b.rs");
        b.status = "added".into();
        b.symbols = vec![ChangedSymbol {
            kind: "struct".into(),
            change: SymbolChange::Added,
            ..symbol("b")
        }];
        let c = file("docs/c.md");
        vec![a, b, c]
    }

    /// The paths that pass, in the view's order.
    fn shown(view: &View, facts: &HashMap<String, Facts>, filters: &Filters) -> Vec<String> {
        let passing = matching(view, facts, filters, Given::default());
        view.files
            .iter()
            .map(|f| f.path().to_string())
            .filter(|p| passing.contains(p))
            .collect()
    }

    #[test]
    fn matching_keeps_everything_with_no_filters() {
        let (view, facts) = view_of(&three(), vec![], false);
        assert_eq!(
            matching(&view, &facts, &Filters::none(false), Given::default()),
            set(&["src/a.ts", "src/b.rs", "docs/c.md"])
        );
    }

    #[test]
    fn matching_leaves_out_each_status_language_and_folder_picked() {
        let (view, facts) = view_of(&three(), vec![], false);
        let none = Filters::none(false);
        let with = |f: Filters| shown(&view, &facts, &f);
        let ac = ["src/a.ts", "docs/c.md"];
        let ab = ["src/a.ts", "src/b.rs"];
        assert_eq!(
            with(Filters {
                statuses: names(&["added"]),
                ..none.clone()
            }),
            ac
        );
        assert_eq!(
            with(Filters {
                languages: names(&["Rust"]),
                ..none.clone()
            }),
            ac
        );
        assert_eq!(
            with(Filters {
                folders: names(&["src"]),
                ..none.clone()
            }),
            ["docs/c.md"]
        );
        assert_eq!(
            with(Filters {
                kinds: names(&[NO_SYMBOLS]),
                ..none.clone()
            }),
            ab
        );
        assert_eq!(
            with(Filters {
                kinds: names(&["struct"]),
                ..none.clone()
            }),
            ac
        );
        assert_eq!(
            with(Filters {
                changes: names(&["added"]),
                ..none.clone()
            }),
            ac
        );
    }

    #[test]
    fn matching_hides_reviewed_files_when_asked() {
        let (view, facts) = view_of(&three(), vec![], false);
        let reviewed = set(&["src/a.ts"]);
        let filters = Filters {
            hide_reviewed: true,
            ..Filters::none(false)
        };
        let given = Given {
            reviewed: Some(&reviewed),
            ..Given::default()
        };
        assert!(!matching(&view, &facts, &filters, given).contains("src/a.ts"));
    }

    #[test]
    fn matching_always_keeps_the_open_file() {
        let (view, facts) = view_of(&three(), vec![], false);
        let filters = Filters {
            folders: names(&["src"]),
            ..Filters::none(false)
        };
        let given = Given {
            keep: Some("src/a.ts"),
            ..Given::default()
        };
        assert!(matching(&view, &facts, &filters, given).contains("src/a.ts"));
    }

    #[test]
    fn matching_keeps_only_files_near_the_focus() {
        let files = ["a.ts", "b.ts", "c.ts", "d.ts"].map(file);
        let (view, facts) = view_of(
            &files,
            vec![edge("a.ts", "b.ts"), edge("b.ts", "c.ts")],
            false,
        );
        let filters = Filters {
            focus: Some(Focus {
                path: "a.ts".into(),
                hops: 1,
            }),
            ..Filters::none(false)
        };
        assert_eq!(
            matching(&view, &facts, &filters, Given::default()),
            set(&["a.ts", "b.ts"])
        );
    }

    #[test]
    fn matching_keeps_an_outside_file_only_while_a_file_it_uses_is_shown() {
        let mut used = file("a.ts");
        used.symbols = vec![ChangedSymbol {
            used_elsewhere: vec![OutsideUse {
                path: "out.ts".into(),
                lines: vec![3],
            }],
            ..symbol("a")
        }];
        let (view, facts) = view_of(&[used, file("b.ts")], vec![], true);
        let all = matching(&view, &facts, &Filters::none(false), Given::default());
        assert!(all.contains("out.ts"));
        let filters = Filters {
            statuses: names(&["modified"]),
            ..Filters::none(false)
        };
        assert!(!matching(&view, &facts, &filters, Given::default()).contains("out.ts"));
    }

    #[test]
    fn matching_keeps_files_that_enough_other_files_use() {
        let files = ["a.ts", "b.ts", "c.ts"].map(file);
        let (view, facts) = view_of(
            &files,
            vec![edge("b.ts", "a.ts"), edge("c.ts", "a.ts")],
            false,
        );
        let users = users_of(&view);
        assert_eq!(users.get("a.ts"), Some(&2));
        let filters = Filters {
            min_users: 2,
            ..Filters::none(false)
        };
        let given = Given {
            users: Some(&users),
            ..Given::default()
        };
        assert_eq!(matching(&view, &facts, &filters, given), set(&["a.ts"]));
    }

    #[test]
    fn users_of_counts_links_to_changed_names_and_outside_users() {
        let mut a = file("a.ts");
        a.symbols = vec![ChangedSymbol {
            used_elsewhere: vec![OutsideUse {
                path: "x.ts".into(),
                lines: vec![1],
            }],
            ..symbol("a")
        }];
        let (view, _) = view_of(
            &[a, file("b.ts"), file("c.ts")],
            vec![
                edge("b.ts", "a.ts"),
                edge_with("c.ts", "a.ts", &["a"], false, true),
            ],
            false,
        );
        assert_eq!(users_of(&view).get("a.ts"), Some(&2));
    }

    fn comments(n: u32) -> Vec<Vec<Vec<Span>>> {
        vec![vec![vec![Span(0, n, "comment".into())]]]
    }

    #[test]
    fn comment_only_is_true_when_every_changed_line_is_a_comment() {
        let mut f = file("a.ts");
        f.hunks = vec![hunk(vec![added("// note")])];
        f.highlights = comments(7);
        assert!(comment_only(&f));
    }

    #[test]
    fn comment_only_is_false_when_a_changed_line_has_code() {
        let mut f = file("a.ts");
        f.hunks = vec![hunk(vec![added("x(); // note")])];
        f.highlights = vec![vec![vec![Span(5, 12, "comment".into())]]];
        assert!(!comment_only(&f));
    }

    #[test]
    fn comment_only_is_false_when_nothing_changed() {
        let mut f = file("a.ts");
        f.hunks = vec![hunk(vec![context("x")])];
        assert!(!comment_only(&f));
    }

    #[test]
    fn comment_only_counts_utf16_columns_and_blank_lines() {
        let mut f = file("a.ts");
        // "é" is one UTF-16 unit, "😀" two: the comment covers them all.
        f.hunks = vec![hunk(vec![added("// é😀"), added("   ")])];
        f.highlights = vec![vec![vec![Span(0, 6, "comment.line".into())], vec![]]];
        assert!(comment_only(&f));
    }

    #[test]
    fn within_walks_links_both_ways_up_to_the_hops_given() {
        let edges = [edge("a", "b"), edge("c", "b"), edge("c", "d")];
        assert_eq!(within(&edges, "a", 0), set(&["a"]));
        assert_eq!(within(&edges, "a", 1), set(&["a", "b"]));
        assert_eq!(within(&edges, "a", 2), set(&["a", "b", "c"]));
        assert_eq!(within(&edges, "a", 9), set(&["a", "b", "c", "d"]));
    }

    #[test]
    fn drop_links_drops_links_of_a_hidden_kind() {
        let files = ["a.ts", "b.ts"].map(file);
        let (view, _) = view_of(
            &files,
            vec![edge_with("a.ts", "b.ts", &["T"], true, false)],
            false,
        );
        assert!(drop_links(&view, &names(&[OTHER])).edges.is_empty());
        assert_eq!(drop_links(&view, &names(&[CALL])).edges.len(), 1);
        assert!(matches!(
            drop_links(&view, &BTreeSet::new()),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn narrow_keeps_the_links_between_shown_files() {
        let files = ["a.ts", "b.ts", "c.ts"].map(file);
        let (view, _) = view_of(
            &files,
            vec![edge("a.ts", "b.ts"), edge("b.ts", "c.ts")],
            false,
        );
        let small = narrow(&view, &set(&["a.ts", "b.ts"]));
        let paths: Vec<_> = small.files.iter().map(|f| f.path()).collect();
        assert_eq!(paths, ["a.ts", "b.ts"]);
        assert_eq!(small.edges, [edge("a.ts", "b.ts")]);
        assert_eq!(small.homes.len(), 2);
    }

    #[test]
    fn narrow_drops_a_group_of_the_same_edit_left_with_too_few_files() {
        let files = ["a.ts", "b.ts", "c.ts", "d.ts"].map(file);
        let (mut view, _) = view_of(&files, vec![], false);
        view.batches = vec![SameEdit {
            label: "renamed x".into(),
            paths: vec!["a.ts".into(), "b.ts".into(), "c.ts".into(), "d.ts".into()],
        }];
        let three = narrow(&view, &set(&["a.ts", "b.ts", "c.ts"]));
        assert_eq!(three.batches[0].paths, ["a.ts", "b.ts", "c.ts"]);
        assert!(narrow(&view, &set(&["a.ts", "b.ts"])).batches.is_empty());
    }

    #[test]
    fn tally_counts_each_value_once_per_item_most_first_then_by_name() {
        let items = [vec!["b", "a"], vec!["a", "a"], vec!["c"], vec!["b"]];
        let counts = tally(&items, |i| i.iter().map(|s| s.to_string()).collect());
        assert_eq!(
            counts,
            [("a".into(), 2), ("b".into(), 2), ("c".to_string(), 1)]
        );
    }

    #[test]
    fn the_label_says_what_is_left_out() {
        assert_eq!(left_out_label(0, 0, false), None);
        assert_eq!(left_out_label(1, 4, false).unwrap(), "1 file faded");
        assert_eq!(left_out_label(3, 0, true).unwrap(), "3 files hidden");
        assert_eq!(left_out_label(0, 1, true).unwrap(), "1 dependency hidden");
        assert_eq!(left_out_label(0, 2, false).unwrap(), "2 dependencies faded");
    }

    #[test]
    fn close_up_focuses_on_the_open_file_and_hides() {
        let f = Filters {
            min_users: 2,
            ..Filters::none(false)
        };
        assert_eq!(
            close_up(&f, Some("a.ts")),
            Filters {
                min_users: 2,
                hide: true,
                focus: Some(Focus {
                    path: "a.ts".into(),
                    hops: 1,
                }),
                ..Filters::none(false)
            }
        );
    }

    #[test]
    fn close_up_with_no_open_file_keeps_the_filters() {
        let f = Filters {
            min_users: 2,
            ..Filters::none(false)
        };
        assert_eq!(close_up(&f, None), f);
    }
}
