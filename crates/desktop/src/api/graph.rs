//! A repo's changes: `/api/graph`, and a whole file from `/api/snippets`.

use anyhow::{Context as _, Result};

use crate::diff::data::{Snippets, WholeLine};
use crate::graph::{DiffRange, Graph};
use crate::server::{Server, encode};

/// The query for a range, like `kind=branch&base=main`.
pub fn range_query(range: &DiffRange) -> String {
    range
        .fields()
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The query for a range, up to the end of commit `step` in it when
/// stepping.
pub fn step_query(range: &DiffRange, step: Option<&str>) -> String {
    let mut query = range_query(range);
    if let Some(step) = step {
        query.push_str(&format!("&step={}", encode(step)));
    }
    query
}

/// The graph of `repo`'s changes in `range`, read twice: into the canvas
/// crate's types, for the layout, and into the app's own. With `step`,
/// only up to the end of that commit, or with its `true`, only that
/// commit's own changes. `precise` asks language servers to check the
/// links, which can take a while; the server leaves them out while
/// stepping.
pub fn graph(
    server: &Server,
    repo: &str,
    range: &DiffRange,
    step: Option<(&str, bool)>,
    precise: bool,
) -> Result<(kopling_canvas::Workspace, Graph)> {
    let path = "/api/graph";
    let mut query = step_query(range, step.map(|(id, _)| id));
    if step.is_some_and(|(_, alone)| alone) {
        query.push_str("&alone=true");
    }
    if precise {
        query.push_str("&precise=true");
    }
    let body = server.text(path, Some(repo), &query)?;
    let reading = || format!("reading {path}");
    let canvas = serde_json::from_str(&body).with_context(reading)?;
    let graph = serde_json::from_str(&body).with_context(reading)?;
    Ok((canvas, graph))
}

/// Every line of the file at `path` as it is at the end of `range` (or
/// of commit `step` in it), with its syntax colors.
pub fn whole_file(
    server: &Server,
    repo: &str,
    range: &DiffRange,
    step: Option<&str>,
    path: &str,
) -> Result<Vec<WholeLine>> {
    let query = format!(
        "path={}&whole=true&{}",
        encode(path),
        step_query(range, step)
    );
    let snippets: Snippets = server.get("/api/snippets", Some(repo), &query)?;
    Ok(snippets.lines())
}

/// Excerpts of the file at `path` around `lines`, with those lines
/// marked: as it is at the end of `at`'s range (or of its step), or on
/// disk without one. A file outside the diff shows these.
pub fn snippets(
    server: &Server,
    repo: &str,
    at: Option<(&DiffRange, Option<&str>)>,
    path: &str,
    lines: &[u32],
) -> Result<Snippets> {
    let lines: Vec<String> = lines.iter().map(u32::to_string).collect();
    let mut query = format!("path={}&lines={}", encode(path), lines.join(","));
    if let Some((range, step)) = at {
        query.push('&');
        query.push_str(&step_query(range, step));
    }
    server.get("/api/snippets", Some(repo), &query)
}

/// Where a language server says a name is used: `/api/references`.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct References {
    /// A server answered. Otherwise `note` says why not.
    pub checked: bool,
    pub note: Option<String>,
    pub places: Vec<ReferencePlace>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ReferencePlace {
    /// In the repo.
    pub path: String,
    /// From 1.
    pub line: u32,
}

/// Asks the language server of `path` where `name`, defined on `line` of
/// it at the end of `range`, is used.
pub fn references(
    server: &Server,
    repo: &str,
    range: &DiffRange,
    path: &str,
    line: u32,
    name: &str,
) -> Result<References> {
    let query = format!(
        "path={}&line={line}&name={}&{}",
        encode(path),
        encode(name),
        range_query(range)
    );
    server.get("/api/references", Some(repo), &query)
}

/// Where a language server says names are defined: `/api/definitions`.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Definitions {
    /// A server answered. Otherwise `note` says why not.
    pub checked: bool,
    pub note: Option<String>,
    pub found: Vec<DefinedAt>,
}

#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct DefinedAt {
    pub name: String,
    /// In the repo.
    pub path: String,
    /// From 1.
    pub line: u32,
}

/// Asks the language server of `path` where each name is defined, with
/// a line it is on at the end of `range`.
pub fn definitions(
    server: &Server,
    repo: &str,
    range: &DiffRange,
    path: &str,
    names: &[(String, u32)],
) -> Result<Definitions> {
    let names: Vec<String> = names.iter().map(|(n, l)| format!("{n}@{l}")).collect();
    let query = format!(
        "path={}&names={}&{}",
        encode(path),
        encode(&names.join(",")),
        range_query(range)
    );
    server.get("/api/definitions", Some(repo), &query)
}
