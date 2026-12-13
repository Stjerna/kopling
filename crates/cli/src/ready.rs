//! `kopling ready`: the agent says the change it worked on is ready for
//! you to review. The background server sends one notification for all
//! the repos; clicking it opens them together on one canvas. The MCP tool
//! `ready_for_review` does the same.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::ArgGroup;
use kopling_git::DiffRange;

use crate::background;

/// Which change is ready. Without a range flag: uncommitted changes.
#[derive(clap::Args)]
#[command(group(ArgGroup::new("range").args(["uncommitted", "last", "base", "from"])))]
pub struct ReadyArgs {
    /// Repo: any path inside it. Give it once for each repo you changed.
    /// Defaults to the one you are in.
    #[arg(long, short)]
    pub repo: Vec<PathBuf>,
    /// Uncommitted changes. This is the default.
    #[arg(long, short)]
    pub uncommitted: bool,
    /// The last N commits.
    #[arg(long, short, value_name = "N")]
    pub last: Option<usize>,
    /// Everything on HEAD since it split off from this branch.
    #[arg(long, short, value_name = "BRANCH")]
    pub base: Option<String>,
    /// From this ref or commit. Use with --to.
    #[arg(long, requires = "to", value_name = "REF")]
    pub from: Option<String>,
    /// To this ref or commit, for --from.
    #[arg(long, requires = "from", value_name = "REF")]
    pub to: Option<String>,
    /// What to tell the reviewer, in one line. Without it, the first
    /// line of the summary.
    #[arg(long, short)]
    pub message: Option<String>,
    /// Open the canvas now too, instead of only notifying.
    #[arg(long)]
    pub open: bool,
}

pub fn run(args: ReadyArgs) -> Result<()> {
    let range = range(&args);
    println!(
        "{}",
        tell(&args.repo, &range, args.message.as_deref(), args.open)?
    );
    Ok(())
}

fn range(args: &ReadyArgs) -> DiffRange {
    if let Some(n) = args.last {
        DiffRange::LastCommits { n }
    } else if let Some(base) = &args.base {
        DiffRange::Branch { base: base.clone() }
    } else if let (Some(from), Some(to)) = (&args.from, &args.to) {
        DiffRange::Refs {
            from: from.clone(),
            to: to.clone(),
        }
    } else {
        DiffRange::Uncommitted
    }
}

/// Tells the reviewer `repos` are ready on `range`, and opens the canvas
/// with `open`. No repos: the one in this folder. Says what it did, for
/// the agent.
pub fn tell(
    repos: &[PathBuf],
    range: &DiffRange,
    message: Option<&str>,
    open: bool,
) -> Result<String> {
    let mut roots = Vec::new();
    let here = [std::env::current_dir()?];
    let paths = if repos.is_empty() { &here[..] } else { repos };
    for path in paths {
        let repo = kopling_git::open_repo(path)?;
        let root = crate::open_root(&repo, range)?;
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    let wanted = background::Wanted {
        lsp: kopling_server::lsp_setting(),
        lsp_timeout: Duration::from_secs(
            kopling_server::lsp_timeout_setting().unwrap_or(crate::DEFAULT_LSP_TIMEOUT),
        ),
        port: crate::chosen_port(None),
    };
    let notified = background::ready(&roots, range, message, &wanted)?;
    let names = roots
        .iter()
        .map(|r| r.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let is = if roots.len() == 1 { "is" } else { "are" };
    let mut said = if notified {
        format!("Told the reviewer {names} {is} ready for review.")
    } else {
        format!(
            "{names} {is} ready, but the reviewer turned these notifications off, so none showed."
        )
    };
    if open {
        let opened = background::open(&roots, range, &wanted, true)?;
        if let Some((opened, _)) = opened.said() {
            said.push(' ');
            said.push_str(&opened);
        }
    }
    Ok(said)
}
