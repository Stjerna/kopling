//! `kopling agent setup`: tells your coding agents about kopling, once,
//! for every project. This file is the command line part: the flags, the
//! question and the printing. The work is in `kopling_agents::setup`, so
//! the server can use it too.

use anyhow::{Result, bail};
use kopling_agents::setup::{self, RULES, Tool};

/// A tool, as named on the command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum ToolArg {
    ClaudeCode,
    Codex,
    Opencode,
    Pi,
}

impl From<ToolArg> for Tool {
    fn from(arg: ToolArg) -> Self {
        match arg {
            ToolArg::ClaudeCode => Tool::ClaudeCode,
            ToolArg::Codex => Tool::Codex,
            ToolArg::Opencode => Tool::Opencode,
            ToolArg::Pi => Tool::Pi,
        }
    }
}

#[derive(clap::Args)]
pub struct SetupArgs {
    /// The tools to set up. Without them: each one on this computer.
    #[arg(value_enum)]
    tools: Vec<ToolArg>,
    /// Show what it would change, and change nothing.
    #[arg(long)]
    print: bool,
    /// Take kopling out again: its MCP server and its instructions.
    #[arg(long)]
    remove: bool,
    /// Don't ask first.
    #[arg(long, short)]
    yes: bool,
}

pub fn setup(args: SetupArgs) -> Result<()> {
    let tools: Vec<Tool> = if args.tools.is_empty() {
        Tool::ALL
            .iter()
            .copied()
            .filter(|t| t.installed())
            .collect()
    } else {
        args.tools.iter().map(|&a| Tool::from(a)).collect()
    };
    if tools.is_empty() {
        bail!(
            "found none of claude, codex, opencode or pi on your PATH. Name the tool, like `kopling agent setup claude-code`."
        );
    }
    let steps: Vec<setup::Step> = tools
        .iter()
        .flat_map(|&t| setup::steps(t, args.remove))
        .collect();
    println!(
        "{}",
        if args.remove {
            "kopling would remove:"
        } else {
            "kopling would set up:"
        }
    );
    for step in &steps {
        println!("  {}", step.describe());
    }
    if args.print {
        if !args.remove {
            println!("\nThe instructions it adds:\n\n{RULES}");
        }
        return Ok(());
    }
    if !args.yes {
        if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            bail!("add --yes to change these files without asking");
        }
        if !inquire::Confirm::new("Go ahead?")
            .with_default(true)
            .prompt()?
        {
            println!("Nothing changed.");
            return Ok(());
        }
    }
    let mut failed = false;
    for step in &steps {
        match step.run() {
            Ok(done) => println!("{done}"),
            Err(e) => {
                failed = true;
                eprintln!("{}: {e:#}", step.tool.name());
            }
        }
    }
    if !args.remove {
        println!("Start a new session in each, so it reads the instructions.");
    }
    if failed {
        bail!("some steps failed; the others are done");
    }
    Ok(())
}
