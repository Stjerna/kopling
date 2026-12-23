//! `kopling findings` and the MCP tool `list_findings`: the errors and
//! warnings language servers report on the lines a change added.

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use kopling_git::DiffRange;
use kopling_graph::Graph;
use kopling_lsp::{Pool, Severity, State};
use serde::Serialize;

/// Builds the change's graph with language servers, which find them.
pub fn graph(repo: &Path, range: &DiffRange) -> Result<Graph> {
    let repo = kopling_git::open_repo(repo)?;
    let timeout = Duration::from_secs(
        kopling_server::lsp_timeout_setting().unwrap_or(kopling_server::DEFAULT_LSP_TIMEOUT),
    );
    let mut pool = Pool::new(&kopling_git::repo_root(&repo)?, timeout);
    kopling_graph::build(&repo, range, Some(&mut pool))
}

/// One finding, for `--json`.
#[derive(Serialize)]
struct Found<'a> {
    path: &'a Path,
    #[serde(flatten)]
    finding: &'a kopling_lsp::Diagnostic,
}

/// `kopling findings`.
pub fn run(args: crate::FindingsArgs) -> Result<()> {
    let start = match &args.target.repo {
        Some(path) => path.clone(),
        None => std::env::current_dir()?,
    };
    if !args.json {
        eprintln!("Asking the language servers. The first run can take a while…");
    }
    let graph = graph(&start, &crate::summary::range(&args.target))?;
    if args.json {
        println!("{}", json(&graph)?);
    } else {
        print!("{}", listing(&graph));
    }
    Ok(())
}

pub fn json(graph: &Graph) -> Result<String> {
    let found: Vec<Found> = graph
        .files
        .iter()
        .flat_map(|f| {
            f.findings.iter().map(|finding| Found {
                path: f.change.path(),
                finding,
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&found)?)
}

/// The findings as text, one a line, like
/// `src/a.rs:6: error: cannot find value (rustc E0425)`. Says which
/// servers could not look, since none found is not "all fine".
pub fn listing(graph: &Graph) -> String {
    let mut text = String::new();
    let mut count = 0;
    for file in &graph.files {
        for f in &file.findings {
            count += 1;
            let severity = match f.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            };
            let origin: Vec<&str> = [f.source.as_deref(), f.code.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            let origin = if origin.is_empty() {
                String::new()
            } else {
                format!(" ({})", origin.join(" "))
            };
            let message = f.message.lines().next().unwrap_or_default();
            text.push_str(&format!(
                "{}:{}: {severity}: {message}{origin}\n",
                file.change.path().display(),
                f.line
            ));
        }
    }
    if count == 0 {
        text.push_str(&format!(
            "No errors or warnings from language servers on the added lines ({}).\n",
            graph.range.label()
        ));
    }
    let missed: Vec<String> = graph
        .lsp
        .iter()
        .filter_map(|status| {
            let why = match &status.state {
                State::Ready => return None,
                State::Indexing => "was still indexing",
                State::Missing { .. } => "is not installed",
                State::Failed { .. } => "failed",
                State::Untrusted => "is off in a pull request's worktree",
            };
            Some(format!("{} {why}", status.language))
        })
        .collect();
    if !missed.is_empty() {
        text.push_str(&format!(
            "Not checked: the language server for {}.\n",
            missed.join(", ")
        ));
    }
    if graph.lsp.is_empty() && !graph.files.is_empty() {
        text.push_str("No changed file has a language server to check it.\n");
    }
    text
}
