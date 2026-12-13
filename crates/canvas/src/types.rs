//! What the canvas reads: a few fields of what `/api/graph` sends. Serde
//! skips the rest, so a graph's JSON reads straight into these.

use serde::{Deserialize, Serialize};

/// One repo on the canvas.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Repo {
    /// The repo path as the page URL names it.
    pub repo: String,
    pub root: String,
    /// Put before its file paths, like `bff`. Empty with a single repo.
    pub key: String,
}

/// A changed file.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct File {
    /// Like `modified` or `added`.
    #[serde(default)]
    pub status: String,
    /// `None` for added files.
    #[serde(default)]
    pub old_path: Option<String>,
    /// `None` for deleted files.
    #[serde(default)]
    pub new_path: Option<String>,
    #[serde(default)]
    pub additions: u32,
    #[serde(default)]
    pub deletions: u32,
    /// Lock files, minified files and the like. Hidden by default.
    #[serde(default)]
    pub generated: bool,
    /// A test, fixture, mock or story, by its path.
    #[serde(default)]
    pub test: bool,
    /// For a test: the changed file it tests.
    #[serde(default)]
    pub tests: Option<String>,
    /// Definitions that the diff touched.
    #[serde(default)]
    pub symbols: Vec<Symbol>,
    /// Changed functions it calls inside itself.
    #[serde(default)]
    pub calls: Vec<Call>,
}

/// A call to a changed function in the same file.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Call {
    pub name: String,
    /// Lines where the file calls it, from 1.
    pub lines: Vec<u32>,
}

impl File {
    pub fn path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or_default()
    }
}

/// A definition the diff touched.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Symbol {
    pub name: String,
    pub change: SymbolChange,
    /// Lines in the new file, or in the old file for removed symbols.
    pub start_line: u32,
    pub end_line: u32,
    /// Files outside the diff that use it.
    #[serde(default)]
    pub used_elsewhere: Vec<OutsideUse>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SymbolChange {
    Added,
    Modified,
    Removed,
}

/// Where a file outside the diff uses a changed symbol.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct OutsideUse {
    pub path: String,
    /// Lines in `path`, from 1.
    pub lines: Vec<u32>,
}

/// `from` uses names that `to` defines.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub uses: Vec<Use>,
}

/// A use of a name. For an API call, `name` is the operation, and
/// `operation` its method and path, like `PUT /orders/{id}/status`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Use {
    pub name: String,
    /// The diff touched this name's definition in `to`.
    #[serde(default)]
    pub changed: bool,
    /// A language server confirmed the link.
    #[serde(default)]
    pub confirmed: bool,
    /// Lines in `from` where the name is used.
    #[serde(default)]
    pub lines: Vec<u32>,
    /// `from` calls the name on one of `lines`.
    #[serde(default)]
    pub called: bool,
    /// Line in `to` where the name is defined.
    #[serde(default)]
    pub defined_at: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
}

/// Files whose whole diff is the same mechanical edit, like the same
/// rename. Its first path is its key.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct SameEdit {
    /// What the edit is, like "renamed `foo` → `bar`".
    pub label: String,
    /// Sorted.
    pub paths: Vec<String>,
}

impl SameEdit {
    pub fn key(&self) -> &str {
        self.paths.first().map_or("", String::as_str)
    }
}

/// A file the diff didn't touch that serves endpoints.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Endpoints {
    pub path: String,
}

/// What the boxes on the canvas stand for: folders, or
/// nothing: in `Flow`, cards sit straight on the canvas, along their links.
/// `Diff` is Flow with each card showing its diff, and lines that run
/// from row to row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Grouping {
    Folder,
    /// `role` was the view by file role, now gone: it opens in Flow.
    #[default]
    #[serde(alias = "role")]
    Flow,
    Diff,
}

impl Grouping {
    /// No folder boxes: cards sit along their links.
    pub fn is_flat(self) -> bool {
        matches!(self, Grouping::Flow | Grouping::Diff)
    }
}

/// One or more repos' graphs in one. File paths start with their repo's
/// key and a slash. A single repo's `/api/graph` reads into this, with
/// `repos` filled in after.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Workspace {
    #[serde(default)]
    pub repos: Vec<Repo>,
    pub files: Vec<File>,
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub endpoints: Vec<Endpoints>,
    #[serde(default)]
    pub same_edits: Vec<SameEdit>,
}

/// The file at the end of `path`.
pub(crate) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder, without a trailing slash. Empty at the repo root.
pub(crate) fn dir_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}
