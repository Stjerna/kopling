//! `kopling mcp`: an MCP server over stdio, for agents that speak MCP
//! instead of running commands. Its tools do what `kopling summary`,
//! `kopling findings` and `kopling ready` do, and open the canvas.
//!
//! Only the little of MCP it needs: `initialize`, `ping`, `tools/list`
//! and `tools/call`, as JSON-RPC, one message a line.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use kopling_git::DiffRange;
use kopling_summary::{Change, Flag, Input, Level, Problem, Step, report};
use serde::Deserialize;
use serde_json::{Value, json};

/// MCP versions it knows. It answers with the client's when it is one of
/// these, else the newest. Its tools work the same in each.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "\
kopling shows your changes on a canvas, for the person who reviews them.

Every time the work you were asked to do is ready for the user to review,
tell them through kopling, as the last thing you do: write its summary
with set_summary, then call ready_for_review with every repo you changed.
Not for a question answered or a step half done.

Keep the summary short: the reviewer skims it. In markdown:
- One line: what changed.
- Then a few bullets, one short line each: only what they must look at,
  like changed behavior, risky spots, or what you're unsure of. Link the
  file, like [the setting](src/settings.rs#L10-L20).
- No paragraphs. Leave out small or obvious changes.
Write in plain English: sentences of at most 20 words, common words with
one meaning each, active voice, present tense, lists for sequences. Answers
to comments too.
Flag the files the reviewer should check, and why: in set_summary, or one
at a time with flag_file.
On a change of more than 4 files, give steps too: the change split into 3
to 7 steps, in the order the reviewer should read them (not the order you
wrote them). Each has a title of at most 6 words, one line on why, and its
files. A file can be in more than one step, with the lines that belong to
each.
A step can have up to 5 short notes on the lines that matter. set_summary
answers with what doesn't fit the diff: fix it and set it again.
open_canvas opens the canvas.

Before the summary, list_findings shows errors and warnings that language
servers report on the lines you added. Fix the ones you caused.

The reviewer's comments come to you as prompts, from kopling. Fix what
they ask, and say what you did: your answer shows on the comment.";

pub fn run() -> Result<()> {
    let mut server = Server { author: None };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.context("could not read stdin")?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(message) => server.handle(&message),
            Err(e) => {
                kopling_log::warn!("got a message that isn't JSON: {e}");
                Some(error(Value::Null, -32700, &format!("not JSON: {e}")))
            }
        };
        if let Some(answer) = answer {
            writeln!(stdout, "{answer}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

struct Server {
    /// The client's name, like `claude-code`, to sign summaries and
    /// answers with.
    author: Option<String>,
}

impl Server {
    /// The answer to one message. `None` for notifications.
    fn handle(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        // Notifications, like `notifications/initialized`, get no answer.
        let id = id?;
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => Ok(self.call(&params)),
            _ => {
                kopling_log::warn!("no method {method}");
                Err(error(id.clone(), -32601, &format!("no method {method}")))
            }
        };
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(e) => e,
        })
    }

    fn initialize(&mut self, params: &Value) -> Value {
        self.author = params
            .pointer("/clientInfo/name")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        let asked = params.get("protocolVersion").and_then(Value::as_str);
        let version = asked
            .filter(|v| VERSIONS.contains(v))
            .unwrap_or(VERSIONS[0]);
        kopling_log::info!(
            "{} connected, MCP {version}",
            self.author.as_deref().unwrap_or("an agent")
        );
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "kopling", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS,
        })
    }

    /// A tool's answer. A failed tool is a result with `isError`, so the
    /// agent reads why.
    fn call(&self, params: &Value) -> Value {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let (text, failed) = match self.tool(name, args) {
            Ok(text) => (text, false),
            Err(e) => {
                // The tool and why, never its arguments: they hold the
                // summary.
                kopling_log::warn!("{name} failed: {e:#}");
                (format!("{e:#}"), true)
            }
        };
        json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
    }

    fn author(&self, given: Option<String>) -> String {
        given
            .or_else(|| self.author.clone())
            .unwrap_or_else(|| "agent".to_string())
    }

    fn tool(&self, name: &str, args: Value) -> Result<String> {
        check_names(name, &args)?;
        let store = || kopling_summary::Store::open();
        match name {
            "get_summary" => {
                let a: On = parse(args)?;
                let change = a.change()?;
                Ok(match store()?.get(&change.key)? {
                    Some(s) => serde_json::to_string_pretty(&change.view(s))?,
                    None => format!(
                        "No summary of {} yet. Write one with set_summary.",
                        change.key.range
                    ),
                })
            }
            "set_summary" => {
                let a: SetSummary = parse(args)?;
                let change = a.on.change()?;
                let mut input = Input {
                    body: a.body,
                    flags: a.flags,
                    steps: a.steps,
                };
                change.anchor_notes(&mut input.steps);
                let summary =
                    store()?.set(&change.key, &change.writer(self.author(a.author)), input)?;
                Ok(checked(
                    &format!("Saved the summary of {}.", change.key.range),
                    &change.check(&summary.flags, &summary.steps),
                    "Fix them and call set_summary again.",
                ))
            }
            "flag_file" => {
                let a: FlagFile = parse(args)?;
                let change = a.on.change()?;
                let flag = Flag {
                    path: a.path,
                    line: a.line,
                    reason: a.reason,
                    level: if a.must { Level::Must } else { Level::Look },
                };
                let summary =
                    store()?.flag(&change.key, &change.writer(self.author(a.author)), flag)?;
                let path = &summary.flags.last().expect("just flagged").path;
                Ok(saved(&format!("Flagged {path}."), &change, [path.as_str()]))
            }
            "clear_summary" => {
                let a: On = parse(args)?;
                let change = a.change()?;
                Ok(match store()?.clear(&change.key)? {
                    Some(_) => format!("Cleared the summary of {}.", change.key.range),
                    None => format!("There was no summary of {}.", change.key.range),
                })
            }
            "ready_for_review" => {
                let a: ReadyForReview = parse(args)?;
                crate::ready::tell(&a.repos, &a.on.range(), a.message.as_deref(), a.open)
            }
            "list_findings" => {
                let a: On = parse(args)?;
                if a.from.is_some() != a.to.is_some() {
                    bail!("give from and to together");
                }
                let graph = crate::findings::graph(&a.repo()?, &a.range())?;
                let mut text = crate::findings::listing(&graph);
                if graph.files.iter().any(|f| !f.findings.is_empty()) {
                    text.push_str(
                        "\nFix the ones your change caused, then call list_findings again.\n",
                    );
                }
                Ok(text)
            }
            "open_canvas" => {
                let a: OpenCanvas = parse(args)?;
                let range = a.on.range();
                let repo = kopling_git::open_repo(&a.on.repo()?)?;
                let root = crate::open_root(&repo, &range)?;
                let wanted = crate::background::Wanted {
                    lsp: kopling_server::lsp_setting(),
                    lsp_timeout: Duration::from_secs(
                        kopling_server::lsp_timeout_setting().unwrap_or(crate::DEFAULT_LSP_TIMEOUT),
                    ),
                    port: crate::chosen_port(None),
                };
                let opened = crate::background::open(&[root], &range, &wanted, !a.no_open)?;
                Ok(match opened.said() {
                    Some((said, _)) => format!("{said} The server is at {}", opened.url),
                    None => format!("The server is at {}", opened.url),
                })
            }
            _ => bail!("no tool {name}"),
        }
    }
}

/// `message`, then a note on paths with no changes, as they are likely typos.
fn saved<'a>(message: &str, change: &Change, paths: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = message.to_string();
    for path in change.unchanged(paths) {
        out.push_str(&format!(
            "\nNote: {path} has no changes in {}.",
            change.key.range
        ));
    }
    out
}

/// `message`, then what in the summary does not fit the changes: one line
/// per problem, most serious first, then the line that tells the agent
/// to fix it and call set_summary again. Just `message` when it fits.
fn checked(message: &str, problems: &[Problem], again: &str) -> String {
    let said = report(problems, again);
    if said.is_empty() {
        return message.to_string();
    }
    format!("{message}\n{said}")
}

/// Fails on an argument the tool's schema doesn't name, like a typo,
/// which serde would skip past where a struct is flattened.
fn check_names(name: &str, args: &Value) -> Result<()> {
    let tools = tools();
    let Some(tool) = tools
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["name"] == name)
    else {
        bail!("no tool {name}");
    };
    let known = tool["inputSchema"]["properties"]
        .as_object()
        .expect("an object");
    let Some(given) = args.as_object() else {
        bail!("arguments must be an object");
    };
    for key in given.keys() {
        if !known.contains_key(key) {
            let names: Vec<&str> = known.keys().map(String::as_str).collect();
            bail!(
                "unknown argument `{key}`. {name} takes: {}",
                names.join(", ")
            );
        }
    }
    Ok(())
}

fn parse<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T> {
    serde_json::from_value(args).context("wrong arguments")
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Which change: a repo and a range. Uncommitted changes by default.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct On {
    repo: Option<PathBuf>,
    last: Option<usize>,
    base: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

impl On {
    fn repo(&self) -> Result<PathBuf> {
        match &self.repo {
            Some(path) => Ok(path.clone()),
            None => Ok(std::env::current_dir()?),
        }
    }

    fn range(&self) -> DiffRange {
        if let Some(n) = self.last {
            DiffRange::LastCommits { n }
        } else if let Some(base) = &self.base {
            DiffRange::Branch { base: base.clone() }
        } else if let (Some(from), Some(to)) = (&self.from, &self.to) {
            DiffRange::Refs {
                from: from.clone(),
                to: to.clone(),
            }
        } else {
            DiffRange::Uncommitted
        }
    }

    fn change(&self) -> Result<Change> {
        if self.from.is_some() != self.to.is_some() {
            bail!("give from and to together");
        }
        Change::read(&self.repo()?, &self.range())
    }
}

// Not `deny_unknown_fields`, which serde can't do with `flatten`:
// `check_names` turns down unknown arguments.
#[derive(Deserialize)]
struct SetSummary {
    #[serde(flatten)]
    on: On,
    body: String,
    #[serde(default)]
    flags: Vec<Flag>,
    #[serde(default)]
    steps: Vec<Step>,
    author: Option<String>,
}

// Not `deny_unknown_fields`, which serde can't do with `flatten`:
// `check_names` turns down unknown arguments.
#[derive(Deserialize)]
struct FlagFile {
    #[serde(flatten)]
    on: On,
    path: String,
    line: Option<u32>,
    reason: String,
    #[serde(default)]
    must: bool,
    author: Option<String>,
}

/// The range flags of [`On`], with several repos.
#[derive(Deserialize)]
struct ReadyForReview {
    #[serde(default)]
    repos: Vec<PathBuf>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    open: bool,
    #[serde(flatten)]
    on: On,
}

// Not `deny_unknown_fields`, which serde can't do with `flatten`:
// `check_names` turns down unknown arguments.
#[derive(Deserialize)]
struct OpenCanvas {
    #[serde(flatten)]
    on: On,
    #[serde(default)]
    no_open: bool,
}

/// The tools, with their JSON schemas.
fn tools() -> Value {
    let on = json!({
        "repo": { "type": "string", "description": "Any path inside the repo. Defaults to the folder kopling runs in." },
        "last": { "type": "integer", "minimum": 1, "description": "The last N commits, instead of uncommitted changes." },
        "base": { "type": "string", "description": "Everything on HEAD since it split off from this branch." },
        "from": { "type": "string", "description": "From this ref or commit. Give with to." },
        "to": { "type": "string", "description": "To this ref or commit. Give with from." },
    });
    let with = |extra: Value| {
        let mut props = on.clone();
        props
            .as_object_mut()
            .expect("an object")
            .extend(extra.as_object().expect("an object").clone());
        props
    };
    let author = json!({ "type": "string", "description": "The name it shows with. Defaults to your client's name." });
    let flag = json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "From the repo root." },
            "line": { "type": "integer", "minimum": 1 },
            "reason": { "type": "string", "description": "Why to look at it." },
            "level": { "type": "string", "enum": ["look", "must"], "description": "must: the reviewer has to check it. Default look." },
        },
        "required": ["path", "reason"],
    });
    let step = json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "description": "At most 6 words, like \"Store the setting\"." },
            "why": { "type": "string", "description": "One short line: what this step does, and why." },
            "files": {
                "type": "array",
                "description": "Its files from the repo root, like \"src/a.rs\", or \"src/a.rs:40-60\" for the lines that belong to this step.",
                "items": { "type": "string" },
            },
            "notes": {
                "type": "array",
                "description": "0 to 5 short notes on the lines that matter, in reading order. Not on comments: a comment explains itself.",
                "items": {
                    "type": "object",
                    "properties": {
                        "at": { "type": "string", "description": "One changed line, like \"src/a.rs:42\": in the new file, or in the old one with old." },
                        "old": { "type": "boolean", "description": "true for a removed line." },
                        "text": { "type": "string", "description": "At most 180 characters, plain English." },
                    },
                    "required": ["at", "text"],
                },
            },
        },
        "required": ["title", "why", "files"],
    });
    json!([
        {
            "name": "set_summary",
            "description": "Save the summary of a change, for the reviewer's canvas. Replaces the one there was. Write it when you finish a change. Keep it short, in markdown: one line on what changed, then a few one-line bullets with only what the reviewer must look at (changed behavior, risky spots, what you're unsure of). No paragraphs; leave out small or obvious changes. Plain English: sentences of at most 20 words, common words, active voice, present tense. Link files from the repo root, like [the check](src/a.rs#L42-L50); the canvas makes each link open the file. Flag the files the reviewer should check, with why. On a change of more than 4 files, add steps: 3 to 7, in the order the reviewer should read them. Anything in what you send that the change does not have comes back as one line per problem, ending with the line telling you to fix it and call set_summary again.",
            "inputSchema": { "type": "object", "properties": with(json!({
                "body": { "type": "string", "description": "Markdown." },
                "flags": { "type": "array", "items": flag },
                "steps": { "type": "array", "items": step, "description": "The change split into steps, in reading order. Leave out on a small change." },
                "author": author,
            })), "required": ["body"] },
        },
        {
            "name": "flag_file",
            "description": "Flag one file the reviewer should look at, and say why. Replaces a flag on the same file and line.",
            "inputSchema": { "type": "object", "properties": with(json!({
                "path": { "type": "string", "description": "From the repo root." },
                "line": { "type": "integer", "minimum": 1 },
                "reason": { "type": "string" },
                "must": { "type": "boolean", "description": "The reviewer has to check it: risky logic, security, data, anything you are unsure of." },
                "author": author,
            })), "required": ["path", "reason"] },
        },
        {
            "name": "get_summary",
            "description": "Read the summary of a change, with whether it is out of date and the changed files it never names.",
            "inputSchema": { "type": "object", "properties": on },
        },
        {
            "name": "clear_summary",
            "description": "Remove the summary of a change.",
            "inputSchema": { "type": "object", "properties": on },
        },
        {
            "name": "ready_for_review",
            "description": "Tell the user the work you did is ready for them to review. Call it every time the work you were asked to do is ready for review, as the last thing you do, after set_summary. Not for a question answered or a step half done. It sends them a notification for all the repos you changed; clicking it opens them together on the canvas.",
            "inputSchema": { "type": "object", "properties": {
                "repos": { "type": "array", "items": { "type": "string" }, "description": "A path inside each repo you changed. Default: the folder kopling runs in." },
                "message": { "type": "string", "description": "One line for the reviewer, like what to look at first. Default: the summary's first line." },
                "open": { "type": "boolean", "description": "Open the canvas now too, not only notify. Default false." },
                "last": on["last"],
                "base": on["base"],
                "from": on["from"],
                "to": on["to"],
            } },
        },
        {
            "name": "list_findings",
            "description": "List the errors and warnings language servers report on the lines the change added, like type errors or unused variables. The reviewer sees the same ones on the canvas. Run it when you finish a change, and fix what you caused. None found does not mean the change is right.",
            "inputSchema": { "type": "object", "properties": on },
        },
        {
            "name": "open_canvas",
            "description": "Open the canvas on a change, in the reviewer's desktop app. Starts the app when it isn't running.",
            "inputSchema": { "type": "object", "properties": with(json!({
                "no_open": { "type": "boolean", "description": "Don't open the app; only start the server." },
            })) },
        },
    ])
}
