//! The `--print` output.

use kopling_git::{ChangeStatus, FileChange};
use kopling_graph::{Graph, SymbolChange};
use kopling_lsp::State;

/// The `--print` output: the changed files, their symbols and links.
pub fn summary(graph: &Graph) {
    println!("Repo:  {}", graph.repo_root.display());
    println!("Range: {}", graph.range.label());

    let files: Vec<_> = graph.files.iter().map(|f| &f.change).collect();
    if files.is_empty() {
        println!("\nNo changes.");
        return;
    }

    let additions: usize = files.iter().map(|f| f.additions).sum();
    let deletions: usize = files.iter().map(|f| f.deletions).sum();
    let noun = if files.len() == 1 { "file" } else { "files" };
    println!(
        "\n{} {noun} changed, +{additions} -{deletions}",
        files.len()
    );
    println!();

    let width = files
        .iter()
        .map(|f| display_path(f).len())
        .max()
        .unwrap_or(0);
    for node in &graph.files {
        let file = &node.change;
        let stats = if file.binary {
            "binary".to_string()
        } else {
            let hunks = match file.hunks.len() {
                1 => "1 hunk".to_string(),
                n => format!("{n} hunks"),
            };
            format!("+{} -{}  ({hunks})", file.additions, file.deletions)
        };
        let test = match (node.test, &node.tests) {
            (true, Some(code)) => format!("  [tests {}]", code.display()),
            (true, None) => "  [test]".to_string(),
            _ => String::new(),
        };
        println!(
            "  {}  {:width$}  {stats}{test}",
            status_letter(file.status),
            display_path(file)
        );
        for symbol in &node.symbols {
            let mark = match symbol.change {
                SymbolChange::Added => '+',
                SymbolChange::Modified => '~',
                SymbolChange::Removed => '-',
            };
            let elsewhere = match symbol.used_elsewhere.len() {
                0 => String::new(),
                1 => ", also used in 1 file outside the diff".to_string(),
                n => format!(", also used in {n} files outside the diff"),
            };
            println!("       {mark} {} ({}{elsewhere})", symbol.name, symbol.kind);
        }
        for f in &node.findings {
            let severity = match f.severity {
                kopling_lsp::Severity::Error => "error",
                kopling_lsp::Severity::Warning => "warning",
            };
            let message = f.message.lines().next().unwrap_or_default();
            println!("       ! line {}: {severity}: {message}", f.line);
        }
    }

    if !graph.edges.is_empty() {
        println!("\nLinks (a -> b means a uses names from b)");
        println!("  * = the name's definition changed");
        if !graph.lsp.is_empty() {
            println!("  ? = name match only, not confirmed by a language server");
        }
        println!();
        for edge in &graph.edges {
            let names: Vec<_> = edge
                .uses
                .iter()
                .map(|u| {
                    let changed = if u.changed { "*" } else { "" };
                    let unsure = if !graph.lsp.is_empty() && !u.confirmed {
                        "?"
                    } else {
                        ""
                    };
                    format!("{}{changed}{unsure}", u.name)
                })
                .collect();
            println!(
                "  {} -> {}  {}",
                edge.from.display(),
                edge.to.display(),
                names.join(", ")
            );
        }
    }

    if !graph.lsp.is_empty() {
        println!("\nLanguage servers:\n");
        for status in &graph.lsp {
            let server = status.server.as_deref().unwrap_or("none");
            let state = match &status.state {
                State::Ready => "ready".to_string(),
                State::Indexing => "still indexing, try a longer --lsp-timeout".to_string(),
                State::Missing {
                    can_install: true, ..
                } => format!(
                    "not installed. Install with: kopling lsp install {}",
                    crate::lsp::command_name(status.language)
                ),
                State::Missing { install, .. } => {
                    format!("not installed. Install with: {install}")
                }
                State::Failed { error } => format!("failed: {error}"),
                State::Untrusted => {
                    "off: this is a pull request's worktree, and a server can run its code"
                        .to_string()
                }
            };
            println!("  {:?} ({server}): {state}", status.language);
        }
    }
}

fn display_path(file: &FileChange) -> String {
    match (&file.old_path, &file.new_path, file.status) {
        (Some(old), Some(new), ChangeStatus::Renamed | ChangeStatus::Copied) => {
            format!("{} -> {}", old.display(), new.display())
        }
        _ => file.path().display().to_string(),
    }
}

fn status_letter(status: ChangeStatus) -> char {
    match status {
        ChangeStatus::Added => 'A',
        ChangeStatus::Modified => 'M',
        ChangeStatus::Deleted => 'D',
        ChangeStatus::Renamed => 'R',
        ChangeStatus::Copied => 'C',
        ChangeStatus::TypeChanged => 'T',
    }
}
