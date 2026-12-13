//! Setting up coding agents for kopling, for every project: for each tool
//! it registers kopling's MCP server, through the tool's own `mcp add`,
//! and adds instructions to the file the tool reads in every session: when
//! the work is ready for review, always say so with kopling.
//!
//! `kopling agent setup` is the command line part; the server uses this
//! too. kopling's text sits between marker lines, so setup again replaces
//! it and removal takes it out. The rest of the file stays as it was.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// The instructions every agent gets, between the markers.
pub const RULES: &str = "\
## kopling: tell the user when your work is ready for review

The user reviews your changes with kopling, which shows them on a canvas.

Every time the work you were asked to do is ready for the user to review,
tell them through kopling, as the last thing you do. Never skip it: it is
how they learn the work is done.

1. Check for errors and warnings on the lines you added, with the MCP tool
   `list_findings` or `kopling findings`, and fix the ones you caused.
2. Save a summary with the kopling MCP tools `set_summary` and
   `flag_file`, or `kopling summary set`. Keep it short: the reviewer
   skims it.
   - One line: what changed.
   - Then a few bullets, one short line each: only what they must look
     at, like changed behavior, risky spots, or what you're unsure of.
     Link the file from the repo root.
   - No paragraphs. Leave out small or obvious changes.
   - Plain English: sentences of at most 20 words, common words, active
     voice, present tense.
   Flag the files they must check, and why.
3. Say it's ready: call the MCP tool `ready_for_review` with every repo you
   changed, or run `kopling ready -r <repo> -r <repo>`. Add a one-line
   message about what to look at first.

Not for a question answered, or a step of a larger task.

The reviewer's comments come to you as prompts from kopling, in this
session. Fix what each asks, and say what you did: your answer shows on
their comment.";

const START: &str = "<!-- kopling: start. `kopling agent setup` writes this part. -->";
const END: &str = "<!-- kopling: end -->";

/// A coding agent kopling can set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    ClaudeCode,
    Codex,
    Opencode,
    Pi,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::ClaudeCode, Tool::Codex, Tool::Opencode, Tool::Pi];

    /// How the app names it.
    pub fn name(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "Claude Code",
            Tool::Codex => "Codex",
            Tool::Opencode => "opencode",
            Tool::Pi => "pi",
        }
    }

    /// Its command.
    pub fn command(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "claude",
            Tool::Codex => "codex",
            Tool::Opencode => "opencode",
            Tool::Pi => "pi",
        }
    }

    /// The arguments that register kopling's MCP server for every
    /// project, with the tool's own command.
    fn mcp_add(self) -> &'static [&'static str] {
        match self {
            Tool::ClaudeCode => &[
                "mcp", "add", "--scope", "user", "kopling", "--", "kopling", "mcp",
            ],
            Tool::Codex => &["mcp", "add", "kopling", "--", "kopling", "mcp"],
            Tool::Opencode => &["mcp", "add", "kopling", "--global", "--", "kopling", "mcp"],
            Tool::Pi => &["mcp", "add", "kopling", "--", "kopling", "mcp"],
        }
    }

    fn mcp_remove(self) -> &'static [&'static str] {
        match self {
            Tool::ClaudeCode => &["mcp", "remove", "--scope", "user", "kopling"],
            Tool::Opencode => &["mcp", "remove", "kopling", "--global"],
            Tool::Codex | Tool::Pi => &["mcp", "remove", "kopling"],
        }
    }

    /// The instructions file the tool reads in every session.
    pub fn rules_file(self) -> Option<PathBuf> {
        let home = std::env::home_dir()?;
        let from = |var: &str| {
            std::env::var_os(var)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Some(match self {
            Tool::ClaudeCode => home.join(".claude/CLAUDE.md"),
            Tool::Codex => from("CODEX_HOME")
                .unwrap_or_else(|| home.join(".codex"))
                .join("AGENTS.md"),
            Tool::Opencode => from("XDG_CONFIG_HOME")
                .unwrap_or_else(|| home.join(".config"))
                .join("opencode/AGENTS.md"),
            Tool::Pi => from("PI_CODING_AGENT_DIR")
                .unwrap_or_else(|| home.join(".pi/agent"))
                .join("AGENTS.md"),
        })
    }

    /// The agent it is.
    fn kind(self) -> crate::Kind {
        match self {
            Tool::ClaudeCode => crate::Kind::ClaudeCode,
            Tool::Codex => crate::Kind::Codex,
            Tool::Opencode => crate::Kind::Opencode,
            Tool::Pi => crate::Kind::Pi,
        }
    }

    /// The command that runs it: yours, when one is set in Settings ›
    /// Agents, else its own.
    pub fn run_command(self) -> String {
        crate::Commands::load().of(self.kind()).to_string()
    }

    /// Whether it's on this computer: its command, or yours, is on PATH.
    pub fn installed(self) -> bool {
        crate::Commands::load().installed(self.kind())
    }

    /// Whether its instructions file has kopling's part.
    pub fn set_up(self) -> bool {
        match self.rules_file() {
            Some(file) => fs::read_to_string(file).is_ok_and(|text| text.contains(START)),
            None => false,
        }
    }
}

/// One tool, as the app lists it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToolState {
    pub tool: Tool,
    /// Like "Claude Code".
    pub name: String,
    /// Its command is on PATH.
    pub installed: bool,
    /// Its instructions file has kopling's part.
    pub set_up: bool,
    /// The instructions file, when there is a home folder.
    pub rules_file: Option<std::path::PathBuf>,
}

/// Every tool kopling knows, in `Tool::ALL`'s order.
pub fn tools() -> Vec<ToolState> {
    Tool::ALL
        .iter()
        .map(|&tool| ToolState {
            tool,
            name: tool.name().to_string(),
            installed: tool.installed(),
            set_up: tool.set_up(),
            rules_file: tool.rules_file(),
        })
        .collect()
}

/// What one tool's setup or removal did.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Outcome {
    pub tool: Tool,
    /// What each step did, in words, like the CLI prints.
    pub done: Vec<String>,
    /// Why a step failed, when one did. The other steps still ran.
    pub error: Option<String>,
}

/// Runs every step for each tool, in order. A failed step doesn't
/// stop the others.
pub fn run(tools: &[Tool], remove: bool) -> Vec<Outcome> {
    tools
        .iter()
        .map(|&tool| {
            let mut done = Vec::new();
            let mut failed = Vec::new();
            for step in steps(tool, remove) {
                match step.run() {
                    Ok(what) => done.push(what),
                    Err(e) => failed.push(format!("{e:#}")),
                }
            }
            Outcome {
                tool,
                done,
                error: (!failed.is_empty()).then(|| failed.join("; ")),
            }
        })
        .collect()
}

/// What setup (or removal) would do for each tool, in words: each
/// step's `describe()`.
pub fn plan(tools: &[Tool], remove: bool) -> Vec<(Tool, Vec<String>)> {
    tools
        .iter()
        .map(|&tool| {
            let words = steps(tool, remove)
                .iter()
                .map(|step| step.describe())
                .collect();
            (tool, words)
        })
        .collect()
}

/// `path` as people write it: `~/.claude/CLAUDE.md` for a file in
/// the home folder, else the whole path.
pub fn shown(path: &Path) -> String {
    match std::env::home_dir().and_then(|home| path.strip_prefix(&home).ok().map(Path::to_path_buf))
    {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// One change to make.
pub struct Step {
    pub tool: Tool,
    pub what: What,
}

/// Which change: the MCP server, or the instructions file.
pub enum What {
    AddMcp,
    RemoveMcp,
    AddRules(PathBuf),
    RemoveRules(PathBuf),
}

/// The steps for one tool: its MCP server when it's installed, then
/// its instructions file when there is a home folder.
pub fn steps(tool: Tool, remove: bool) -> Vec<Step> {
    let mut steps = Vec::new();
    // A tool that isn't installed can't register a server; its file can
    // still be written, for when it is.
    if tool.installed() {
        steps.push(Step {
            tool,
            what: if remove {
                What::RemoveMcp
            } else {
                What::AddMcp
            },
        });
    }
    if let Some(file) = tool.rules_file() {
        steps.push(Step {
            tool,
            what: if remove {
                What::RemoveRules(file)
            } else {
                What::AddRules(file)
            },
        });
    }
    steps
}

impl Step {
    /// What it does, in words, as the CLI prints them.
    pub fn describe(&self) -> String {
        let name = self.tool.name();
        match &self.what {
            What::AddMcp => format!(
                "{name}: its MCP server for every project, with `{} {}`",
                self.tool.run_command(),
                self.tool.mcp_add().join(" ")
            ),
            What::RemoveMcp => format!(
                "{name}: its MCP server, with `{} {}`",
                self.tool.run_command(),
                self.tool.mcp_remove().join(" ")
            ),
            What::AddRules(file) => format!("{name}: its instructions in {}", shown(file)),
            What::RemoveRules(file) => format!("{name}: its instructions from {}", shown(file)),
        }
    }

    /// Does it. Says what happened, in words.
    pub fn run(&self) -> Result<String> {
        let name = self.tool.name();
        match &self.what {
            What::AddMcp => {
                let command = self.tool.run_command();
                let out = Command::new(&command)
                    .args(self.tool.mcp_add())
                    .output()
                    .with_context(|| format!("running {command}"))?;
                let said = String::from_utf8_lossy(&out.stderr).to_string()
                    + &String::from_utf8_lossy(&out.stdout);
                if out.status.success() {
                    Ok(format!("{name}: added kopling's MCP server."))
                } else if said.to_lowercase().contains("already") {
                    Ok(format!("{name}: kopling's MCP server was there already."))
                } else {
                    bail!("couldn't add the MCP server: {}", said.trim())
                }
            }
            What::RemoveMcp => {
                let command = self.tool.run_command();
                let out = Command::new(&command)
                    .args(self.tool.mcp_remove())
                    .output()
                    .with_context(|| format!("running {command}"))?;
                if out.status.success() {
                    Ok(format!("{name}: removed kopling's MCP server."))
                } else {
                    Ok(format!("{name}: had no kopling MCP server."))
                }
            }
            What::AddRules(file) => {
                let note = (self.tool == Tool::Opencode && !file.exists())
                    .then(|| {
                        let claude = Tool::ClaudeCode.rules_file()?;
                        claude.exists().then(|| format!(
                            " Note: opencode read {} while it had no AGENTS.md of its own. It now reads this one instead.",
                            shown(&claude)
                        ))
                    })
                    .flatten()
                    .unwrap_or_default();
                write_rules(file)?;
                Ok(format!("{name}: instructions in {}.{note}", shown(file)))
            }
            What::RemoveRules(file) => {
                let removed = remove_rules(file)?;
                Ok(if removed {
                    format!("{name}: took the instructions out of {}.", shown(file))
                } else {
                    format!("{name}: no instructions in {}.", shown(file))
                })
            }
        }
    }
}

/// `text` with kopling's part put in, or replaced where it was.
fn with_rules(text: &str) -> String {
    let block = format!("{START}\n{RULES}\n{END}\n");
    match block_at(text) {
        Some((start, end)) => format!("{}{block}{}", &text[..start], &text[end..]),
        None if text.trim().is_empty() => block,
        None => format!("{}\n\n{block}", text.trim_end()),
    }
}

/// `text` without kopling's part, or `None` when it had none.
fn without_rules(text: &str) -> Option<String> {
    let (start, end) = block_at(text)?;
    let before = text[..start].trim_end();
    let after = text[end..].trim_start();
    Some(match (before.is_empty(), after.is_empty()) {
        (true, true) => String::new(),
        (true, false) => after.to_string(),
        (false, true) => format!("{before}\n"),
        (false, false) => format!("{before}\n\n{after}"),
    })
}

/// Where kopling's part is: from its start marker to after its end
/// marker's line.
fn block_at(text: &str) -> Option<(usize, usize)> {
    let start = text.find(START)?;
    let end = start + text[start..].find(END)? + END.len();
    let end = if text[end..].starts_with('\n') {
        end + 1
    } else {
        end
    };
    Some((start, end))
}

fn write_rules(file: &Path) -> Result<()> {
    let old = fs::read_to_string(file).unwrap_or_default();
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, with_rules(&old)).with_context(|| format!("writing {}", file.display()))
}

fn remove_rules(file: &Path) -> Result<bool> {
    let Ok(old) = fs::read_to_string(file) else {
        return Ok(false);
    };
    let Some(new) = without_rules(&old) else {
        return Ok(false);
    };
    // A file only kopling wrote goes: an empty AGENTS.md still counts,
    // like opencode's, which hides ~/.claude/CLAUDE.md from it.
    if new.trim().is_empty() {
        fs::remove_file(file).with_context(|| format!("removing {}", file.display()))?;
    } else {
        fs::write(file, new).with_context(|| format!("writing {}", file.display()))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_are_listed_in_order_with_their_names() {
        let listed = tools();
        assert_eq!(listed.len(), 4);
        assert_eq!(listed.iter().map(|t| t.tool).collect::<Vec<_>>(), Tool::ALL);
        assert_eq!(
            listed.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["Claude Code", "Codex", "opencode", "pi"]
        );
    }

    #[test]
    fn a_file_in_the_home_folder_shows_as_a_tilde() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(
            shown(&home.join(".claude/CLAUDE.md")),
            "~/.claude/CLAUDE.md"
        );
        assert_eq!(shown(Path::new("/etc/x")), "/etc/x");
    }

    #[test]
    fn a_tool_writes_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&Tool::ClaudeCode).unwrap(),
            "\"claude_code\""
        );
    }

    #[test]
    fn the_rules_go_in_once_and_come_out_leaving_the_rest() {
        let mine = "# My rules\n\nBe brief.\n";
        let once = with_rules(mine);
        assert!(once.starts_with(mine.trim_end()));
        assert!(once.contains("ready_for_review"));
        // Again: replaced, not added twice.
        assert_eq!(with_rules(&once), once);
        assert_eq!(once.matches(START).count(), 1);
        assert_eq!(without_rules(&once).unwrap(), mine);
        assert_eq!(without_rules(mine), None);
    }

    #[test]
    fn the_rules_keep_what_comes_after_them() {
        let file = format!("Top.\n\n{START}\nold text\n{END}\n\nBottom.\n");
        let new = with_rules(&file);
        assert!(new.starts_with("Top.\n\n"));
        assert!(new.ends_with("\nBottom.\n"));
        assert!(!new.contains("old text"));
        assert_eq!(without_rules(&file).unwrap(), "Top.\n\nBottom.\n");
        // An empty file gets only kopling's part, and loses it whole.
        let only = with_rules("");
        assert_eq!(without_rules(&only).unwrap(), "");
    }
}
