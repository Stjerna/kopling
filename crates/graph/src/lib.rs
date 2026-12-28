//! Combines a diff with symbol data into a graph: changed files are nodes,
//! and an edge means one file uses a name that another file defines.
//!
//! Links start from Tree-sitter name matches. When a language server is
//! available, it confirms or drops those and adds ones Tree-sitter missed.

pub mod contract;
mod generated;
mod links;
pub mod noise;
mod outside;
mod packages;
mod parse;
mod precise;
pub mod rest;
mod snippets;
mod test_files;

pub use contract::{Contract, Operation, OutsideContract, Schema};
pub use noise::{HunkKind, HunkNote, Move, MoveWay, Rename, SameEdit};
pub use rest::{OutsideEndpoints, Route, RouteRole};
pub use snippets::{
    Block, SnippetLine, Snippets, read_inside, snippets, snippets_of, whole_file_of,
};

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use git2::Repository;
use kopling_git::{DiffRange, FileChange, Sides};
use kopling_syntax::{Language, Span};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Graph {
    pub repo_root: PathBuf,
    pub range: DiffRange,
    pub files: Vec<FileNode>,
    pub edges: Vec<Edge>,
    /// One entry per language server that was asked. Empty without LSP.
    pub lsp: Vec<kopling_lsp::Status>,
    /// OpenAPI contracts in the repo that the diff didn't touch. The UI
    /// matches calls to controllers through them.
    pub contracts: Vec<OutsideContract>,
    /// Controllers in the repo that the diff didn't touch. The UI shows
    /// the ones changed code in any repo calls.
    pub endpoints: Vec<OutsideEndpoints>,
    /// Groups of 3 or more files whose whole diff is the same mechanical
    /// edit, like the same rename.
    pub same_edits: Vec<SameEdit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileNode {
    #[serde(flatten)]
    pub change: FileChange,
    /// `None` when no grammar is bundled for this file type.
    pub language: Option<Language>,
    /// Lock files, minified files and files marked `linguist-generated`.
    /// They are not parsed, and the UI hides them by default.
    pub generated: bool,
    /// Definitions that the diff touched.
    pub symbols: Vec<ChangedSymbol>,
    /// Syntax colors for the diff, by hunk and then by line, matching
    /// `change.hunks`. Empty when the language has no grammar.
    pub highlights: Vec<Vec<Vec<Span>>>,
    /// What each hunk does, like `formatting` or `moved`, matching
    /// `change.hunks`.
    pub hunk_notes: Vec<HunkNote>,
    /// A test, fixture, mock or story, by its path.
    pub test: bool,
    /// For a test: the changed file it tests.
    pub tests: Option<PathBuf>,
    /// REST endpoints the file serves and calls it makes, from its new
    /// version (its old one, if deleted). The UI matches them to contract
    /// operations.
    pub routes: Vec<Route>,
    /// Set when the file is an OpenAPI contract: its operations and
    /// schemas, with what the diff changed. Its `symbols` are the changed
    /// ones.
    pub contract: Option<Contract>,
    /// Names in the code, for linking it to contracts in any repo on the
    /// canvas. `None` for files without symbols.
    pub names: Option<CodeNames>,
    /// Changed functions the file calls inside itself, and the lines where
    /// it calls them. The canvas draws them between an opened file's
    /// functions.
    pub calls: Vec<NameAt>,
    /// Errors and warnings a language server reports on lines the diff
    /// added. Empty without a server.
    pub findings: Vec<kopling_lsp::Diagnostic>,
}

/// Names a code file defines and uses, from Tree-sitter.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CodeNames {
    /// Functions and methods it defines, like an implemented operation.
    pub defines: Vec<NameAt>,
    /// Functions and methods it calls, like a generated client's.
    pub calls: Vec<NameAt>,
    /// Capitalized names it mentions: types, like `OrdersApi` or `Order`.
    pub types: Vec<NameAt>,
    /// Types it defines, like a struct, class, interface or enum: models,
    /// which ⌘+click follows from where the file mentions them.
    pub defines_types: Vec<NameAt>,
    /// Calls that span several lines, like a JSX tag with a prop on each
    /// line. A change anywhere inside one updates the call.
    pub call_spans: Vec<CallSpan>,
}

/// A call from its first line to its last, both from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CallSpan {
    pub name: String,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NameAt {
    pub name: String,
    /// From 1.
    pub lines: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolChange {
    Added,
    Modified,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedSymbol {
    pub name: String,
    pub kind: String,
    pub change: SymbolChange,
    /// Lines in the new file, or in the old file for removed symbols.
    pub start_line: u32,
    pub end_line: u32,
    /// Files outside the diff that use this symbol. Only filled in when a
    /// language server checked it.
    pub used_elsewhere: Vec<OutsideUse>,
    /// True when a language server found no use of it anywhere in the
    /// repo, not even in its own file. False when no server checked it.
    pub unused: bool,
    /// True when a modified symbol's head changed, like a function's
    /// inputs or outputs, not just its body. Code that uses it may break.
    pub signature_changed: bool,
    /// For a modified Rust or TypeScript type: the fields the diff added,
    /// removed or changed. Empty otherwise.
    pub fields: Vec<FieldChange>,
}

/// A field of a type that the diff added, removed, or gave a new type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldChange {
    pub name: String,
    pub change: SymbolChange,
    /// `None` for an added field.
    pub old_type: Option<String>,
    /// `None` for a removed field.
    pub new_type: Option<String>,
}

/// Where a file outside the diff uses a changed symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutsideUse {
    pub path: PathBuf,
    /// Lines in `path`, from 1.
    pub lines: Vec<u32>,
}

/// `from` uses names that `to` defines.
#[derive(Debug, Clone, Serialize)]
pub struct Edge {
    pub from: PathBuf,
    pub to: PathBuf,
    pub uses: Vec<Use>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Use {
    pub name: String,
    /// True when the diff touched this name's definition in `to`.
    pub changed: bool,
    /// True when a language server confirmed the link. Otherwise it is a
    /// Tree-sitter name match.
    pub confirmed: bool,
    /// Lines in `from` where the name is used.
    pub lines: Vec<u32>,
    /// True when Tree-sitter saw `from` call the name on one of `lines`.
    /// Otherwise it is a type, an import or a value.
    pub called: bool,
    /// Line in `to` where the name is defined, in its new version (or its
    /// old one, if `to` was deleted). `None` when Tree-sitter didn't find it.
    pub defined_at: Option<u32>,
}

/// Uses between files while the graph is built:
/// (from, to) -> name -> use details. Indexes point into `files`.
type UseMap = BTreeMap<(usize, usize), BTreeMap<String, UseInfo>>;

#[derive(Debug, Default)]
struct UseInfo {
    lines: BTreeSet<u32>,
    confirmed: bool,
}

/// Builds the graph. Pass a language server pool to check links with LSP;
/// without one, links are Tree-sitter name matches only.
pub fn build(
    repo: &Repository,
    range: &DiffRange,
    lsp: Option<&mut kopling_lsp::Pool>,
) -> Result<Graph> {
    let sides = kopling_git::resolve(repo, range)?;
    build_sides(repo, range, &sides, lsp)
}

/// Like [`build`], for sides worked out already, such as one step through
/// a range's commits. `range` is only the label.
pub fn build_sides(
    repo: &Repository,
    range: &DiffRange,
    sides: &Sides,
    lsp: Option<&mut kopling_lsp::Pool>,
) -> Result<Graph> {
    build_with(repo, range, sides, lsp, false)
}

/// Like [`build_sides`]. `ignore_whitespace` leaves out changes that are
/// only whitespace: see [`kopling_git::changes_with`].
pub fn build_with(
    repo: &Repository,
    range: &DiffRange,
    sides: &Sides,
    lsp: Option<&mut kopling_lsp::Pool>,
    ignore_whitespace: bool,
) -> Result<Graph> {
    let sides = *sides;
    let set = kopling_git::changes_with(repo, range, &sides, ignore_whitespace)?;

    let mut files = Vec::with_capacity(set.files.len());
    let mut parsed = Vec::with_capacity(set.files.len());
    for change in set.files {
        let generated = generated::is_generated(repo, change.path());
        let p = if generated {
            parse::Parsed::default()
        } else {
            parse::parse_file(repo, &sides, &change, &set.repo_root)?
        };
        let contract = parse::file_contract(&change, &p);
        files.push(FileNode {
            language: Language::from_path(change.path()),
            generated,
            symbols: match &contract {
                Some(c) => contract::changed_symbols(c),
                None => parse::changed_symbols(&change, &p),
            },
            highlights: parse::highlight_hunks(&change, &p),
            hunk_notes: Vec::new(),
            routes: parse::file_routes(&change, &p),
            names: links::code_names(&change, &p),
            calls: Vec::new(),
            findings: Vec::new(),
            contract,
            test: false,
            tests: None,
            change,
        });
        parsed.push(p);
    }
    for (file, p) in files.iter_mut().zip(&parsed) {
        file.calls = parse::calls_inside(&file.symbols, p);
    }
    let changes: Vec<&FileChange> = files.iter().map(|f| &f.change).collect();
    let notes = noise::notes(&changes);
    let same_edits = noise::same_edits(&changes, &notes);
    for (file, notes) in files.iter_mut().zip(notes) {
        file.hunk_notes = notes;
    }
    find_tests(&mut files);

    let mut uses = links::syntax_links(&files, &parsed);
    packages::drop_unreachable(repo, &sides, &files, &mut uses);
    let mut statuses = Vec::new();
    if let Some(pool) = lsp {
        precise::refine(pool, &mut files, &parsed, &mut uses);
        statuses = pool.statuses();
    }

    let changed: HashSet<&Path> = files.iter().map(|f| f.change.path()).collect();
    let contracts = contract::find_unchanged(repo, &sides, &changed);
    let endpoints = rest::find_endpoints(repo, &sides, &changed);
    Ok(Graph {
        repo_root: set.repo_root,
        range: set.range,
        edges: links::to_edges(&files, &parsed, uses),
        lsp: statuses,
        contracts,
        endpoints,
        same_edits,
        files,
    })
}

/// Marks the tests, and gives each test the file it tests.
fn find_tests(files: &mut [FileNode]) {
    let paths: Vec<PathBuf> = files
        .iter()
        .map(|f| f.change.path().to_path_buf())
        .collect();
    let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    for (file, code) in files.iter_mut().zip(test_files::pair(&refs)) {
        file.test = test_files::is_test(file.change.path());
        file.tests = code.map(|i| paths[i].clone());
    }
}
