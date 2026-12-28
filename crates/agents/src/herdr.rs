//! Herdr: `herdr agent list` names every agent, with its state and
//! session. Herdr types prompts in itself, with `agent prompt`.
//!
//! Herdr's commands print JSON, with `error` when they fail, and don't
//! start a server that isn't running.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;

use crate::kind::Kind;
use crate::run::{Refused, run};
use crate::{Cx, Found, State, Terminal};

/// How long listing may take.
const LIMIT: Duration = Duration::from_secs(2);
/// How long a new agent may take to be ready.
const START_LIMIT: Duration = Duration::from_secs(45);

#[derive(Deserialize)]
struct Listed {
    agents: Vec<HerdrAgent>,
}

#[derive(Deserialize)]
struct HerdrAgent {
    #[serde(default)]
    agent: String,
    #[serde(default)]
    agent_status: String,
    pane_id: String,
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default)]
    foreground_cwd: Option<PathBuf>,
    #[serde(default)]
    agent_session: Option<Session>,
    #[serde(default)]
    terminal_title_stripped: String,
}

#[derive(Deserialize)]
struct Session {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    value: String,
}

/// `result`, or the error Herdr gave.
fn result(json: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(json).context("herdr's answer isn't JSON")?;
    if let Some(e) = v.get("error") {
        bail!(Refused(
            e["message"].as_str().unwrap_or("herdr failed").to_string()
        ));
    }
    Ok(v["result"].clone())
}

pub(crate) fn parse(json: &str) -> Result<Vec<Found>> {
    let listed: Listed = serde_json::from_value(result(json)?).context("herdr agent list")?;
    Ok(listed
        .agents
        .into_iter()
        .filter_map(|a| {
            let kind = Kind::from_name(&a.agent)?;
            Some(Found {
                pane: a.pane_id,
                kind,
                cwd: a.foreground_cwd.or(a.cwd)?,
                state: State::from_name(&a.agent_status),
                session: a
                    .agent_session
                    .filter(|s| s.kind == "id" && !s.value.is_empty())
                    .map(|s| s.value),
                title: crate::title(&a.terminal_title_stripped, kind),
            })
        })
        .collect())
}

/// What Herdr printed: its JSON, or its own words when there's none.
fn answer(herdr: &Path, args: &[&str], limit: Duration) -> Result<String> {
    let out = run(herdr, args, None, limit)?;
    if !out.stdout.trim().is_empty() {
        return Ok(out.stdout);
    }
    // Herdr prints its errors' JSON on stderr.
    let why = out.stderr.trim();
    if why.starts_with('{') {
        return Ok(why.to_string());
    }
    if why.is_empty() {
        bail!("herdr said nothing");
    }
    bail!(Refused(why.to_string()))
}

fn call(herdr: &Path, args: &[&str], limit: Duration) -> Result<Value> {
    result(&answer(herdr, args, limit)?).with_context(|| format!("herdr {}", args.join(" ")))
}

pub(crate) fn list(herdr: &Path) -> Result<Vec<Found>> {
    parse(&answer(herdr, &["agent", "list"], LIMIT)?)
}

/// Types `text` into the agent's prompt, and presses Enter. Herdr
/// pastes it, and won't when the agent is blocked.
pub(crate) fn send(herdr: &Path, pane: &str, text: &str) -> Result<()> {
    call(
        herdr,
        &["agent", "prompt", pane, text],
        Duration::from_secs(10),
    )
    .map(drop)
}

/// Opens `kind` in a new tab, in `cwd`, without taking the focus, and
/// waits until it's ready. Returns its pane.
pub(crate) fn start(
    herdr: &Path,
    cwd: &Path,
    kind: Kind,
    args: &[String],
    name: &str,
) -> Result<String> {
    let cwd = cwd.to_str().context("the repo's path isn't text")?;
    let tab = call(herdr, &["tab", "create", "--cwd", cwd, "--no-focus"], LIMIT)?;
    let pane = root_pane(&tab).context("herdr made a tab without a pane")?;
    let mut all = vec![
        "agent",
        "start",
        name,
        "--kind",
        kind.herdr(),
        "--pane",
        &pane,
    ];
    if !args.is_empty() {
        all.push("--");
        all.extend(args.iter().map(String::as_str));
    }
    // The new tab's shell takes a moment to start: Herdr says the pane
    // isn't free until it has.
    let begun = std::time::Instant::now();
    loop {
        let started = answer(herdr, &all, START_LIMIT)?;
        let v: Value = serde_json::from_str(&started).context("herdr agent start")?;
        match v["error"]["code"].as_str() {
            // It may ask you something first, like whether to trust the
            // folder: it runs, and isn't ready for prompts yet.
            None | Some("agent_not_ready") => return Ok(pane),
            Some("agent_pane_busy") if begun.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(300));
            }
            Some(_) => bail!(
                "{}",
                v["error"]["message"]
                    .as_str()
                    .unwrap_or("herdr couldn't start it")
            ),
        }
    }
}

/// Herdr, with its `herdr` command.
pub(crate) struct Herdr<'a>(pub &'a Path);

impl Terminal for Herdr<'_> {
    fn list(&self, _: &Cx) -> Result<Vec<Found>> {
        list(self.0)
    }

    fn send(&self, pane: &str, text: &str) -> Result<()> {
        send(self.0, pane, text)
    }

    fn start(&self, repo: &Path, kind: Kind, args: &[String], _: &Cx) -> Result<String> {
        start(self.0, repo, kind, args, &unused_name())
    }
}

/// A name for a new Herdr agent: names are unique among live ones, and
/// must start with a letter.
fn unused_name() -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() % 1_000_000)
        .unwrap_or_default();
    format!("kopling-{stamp}")
}

/// The new tab's pane, in what `tab create` answers.
pub(crate) fn root_pane(result: &Value) -> Option<String> {
    let pane = &result["root_pane"]["pane_id"];
    let pane = if pane.is_null() {
        &result["tab"]["root_pane"]["pane_id"]
    } else {
        pane
    };
    pane.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_herdr_says() {
        let json = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/herdr-agents.json"
        ))
        .unwrap();
        let found = parse(&json).unwrap();
        assert_eq!(found.len(), 1);
        let a = &found[0];
        assert_eq!(a.pane, "w1:p1");
        assert_eq!(a.kind, Kind::ClaudeCode);
        assert_eq!(a.state, State::Idle);
        assert_eq!(
            a.session.as_deref(),
            Some("60b2644b-68a2-42e9-b898-9453486e7e00")
        );
        assert_eq!(a.title.as_deref(), Some("Kopling message delivery test"));
    }

    #[test]
    fn its_errors_are_errors() {
        let json = r#"{"id":"cli:agent:list","error":{"code":"server_not_running","message":"no herdr server is running"}}"#;
        assert_eq!(
            parse(json).unwrap_err().to_string(),
            "no herdr server is running"
        );
    }

    #[test]
    fn other_programs_are_left_out() {
        let json = r#"{"result":{"agents":[{"agent":"gemini","agent_status":"idle","pane_id":"w1:p2","cwd":"/r"}]}}"#;
        assert!(parse(json).unwrap().is_empty());
    }
}
