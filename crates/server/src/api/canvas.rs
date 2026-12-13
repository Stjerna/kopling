//! The changes a page shows: the repo, its range, the graph and code.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Result, bail};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use kopling_git::actions::SyncState;
use kopling_git::remote::Remote;
use kopling_git::{DiffRange, NewSide, Side};
use serde::{Deserialize, Serialize};

use super::{RepoQuery, respond};
use crate::state::AppState;

/// Commits in the branch graph, unless the UI asks for more.
const HISTORY_LIMIT: usize = 200;
/// The most the branch graph may ask for, so one request stays quick.
const MAX_HISTORY: usize = 5000;

#[derive(Serialize)]
struct RepoInfo {
    repo_root: PathBuf,
    /// Checked-out branch, `None` when HEAD is detached.
    branch: Option<String>,
    /// True when there are uncommitted changes.
    dirty: bool,
    branches: Vec<String>,
    default_base: Option<String>,
    /// The range to open with.
    range: DiffRange,
    /// How the branch compares to the one it tracks, as of the last fetch.
    sync: SyncState,
    /// The remote the branch most likely pushes to.
    remote: Option<Remote>,
    /// The pane the run that opened it came from, like an agent's.
    opener: Option<kopling_agents::Opener>,
}

/// What the range picker needs. Read fresh each time, so new commits show up.
pub(super) async fn repo_info(
    State(state): State<Arc<AppState>>,
    Query(query): Query<RepoQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, repo) = state.open(&query.repo)?;
            // The range from the command line is for the repos it opened.
            let launch = state
                .launches
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&open.root)
                .cloned();
            let opener = state
                .openers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&open.root)
                .cloned();
            let range = match launch {
                Some(range) => range,
                None => kopling_git::suggested_range(&repo)?,
            };
            Ok(RepoInfo {
                repo_root: open.root.clone(),
                branch: kopling_git::head_branch(&repo),
                dirty: kopling_git::is_dirty(&repo)?,
                branches: kopling_git::local_branches(&repo)?,
                default_base: kopling_git::default_base(&repo),
                sync: kopling_git::actions::sync_state(&repo)?,
                remote: kopling_git::remote::main_remote(&repo)?,
                range,
                opener,
            })
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct HistoryQuery {
    limit: Option<usize>,
    /// Include remote branches like `origin/main`.
    #[serde(default)]
    remotes: bool,
}

/// Commits across branches, for the branch graph.
pub(super) async fn history(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(query): Query<HistoryQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(HISTORY_LIMIT).clamp(1, MAX_HISTORY);
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            kopling_git::history(&repo, limit, query.remotes)
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct HistorySearchQuery {
    /// The words to find: all must match.
    q: String,
    limit: Option<usize>,
    #[serde(default)]
    remotes: bool,
}

/// The commits in the branch graph that match a search, from the whole
/// history.
pub(super) async fn history_search(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(query): Query<HistorySearchQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(HISTORY_LIMIT).clamp(1, MAX_HISTORY);
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            kopling_git::search_history(&repo, &query.q, limit, query.remotes)
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The range as flat query fields, the same ones the UI keeps in its URL.
/// Not `#[serde(flatten)]`ed into other queries: that breaks number parsing.
#[derive(Deserialize)]
pub(super) struct GraphQuery {
    pub(super) kind: Option<String>,
    n: Option<usize>,
    base: Option<String>,
    from: Option<String>,
    to: Option<String>,
    /// Ask language servers to check links. Slower, so the UI first loads
    /// without it.
    #[serde(default)]
    precise: bool,
    /// A commit in the range: show the range only up to the end of it.
    /// Language servers are not asked, since they read the files on disk.
    step: Option<String>,
    /// With `step`: show only that commit's own changes, not the range
    /// up to it.
    #[serde(default)]
    alone: bool,
}

impl GraphQuery {
    pub(super) fn range(&self) -> Result<DiffRange> {
        parse_range(&self.kind, &self.n, &self.base, &self.from, &self.to)
    }
}

/// The range from flat query fields. See [`GraphQuery`].
fn parse_range(
    kind: &Option<String>,
    n: &Option<usize>,
    base: &Option<String>,
    from: &Option<String>,
    to: &Option<String>,
) -> Result<DiffRange> {
    Ok(match (kind.as_deref(), n, base, from, to) {
        (Some("uncommitted"), ..) => DiffRange::Uncommitted,
        (Some("last_commits"), Some(n), ..) => DiffRange::LastCommits { n: *n },
        (Some("branch"), _, Some(base), ..) => DiffRange::Branch { base: base.clone() },
        (Some("refs"), _, _, Some(from), Some(to)) => DiffRange::Refs {
            from: from.clone(),
            to: to.clone(),
        },
        _ => bail!("missing or incomplete range"),
    })
}

/// The commits in a range, oldest first: the steps the UI can play through.
pub(super) async fn commits(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(query): Query<GraphQuery>,
) -> Response {
    let range = match query.range() {
        Ok(range) => range,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    respond(
        tokio::task::spawn_blocking(move || {
            let (_, repo) = state.open(&at.repo)?;
            kopling_git::range_commits(&repo, &range)
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// Reads the diff fresh on every request, so a reload picks up new edits.
pub(super) async fn graph(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(query): Query<GraphQuery>,
) -> Response {
    let range = match query.range() {
        Ok(range) => range,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    let precise = query.precise && state.config.lsp && query.step.is_none();

    let result = tokio::task::spawn_blocking(move || {
        let (open, repo) = state.open(&at.repo)?;
        let ticket = precise.then(|| open.latest_precise.fetch_add(1, Ordering::SeqCst) + 1);
        if let Some(step) = &query.step {
            let sides = kopling_git::step_sides(&repo, &range, step, query.alone)?;
            return kopling_graph::build_sides(&repo, &range, &sides, None).map(Some);
        }
        let Some(ticket) = ticket else {
            return kopling_graph::build(&repo, &range, None).map(Some);
        };
        let mut pool = open.pool.lock().unwrap_or_else(|e| e.into_inner());
        if open.latest_precise.load(Ordering::SeqCst) != ticket {
            return Ok(None);
        }
        kopling_graph::build(&repo, &range, Some(&mut pool)).map(Some)
    })
    .await;
    match result {
        Ok(Ok(None)) => (StatusCode::CONFLICT, "a newer request replaced this one").into_response(),
        other => respond(
            other.map(|r| r.map(Option::unwrap)),
            StatusCode::BAD_REQUEST,
        ),
    }
}

#[derive(Deserialize)]
pub(super) struct SnippetQuery {
    /// Relative to the repo root.
    path: PathBuf,
    /// Comma-separated line numbers, from 1.
    #[serde(default)]
    lines: String,
    /// Return the whole file instead, with no lines marked.
    #[serde(default)]
    whole: bool,
    /// Optional range, as in [`GraphQuery`]: read the file as it is at the
    /// end of the range. Without one, the file is read from disk.
    kind: Option<String>,
    n: Option<usize>,
    base: Option<String>,
    from: Option<String>,
    to: Option<String>,
    /// As in [`GraphQuery`]: read the file at the end of this commit instead.
    step: Option<String>,
}

/// Lines of context shown around each use.
const SNIPPET_CONTEXT: u32 = 3;

/// Excerpts of a file around given lines (where a name is used or
/// defined), or the whole file.
pub(super) async fn snippets(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(query): Query<SnippetQuery>,
) -> Response {
    let lines: Vec<u32> = query
        .lines
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    respond(
        tokio::task::spawn_blocking(move || {
            let (open, repo) = state.open(&at.repo)?;
            let root = &open.root;
            let q = &query;
            let excerpt = |source: &[u8]| {
                if q.whole {
                    kopling_graph::whole_file_of(&q.path, source)
                } else {
                    kopling_graph::snippets_of(&q.path, source, &lines, SNIPPET_CONTEXT)
                }
            };
            // Disk reads check that the path stays inside the repo.
            let from_disk = || excerpt(&kopling_graph::read_inside(root, &q.path)?);
            if q.kind.is_none() {
                return from_disk();
            }
            let range = parse_range(&q.kind, &q.n, &q.base, &q.from, &q.to)?;
            let sides = match &q.step {
                Some(step) => kopling_git::step_sides(&repo, &range, step, false)?,
                None => kopling_git::resolve(&repo, &range)?,
            };
            match sides.new {
                NewSide::WorkingTree => from_disk(),
                NewSide::Tree(_) => {
                    let Some(source) = kopling_git::read_file(&repo, &sides, Side::New, &q.path)?
                    else {
                        bail!(
                            "{} does not exist at the end of this range",
                            q.path.display()
                        );
                    };
                    excerpt(&source)
                }
            }
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

#[derive(Deserialize)]
pub(super) struct ReferencesQuery {
    /// Relative to the repo root.
    path: PathBuf,
    /// The line, from 1, where `name` is defined in the file as it is at
    /// the end of the range.
    line: u32,
    name: String,
    /// The range, as in [`GraphQuery`]. Servers read files from disk:
    /// places in files that differ from the range's end are left out.
    kind: Option<String>,
    n: Option<usize>,
    base: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

/// Where a language server says a name is used.
#[derive(Serialize, Default)]
struct References {
    /// A server answered. Otherwise `note` says why not.
    checked: bool,
    note: Option<String>,
    places: Vec<Place>,
}

#[derive(Serialize)]
struct Place {
    path: PathBuf,
    /// From 1.
    line: u32,
}

/// A file's language server, ready for a question about the file.
struct Asked<'a> {
    pool: &'a mut kopling_lsp::Pool,
    language: kopling_lsp::Language,
    /// The file as it is on disk, the same as at the end of the range.
    source: &'a [u8],
    /// Whether another file on disk is as it is at the end of the range.
    fits: &'a mut dyn FnMut(&std::path::Path) -> bool,
}

/// Asks `path`'s language server with `ask`, when one can answer for the
/// file as it is at the end of `range`. `Err` inside says why none can.
/// It doesn't wait for a graph build that has the servers: they are busy.
fn ask_server<T>(
    state: &AppState,
    repo: &std::path::Path,
    path: &std::path::Path,
    range: &DiffRange,
    ask: impl FnOnce(Asked) -> Result<Result<T, &'static str>>,
) -> Result<Result<T, &'static str>> {
    if !state.config.lsp {
        return Ok(Err("Language servers are off."));
    }
    let Some(language) = kopling_lsp::Language::from_path(path)
        .filter(|l| l.has_symbols() && kopling_lsp::serves(path))
    else {
        return Ok(Err("No language server reads this file."));
    };
    let (open, repo) = state.open(repo)?;
    let sides = kopling_git::resolve(&repo, range)?;
    // Disk reads check that the path stays inside the repo.
    let source = kopling_graph::read_inside(&open.root, path)?;
    let same_as_range = |path: &std::path::Path, disk: &[u8]| match sides.new {
        NewSide::WorkingTree => true,
        NewSide::Tree(_) => kopling_git::read_file(&repo, &sides, Side::New, path)
            .ok()
            .flatten()
            .is_some_and(|end| end == disk),
    };
    if !same_as_range(path, &source) {
        return Ok(Err("The file on disk differs from this range."));
    }
    let Ok(mut pool) = open.pool.try_lock() else {
        return Ok(Err("The language servers are busy checking the diff."));
    };
    if !pool.prepare_one(language, path, &source) {
        return Ok(Err("No language server is ready for this file."));
    }
    let mut known: std::collections::HashMap<PathBuf, bool> = Default::default();
    let mut fits = |p: &std::path::Path| {
        *known.entry(p.to_path_buf()).or_insert_with(|| {
            kopling_graph::read_inside(&open.root, p).is_ok_and(|disk| same_as_range(p, &disk))
        })
    };
    ask(Asked {
        pool: &mut pool,
        language,
        source: &source,
        fits: &mut fits,
    })
}

/// Asks the file's language server where the name defined at a line is
/// used, for the diff's list of uses.
pub(super) async fn references(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(q): Query<ReferencesQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let range = parse_range(&q.kind, &q.n, &q.base, &q.from, &q.to)?;
            let answer = ask_server(&state, &at.repo, &q.path, &range, |a| {
                let Some(column) = name_column(a.source, q.line, &q.name) else {
                    return Ok(Err("The name isn't on that line on disk."));
                };
                let found = a
                    .pool
                    .references(a.language, &q.path, a.source, q.line, column)?;
                Ok(Ok(found
                    .into_iter()
                    .filter(|loc| !(loc.path == q.path && loc.line == q.line))
                    .filter(|loc| (a.fits)(&loc.path))
                    .map(|loc| Place {
                        path: loc.path,
                        line: loc.line,
                    })
                    .collect()))
            })?;
            Ok(match answer {
                Ok(places) => References {
                    checked: true,
                    note: None,
                    places,
                },
                Err(note) => References {
                    note: Some(note.to_string()),
                    ..References::default()
                },
            })
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

#[derive(Deserialize)]
pub(super) struct DefinitionsQuery {
    /// Relative to the repo root.
    path: PathBuf,
    /// The names to look up, each with a line it is on, from 1, in the
    /// file as it is at the end of the range: `Order@12,Item@30`.
    names: String,
    /// The range, as in [`GraphQuery`]. Definitions in files on disk
    /// that differ from the range's end are left out.
    kind: Option<String>,
    n: Option<usize>,
    base: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

/// Where a language server says names are defined.
#[derive(Serialize, Default)]
struct Definitions {
    /// A server answered. Otherwise `note` says why not.
    checked: bool,
    note: Option<String>,
    found: Vec<Defined>,
}

#[derive(Serialize)]
struct Defined {
    name: String,
    /// Where it is defined, inside the repo.
    path: PathBuf,
    /// From 1.
    line: u32,
}

/// The most names one request looks up.
const MOST_NAMES: usize = 200;

/// `Order@12,Item@30` as names and lines. Bad parts are left out.
fn parse_names(text: &str) -> Vec<(&str, u32)> {
    text.split(',')
        .filter_map(|part| {
            let (name, line) = part.split_once('@')?;
            Some((name, line.parse().ok()?))
        })
        .filter(|(name, line)| !name.is_empty() && *line > 0)
        .take(MOST_NAMES)
        .collect()
}

/// Asks the file's language server where each name is defined, for
/// Ctrl+click on names the graph didn't link, like a type defined in a
/// file the diff didn't touch. Only places inside the repo count.
pub(super) async fn definitions(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(q): Query<DefinitionsQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let range = parse_range(&q.kind, &q.n, &q.base, &q.from, &q.to)?;
            let answer = ask_server(&state, &at.repo, &q.path, &range, |a| {
                let mut found = Vec::new();
                for (name, line) in parse_names(&q.names) {
                    let Some(column) = name_column(a.source, line, name) else {
                        continue;
                    };
                    // One name that fails doesn't stop the others.
                    let Ok(places) = a
                        .pool
                        .definition(a.language, &q.path, a.source, line, column)
                    else {
                        continue;
                    };
                    if let Some(loc) = places.into_iter().find(|loc| (a.fits)(&loc.path)) {
                        found.push(Defined {
                            name: name.to_string(),
                            path: loc.path,
                            line: loc.line,
                        });
                    }
                }
                Ok(Ok(found))
            })?;
            Ok(match answer {
                Ok(found) => Definitions {
                    checked: true,
                    note: None,
                    found,
                },
                Err(note) => Definitions {
                    note: Some(note.to_string()),
                    ..Definitions::default()
                },
            })
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// The byte column of `name` as a whole word on `line` (from 1).
fn name_column(source: &[u8], line: u32, name: &str) -> Option<u32> {
    let text = std::str::from_utf8(source).ok()?;
    let row = text.lines().nth(line.checked_sub(1)? as usize)?;
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = row.as_bytes();
    row.match_indices(name)
        .map(|(at, _)| at)
        .find(|&at| {
            (at == 0 || !word(bytes[at - 1]))
                && bytes.get(at + name.len()).is_none_or(|&b| !word(b))
        })
        .map(|at| at as u32)
}

#[derive(Deserialize)]
pub(super) struct BlameQuery {
    /// Relative to the repo root.
    path: PathBuf,
    /// The range, as in [`GraphQuery`]: blame the file as it is at its
    /// end.
    kind: Option<String>,
    n: Option<usize>,
    base: Option<String>,
    from: Option<String>,
    to: Option<String>,
    /// As in [`GraphQuery`]: as it is at the end of this commit instead.
    step: Option<String>,
}

/// Who last changed each line of a file, for the desktop app's blame
/// column in the Diff view.
pub(super) async fn blame(
    State(state): State<Arc<AppState>>,
    Query(at): Query<RepoQuery>,
    Query(q): Query<BlameQuery>,
) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            if !q
                .path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
            {
                bail!("not a plain relative path: {}", q.path.display());
            }
            let (open, repo) = state.open(&at.repo)?;
            let range = parse_range(&q.kind, &q.n, &q.base, &q.from, &q.to)?;
            // Uncommitted changes blame the file on disk: it must stay
            // inside the repo, past any link.
            if range == DiffRange::Uncommitted && q.step.is_none() {
                kopling_graph::read_inside(&open.root, &q.path)?;
            }
            kopling_git::blame::blame(&repo, &range, q.step.as_deref(), &q.path)
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// Lays out the canvas the page shows: its boxes, cards and links. The
/// desktop app calls the same crate.
pub(super) async fn lay_out(Json(input): Json<kopling_canvas::Input>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || Ok(kopling_canvas::lay_out(&input))).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[cfg(test)]
mod tests {
    use super::{name_column, parse_names};

    #[test]
    fn names_to_look_up_come_with_their_lines() {
        assert_eq!(
            parse_names("Order@12,Item@30"),
            [("Order", 12), ("Item", 30)]
        );
        // Bad parts are left out.
        assert_eq!(parse_names("A@x,@3,B@0,C,D@4"), [("D", 4)]);
        assert_eq!(parse_names(""), []);
    }

    #[test]
    fn a_names_column_is_where_it_stands_as_a_whole_word() {
        let source = b"struct A;\nimpl A {\n    fn charge_it(&self) { self.charge() }\n    fn charge(&self) {}\n}\n";
        assert_eq!(name_column(source, 4, "charge"), Some(7));
        // Not inside a longer name.
        assert_eq!(name_column(source, 3, "charge"), Some(31));
        assert_eq!(name_column(source, 1, "charge"), None);
        assert_eq!(name_column(source, 0, "charge"), None);
        assert_eq!(name_column(source, 99, "charge"), None);
    }
}
