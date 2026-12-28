//! What `/api/graph` sends, typed: one repo's changed files, the links
//! between them, and what the server found out about each.
//!
//! Only `serde` and `std`, no GPUI, so `crates/cli/tests/server.rs` can
//! take this file in as a module and read a real server's answer into
//! it. That keeps these types from drifting away from the server's. The
//! server's own types are in `crates/graph`, `crates/git` and
//! `crates/lsp`.
//!
//! Fields are as the server names them. Paths are plain strings, from the
//! repo's root.

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};

/// `/api/graph`: one repo's changes in one range.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Graph {
    pub repo_root: String,
    pub range: DiffRange,
    /// Each in an `Arc`, so a panel can hold one file without a copy.
    #[serde(deserialize_with = "arcs")]
    pub files: Vec<Arc<FileNode>>,
    pub edges: Vec<Edge>,
    /// One per language server that was asked. Empty without them.
    pub lsp: Vec<LspStatus>,
    /// OpenAPI contracts in the repo that the diff didn't touch.
    pub contracts: Vec<OutsideContract>,
    /// Controllers in the repo that the diff didn't touch.
    pub endpoints: Vec<OutsideEndpoints>,
    /// Groups of 3 or more files whose whole diff is the same edit.
    pub same_edits: Vec<SameEdit>,
}

fn arcs<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<Arc<T>>, D::Error> {
    Ok(Vec::<T>::deserialize(d)?
        .into_iter()
        .map(Arc::new)
        .collect())
}

impl Graph {
    /// The file at `path`, its new path or, if deleted, its old one.
    pub fn file(&self, path: &str) -> Option<&Arc<FileNode>> {
        self.files.iter().find(|f| f.path() == path)
    }
}

/// Which changes to look at.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiffRange {
    /// The work tree and index against HEAD, new files too.
    #[default]
    Uncommitted,
    /// The last `n` commits on HEAD, together.
    LastCommits { n: u32 },
    /// Everything on HEAD since it split off from `base`.
    Branch { base: String },
    /// Any two refs or commits.
    Refs { from: String, to: String },
}

impl DiffRange {
    /// What it compares, in words, like "Uncommitted changes".
    pub fn label(&self) -> String {
        match self {
            DiffRange::Uncommitted => "Uncommitted changes".into(),
            DiffRange::LastCommits { n: 1 } => "Last commit".into(),
            DiffRange::LastCommits { n } => format!("Last {n} commits"),
            DiffRange::Branch { base } => format!("HEAD vs {base}"),
            DiffRange::Refs { .. } if self.change_request().is_some() => self
                .change_request()
                .map(|(host, n)| host.label(n))
                .unwrap_or_default(),
            DiffRange::Refs { from, to } if *from == format!("{to}^") => format!("Commit {to}"),
            DiffRange::Refs { from, to } => match from.strip_suffix('^') {
                Some(first) => format!("Commits {first} to {to}"),
                None => format!("{from}..{to}"),
            },
        }
    }

    /// The change request it shows, when it was opened from a list: the
    /// server downloads those to `refs/kopling/pr/7` (GitHub) or
    /// `refs/kopling/mr/7` (GitLab).
    pub fn change_request(&self) -> Option<(crate::hosts::HostKind, u64)> {
        let DiffRange::Refs { to, .. } = self else {
            return None;
        };
        crate::hosts::HostKind::ALL.into_iter().find_map(|host| {
            let n = to.strip_prefix(host.refs())?;
            if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some((host, n.parse().ok()?))
        })
    }

    /// The number of the change request it shows, on any host.
    pub fn change_number(&self) -> Option<u64> {
        self.change_request().map(|(_, n)| n)
    }

    /// Its fields in a query, like `kind=branch&base=main`, unencoded.
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        match self {
            DiffRange::Uncommitted => vec![("kind", "uncommitted".into())],
            DiffRange::LastCommits { n } => {
                vec![("kind", "last_commits".into()), ("n", n.to_string())]
            }
            DiffRange::Branch { base } => vec![("kind", "branch".into()), ("base", base.clone())],
            DiffRange::Refs { from, to } => vec![
                ("kind", "refs".into()),
                ("from", from.clone()),
                ("to", to.clone()),
            ],
        }
    }
}

/// A changed file, and all the server knows of it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct FileNode {
    /// `added`, `modified`, `deleted`, `renamed`, `copied` or
    /// `type_changed`.
    pub status: String,
    /// `None` for added files.
    pub old_path: Option<String>,
    /// `None` for deleted files.
    pub new_path: Option<String>,
    pub binary: bool,
    /// Only its whitespace changed, and **Ignore whitespace** leaves
    /// that out: it has no hunks.
    #[serde(default)]
    pub whitespace_only: bool,
    pub additions: u32,
    pub deletions: u32,
    pub hunks: Vec<Hunk>,
    /// Like `rust` or `type_script`. `None` when no grammar is bundled.
    pub language: Option<String>,
    /// Lock files, minified files and the like. Hidden by default.
    pub generated: bool,
    /// The definitions the diff touched.
    pub symbols: Vec<ChangedSymbol>,
    /// Syntax colors, by hunk and then by line, matching `hunks`. Empty
    /// when the language has no grammar.
    pub highlights: Vec<Vec<Vec<Span>>>,
    /// What each hunk does, matching `hunks`.
    pub hunk_notes: Vec<HunkNote>,
    /// A test, fixture, mock or story, by its path.
    #[serde(default)]
    pub test: bool,
    /// For a test: the changed file it tests.
    pub tests: Option<String>,
    /// REST endpoints it serves and calls it makes.
    pub routes: Vec<Route>,
    /// Set when the file is an OpenAPI contract.
    pub contract: Option<Contract>,
    /// Names in the code, to link it to contracts. `None` for files
    /// without symbols.
    pub names: Option<CodeNames>,
    /// Changed functions it calls inside itself, and where.
    pub calls: Vec<NameAt>,
    /// Errors and warnings a language server reports on the lines the
    /// diff added. Empty without a server, and in the quick load.
    #[serde(default)]
    pub findings: Vec<Finding>,
}

/// An error or warning a language server reports.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Finding {
    /// Where it starts, in the new file, from 1.
    pub line: u32,
    pub end_line: u32,
    /// `error` or `warning`.
    pub severity: String,
    pub message: String,
    /// What found it, like `rustc` or `ts`.
    pub source: Option<String>,
    /// Its code, like `E0308`.
    pub code: Option<String>,
}

impl Finding {
    pub fn is_error(&self) -> bool {
        self.severity == "error"
    }

    /// Where it comes from, like `rustc E0308`. Empty when unknown.
    pub fn origin(&self) -> String {
        [self.source.as_deref(), self.code.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl FileNode {
    /// Where the file is now, or was if it's deleted.
    pub fn path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or_default()
    }

    /// The path it had before, when it was renamed or moved.
    pub fn renamed_from(&self) -> Option<&str> {
        match (&self.old_path, &self.new_path) {
            (Some(old), Some(new)) if old != new => Some(old),
            _ => None,
        }
    }

    /// Whether the whole file can show: a text file that still exists.
    pub fn has_whole(&self) -> bool {
        !self.binary && !self.generated && self.new_path.is_some()
    }

    /// What to say in place of the diff, for a file with none to show.
    pub fn note(&self) -> Option<&'static str> {
        if self.binary {
            Some("Binary file. No text diff to show.")
        } else if self.generated {
            Some("Generated file, like a lock file. Its diff isn't shown.")
        } else if self.whitespace_only {
            Some("Only whitespace changed")
        } else if self.hunks.is_empty() {
            Some("No line changes")
        } else {
            None
        }
    }
}

/// A block of changed lines with some context around it. Line numbers
/// start at 1.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Line {
    pub kind: LineKind,
    /// `None` for added lines.
    pub old_no: Option<u32>,
    /// `None` for removed lines.
    pub new_no: Option<u32>,
    /// Without the line ending.
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    Context,
    Added,
    Removed,
}

/// A colored stretch of one line: its start and end column, and the
/// highlight name, like `function.method`. Columns count UTF-16 units,
/// as JavaScript does, not bytes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Span(pub u32, pub u32, pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolChange {
    Added,
    Modified,
    Removed,
}

/// A definition the diff touched.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ChangedSymbol {
    pub name: String,
    /// Like `function` or `struct`.
    pub kind: String,
    pub change: SymbolChange,
    /// Lines in the new file, or in the old one for removed symbols.
    pub start_line: u32,
    pub end_line: u32,
    /// Files outside the diff that use it. Only when a language server
    /// checked it.
    pub used_elsewhere: Vec<OutsideUse>,
    /// A language server found no use of it anywhere.
    pub unused: bool,
    /// Its head changed, like a function's inputs or outputs, not just
    /// its body.
    pub signature_changed: bool,
    /// For a changed type: the fields added, removed or changed.
    pub fields: Vec<FieldChange>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FieldChange {
    pub name: String,
    pub change: SymbolChange,
    /// `None` for an added field.
    pub old_type: Option<String>,
    /// `None` for a removed field.
    pub new_type: Option<String>,
}

/// Where a file outside the diff uses a changed symbol.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OutsideUse {
    pub path: String,
    /// From 1.
    pub lines: Vec<u32>,
}

/// `from` uses names that `to` defines.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub uses: Vec<Use>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Use {
    pub name: String,
    /// The diff touched the name's definition in `to`.
    pub changed: bool,
    /// A language server confirmed the link. Otherwise it's a name match.
    pub confirmed: bool,
    /// Lines in `from` where it is used.
    pub lines: Vec<u32>,
    /// `from` calls it on one of `lines`. Otherwise it's a type, an
    /// import or a value.
    pub called: bool,
    /// The line in `to` where it is defined.
    pub defined_at: Option<u32>,
    /// Not from the server. Set when the app links an API call to the code
    /// that serves it: then `name` is the operation, and this its method
    /// and path, like `GET /orders/{id}`.
    #[serde(default)]
    pub operation: Option<String>,
}

/// What a hunk does.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HunkNote {
    pub kind: HunkKind,
    /// For `Renamed`: the old name and the new one.
    pub rename: Option<Rename>,
    /// Blocks of the hunk that moved.
    pub moves: Vec<Move>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HunkKind {
    /// Only whitespace or line breaks.
    Formatting,
    Moved,
    /// One name swapped for another.
    Renamed,
    /// Lines only removed, and not moved anywhere.
    Deleted,
    NewLogic,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

/// A block of lines that moved.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Move {
    pub way: MoveWay,
    /// Its lines here: in the old file when it moved away, in the new one
    /// when it came here. From 1.
    pub lines: Vec<u32>,
    /// The other end, a file in the diff, maybe this one.
    pub path: String,
    /// Its lines there.
    pub there: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveWay {
    /// Removed here, added in `path`.
    To,
    /// Added here, removed from `path`.
    From,
}

/// Files whose whole diff is the same edit, like one rename.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SameEdit {
    /// Like "renamed `foo` → `bar`".
    pub label: String,
    /// Sorted.
    pub paths: Vec<String>,
}

/// A REST route a file serves or calls.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Route {
    pub role: RouteRole,
    /// Upper case, like `GET`. `None` when the code doesn't say.
    pub method: Option<String>,
    /// Parameters read `{name}`, or `{}` when the name is unknown.
    pub path: String,
    /// An unknown base, like a config value, comes before `path`.
    pub open_prefix: bool,
    /// From 1.
    pub line: u32,
    /// The diff touched that line.
    pub changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteRole {
    Endpoint,
    Call,
}

/// A file outside the diff that serves endpoints.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OutsideEndpoints {
    pub path: String,
    pub routes: Vec<Route>,
}

/// An OpenAPI contract: its operations and schemas.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Contract {
    pub title: Option<String>,
    pub version: Option<String>,
    /// Paths the operations sit under, like `/api`.
    pub base_paths: Vec<String>,
    pub operations: Vec<Operation>,
    pub schemas: Vec<Schema>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Operation {
    /// As generated code names it, like `getOrder`.
    pub name: String,
    pub method: String,
    /// As written, like `/orders/{id}`.
    pub path: String,
    pub tags: Vec<String>,
    pub start_line: u32,
    pub end_line: u32,
    /// `None` when the diff left it as it was.
    pub change: Option<SymbolChange>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Schema {
    pub name: String,
    pub start_line: u32,
    pub end_line: u32,
    pub change: Option<SymbolChange>,
}

/// A contract in the repo that the diff didn't touch.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct OutsideContract {
    pub path: String,
    pub contract: Contract,
}

/// Names a code file defines and uses.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CodeNames {
    pub defines: Vec<NameAt>,
    pub calls: Vec<NameAt>,
    /// Capitalized names it mentions: types.
    pub types: Vec<NameAt>,
    /// Types it defines, like a struct, class or interface.
    #[serde(default)]
    pub defines_types: Vec<NameAt>,
    /// Calls over several lines, like a JSX tag.
    pub call_spans: Vec<CallSpan>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NameAt {
    pub name: String,
    /// From 1.
    pub lines: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CallSpan {
    pub name: String,
    pub start: u32,
    pub end: u32,
}

/// How one language server did.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LspStatus {
    /// Like "JavaScript/TypeScript".
    pub language: String,
    /// Its program, when one was found.
    pub server: Option<String>,
    /// A newer version to update to.
    pub update: Option<String>,
    #[serde(flatten)]
    pub state: LspState,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LspState {
    Ready,
    /// Still indexing when the server stopped waiting.
    Indexing,
    Missing {
        /// A command to install it yourself.
        install: String,
        can_install: bool,
    },
    Failed {
        error: String,
    },
    /// Not started: the repo is a pull request's worktree, and the user
    /// didn't turn servers on for it.
    Untrusted,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_graph_reads_in() {
        let json = r#"{
            "repo_root": "/r", "range": {"kind": "last_commits", "n": 3},
            "files": [{
                "status": "modified", "old_path": "a.rs", "new_path": "a.rs",
                "binary": false, "additions": 1, "deletions": 0,
                "hunks": [{"old_start": 1, "old_lines": 0, "new_start": 1, "new_lines": 1,
                    "lines": [{"kind": "added", "old_no": null, "new_no": 1, "content": "fn a() {}"}]}],
                "language": "rust", "generated": false,
                "symbols": [{"name": "a", "kind": "function", "change": "added",
                    "start_line": 1, "end_line": 1, "used_elsewhere": [{"path": "b.rs", "lines": [3]}],
                    "unused": false, "signature_changed": true,
                    "fields": [{"name": "x", "change": "removed", "old_type": "u8", "new_type": null}]}],
                "highlights": [[[[0, 2, "keyword"]]]],
                "hunk_notes": [{"kind": "moved", "rename": null,
                    "moves": [{"way": "from", "lines": [1], "path": "b.rs", "there": [9]}]}],
                "test": true, "tests": "b.rs",
                "routes": [{"role": "call", "method": "GET", "path": "/x", "open_prefix": false, "line": 1, "changed": true}],
                "contract": null,
                "names": {"defines": [{"name": "a", "lines": [1]}], "calls": [], "types": [], "call_spans": []},
                "calls": []
            }],
            "edges": [{"from": "b.rs", "to": "a.rs", "uses": [{"name": "a", "changed": true,
                "confirmed": false, "lines": [3], "called": true, "defined_at": 1}]}],
            "lsp": [{"language": "Rust", "server": null, "update": null, "state": "missing",
                "install": "rustup component add rust-analyzer", "can_install": true}],
            "contracts": [], "endpoints": [],
            "same_edits": [{"label": "renamed `a` → `b`", "paths": ["x", "y", "z"]}]
        }"#;
        let graph: Graph = serde_json::from_str(json).unwrap();
        assert_eq!(graph.range, DiffRange::LastCommits { n: 3 });
        let file = graph.file("a.rs").unwrap();
        assert_eq!(file.symbols[0].fields[0].old_type.as_deref(), Some("u8"));
        assert!(file.symbols[0].signature_changed);
        assert_eq!(file.hunk_notes[0].moves[0].way, MoveWay::From);
        assert_eq!(file.routes[0].role, RouteRole::Call);
        assert_eq!(graph.edges[0].uses[0].defined_at, Some(1));
        assert!(matches!(
            graph.lsp[0].state,
            LspState::Missing {
                can_install: true,
                ..
            }
        ));
        assert_eq!(graph.same_edits[0].paths.len(), 3);
    }

    #[test]
    fn ranges_say_what_they_compare_as_the_web_ui_does() {
        let refs = |from: &str, to: &str| DiffRange::Refs {
            from: from.into(),
            to: to.into(),
        };
        for (range, label) in [
            (DiffRange::Uncommitted, "Uncommitted changes"),
            (DiffRange::LastCommits { n: 1 }, "Last commit"),
            (DiffRange::LastCommits { n: 4 }, "Last 4 commits"),
            (
                DiffRange::Branch {
                    base: "main".into(),
                },
                "HEAD vs main",
            ),
            (refs("abc^", "abc"), "Commit abc"),
            (refs("abc^", "def"), "Commits abc to def"),
            (refs("v1", "v2"), "v1..v2"),
        ] {
            assert_eq!(range.label(), label);
        }
    }

    #[test]
    fn a_range_reads_and_writes_as_the_server_names_it() {
        let range: DiffRange = serde_json::from_str(r#"{"kind":"branch","base":"main"}"#).unwrap();
        assert_eq!(
            range,
            DiffRange::Branch {
                base: "main".into()
            }
        );
        assert_eq!(
            serde_json::to_string(&DiffRange::Uncommitted).unwrap(),
            r#"{"kind":"uncommitted"}"#
        );
        assert_eq!(
            DiffRange::Refs {
                from: "a".into(),
                to: "b".into()
            }
            .fields(),
            [
                ("kind", "refs".to_string()),
                ("from", "a".into()),
                ("to", "b".into())
            ]
        );
    }
}
