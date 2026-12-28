//! Rex: every pane, what runs in it, and the state it reports.
//!
//! `rex ls`, then `block ls` for each session, then `process` and
//! `program_status` for each pane. Never with `--autostart`: kopling
//! doesn't start a Rex that isn't running.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::commands::Commands;
use crate::kind::Kind;
use crate::run::{Refused, run};
use crate::{Cx, Found, State, Terminal};

/// How long one `rex` call may take.
const LIMIT: Duration = Duration::from_secs(2);

/// Where `rex` is: on PATH, else where Rex installs it on macOS. Rex puts
/// it on PATH only in its own panes, so a server started by the app, from
/// Finder or the Dock, doesn't find it there.
pub(crate) fn find(home: &Path) -> Option<PathBuf> {
    crate::run::which("rex").or_else(|| installed(home))
}

/// `rex` where Rex installs it: first the server Rex runs, the one it puts
/// on PATH in its own panes, then the one inside Rex.app.
fn installed(home: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    places(home).into_iter().find(|p| p.is_file())
}

fn places(home: &Path) -> [PathBuf; 3] {
    const SERVER: &str = "Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex";
    const IN_APP: &str = "Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex";
    [
        home.join(SERVER),
        Path::new("/Applications").join(IN_APP),
        home.join("Applications").join(IN_APP),
    ]
}

#[derive(Deserialize)]
struct Sessions {
    sessions: Vec<Session>,
}

#[derive(Deserialize)]
struct Session {
    session_id: String,
}

#[derive(Deserialize)]
struct Blocks {
    blocks: Vec<Block>,
}

#[derive(Deserialize)]
struct Block {
    block_id: String,
    #[serde(default)]
    creator_name: String,
}

/// What `process` says runs in a pane.
#[derive(Debug, Deserialize, PartialEq)]
pub(crate) struct Process {
    pub foreground: Option<Program>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub(crate) struct Program {
    pub pid: u32,
    #[serde(default)]
    pub argv0: String,
    #[serde(default)]
    pub invoked_path: String,
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    /// Its whole command line, from `ps`, when Rex's names don't say
    /// which agent it is: pi runs as `node …/pi`, and Rex calls it
    /// `node`.
    #[serde(skip)]
    pub args: Option<String>,
}

/// `program`'s command line, from `ps`.
fn args_of(pid: u32) -> Option<String> {
    let pid = pid.to_string();
    let out = run(
        Path::new("ps"),
        &["-ww", "-o", "args=", "-p", &pid],
        None,
        LIMIT,
    )
    .ok()?;
    let args = out.stdout.trim();
    (out.ok && !args.is_empty()).then(|| args.to_string())
}

#[derive(Deserialize)]
struct Statuses {
    records: Vec<Record>,
}

#[derive(Deserialize)]
struct Record {
    /// Set on a child record, like `build/test`. The root has none.
    id: Option<String>,
    state: String,
    #[serde(default)]
    app: String,
}

pub(crate) fn session_ids(json: &str) -> Result<Vec<String>> {
    let s: Sessions = serde_json::from_str(json).context("rex ls")?;
    Ok(s.sessions.into_iter().map(|s| s.session_id).collect())
}

/// The terminal panes in a session.
pub(crate) fn terminals(json: &str) -> Result<Vec<String>> {
    let b: Blocks = serde_json::from_str(json).context("rex block ls")?;
    Ok(b.blocks
        .into_iter()
        .filter(|b| b.creator_name.is_empty() || b.creator_name.ends_with(".terminal"))
        .map(|b| b.block_id)
        .collect())
}

pub(crate) fn process(json: &str) -> Result<Process> {
    serde_json::from_str(json).context("rex process")
}

/// The state the pane's program reports, and the `app` it says it is.
pub(crate) fn status(json: &str) -> Result<Option<(State, String)>> {
    let s: Statuses = serde_json::from_str(json).context("rex program_status")?;
    Ok(s.records
        .into_iter()
        .find(|r| r.id.is_none())
        .map(|r| (State::from_name(&r.state), r.app)))
}

/// The agent a pane runs, from what Rex said about it.
pub(crate) fn agent(
    pane: String,
    process: Process,
    status: Option<(State, String)>,
    home: &Path,
    commands: &Commands,
) -> Option<Found> {
    let program = process.foreground?;
    // A command of your own, like `acme-claude`, is its agent too.
    let kind = status
        .as_ref()
        .and_then(|(_, app)| Kind::from_name(app))
        .or_else(|| commands.kind_of(&program.argv0))
        .or_else(|| commands.kind_of(&program.invoked_path))
        .or_else(|| crate::fg::kind_of(program.args.as_deref()?, commands))?;
    // A state another program reported, like a build before the agent
    // started, isn't the agent's.
    let state = match &status {
        Some((state, app)) if app.is_empty() || Kind::from_name(app) == Some(kind) => *state,
        _ => State::Unknown,
    };
    Some(Found {
        pane,
        kind,
        cwd: program.cwd?,
        state,
        session: kind.session_of(program.pid, home),
        title: None,
    })
}

fn call(rex: &Path, args: &[&str]) -> Result<String> {
    let mut all = vec!["--autostart=false"];
    all.extend_from_slice(args);
    let out = run(rex, &all, None, LIMIT)?;
    if !out.ok {
        bail!(Refused(format!(
            "rex {}: {}",
            args.join(" "),
            out.stderr.trim()
        )));
    }
    Ok(out.stdout)
}

/// Every agent in every Rex session.
pub(crate) fn list(rex: &Path, home: &Path, commands: &Commands) -> Result<Vec<Found>> {
    let mut panes = Vec::new();
    for session in session_ids(&call(rex, &["ls", "--json"])?)? {
        // Rex runs, as it just answered: an error here is a real one.
        let blocks = call(rex, &["block", "ls", "-s", &session, "--json"])
            .map_err(|e| anyhow::anyhow!("{e:#}"))?;
        panes.extend(terminals(&blocks)?);
    }
    let found = std::thread::scope(|s| {
        let asks: Vec<_> = panes
            .into_iter()
            .map(|pane| s.spawn(move || one(rex, pane, home, commands, true)))
            .collect();
        asks.into_iter()
            .filter_map(|a| a.join().ok().flatten())
            .collect()
    });
    Ok(found)
}

/// The agent in one pane, as it is now, with the pane's title when
/// `titled`. `None` when there's none, or the pane is gone.
pub(crate) fn one(
    rex: &Path,
    pane: String,
    home: &Path,
    commands: &Commands,
    titled: bool,
) -> Option<Found> {
    let mut process = process(&call(rex, &["block", "call", "-b", &pane, "process"]).ok()?).ok()?;
    // Rex names a node program `node`: its command line says more.
    if let Some(p) = &mut process.foreground
        && commands.kind_of(&p.argv0).is_none()
        && commands.kind_of(&p.invoked_path).is_none()
    {
        p.args = args_of(p.pid);
    }
    let status = call(rex, &["block", "call", "-b", &pane, "program_status"])
        .ok()
        .and_then(|json| status(&json).ok().flatten());
    let mut found = agent(pane, process, status, home, commands)?;
    if titled {
        found.title = call(rex, &["block", "call", "-b", &found.pane, "title"])
            .ok()
            .and_then(|json| pane_title(&json))
            .and_then(|t| crate::title(&t, found.kind));
    }
    Some(found)
}

/// What `title` says.
pub(crate) fn pane_title(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v["title"].as_str().map(str::to_string)
}

/// Pastes `text` into the pane, then presses Enter, as a person would.
/// The paste markers keep its lines in one prompt.
pub(crate) fn send(rex: &Path, pane: &str, text: &str) -> Result<()> {
    let data = serde_json::json!({ "data": format!("\x1b[200~{text}\x1b[201~") }).to_string();
    let out = run(
        rex,
        &[
            "--autostart=false",
            "block",
            "call",
            "-b",
            pane,
            "write",
            "-",
        ],
        Some(&data),
        LIMIT,
    )?;
    if !out.ok {
        bail!("couldn't type into the pane: {}", out.stderr.trim());
    }
    // Give the program a moment to take the paste in, before Enter.
    std::thread::sleep(Duration::from_millis(300));
    call(rex, &["send-key", "-b", pane, "enter"]).map(drop)
}

/// Rex, with its `rex` command.
pub(crate) struct Rex<'a>(pub &'a Path);

impl Terminal for Rex<'_> {
    fn list(&self, cx: &Cx) -> Result<Vec<Found>> {
        list(self.0, cx.home, cx.commands)
    }

    fn get(&self, pane: &str, cx: &Cx) -> Option<Found> {
        one(self.0, pane.to_string(), cx.home, cx.commands, false)
    }

    fn send(&self, pane: &str, text: &str) -> Result<()> {
        send(self.0, pane, text)
    }

    fn start(&self, repo: &Path, kind: Kind, args: &[String], cx: &Cx) -> Result<String> {
        let mut command = vec![cx.commands.of(kind).to_string()];
        command.extend(args.iter().cloned());
        start(self.0, repo, &command)
    }
}

#[derive(Deserialize)]
struct Clients {
    clients: Vec<Client>,
}

#[derive(Deserialize)]
struct Client {
    #[serde(default)]
    info: Option<ClientInfo>,
    #[serde(default)]
    connection_state: String,
    #[serde(default)]
    session_ids: Vec<String>,
}

#[derive(Deserialize)]
struct ClientInfo {
    #[serde(default)]
    kind: String,
}

/// The session the Rex app shows, for a new pane to open in.
pub(crate) fn shown_session(json: &str) -> Option<String> {
    let c: Clients = serde_json::from_str(json).ok()?;
    c.clients
        .into_iter()
        .filter(|c| c.connection_state == "connected")
        .filter(|c| c.info.as_ref().is_some_and(|i| i.kind == "app"))
        .find_map(|c| c.session_ids.into_iter().next())
}

/// Runs `command` in a new window of the session the Rex app shows, in
/// `cwd`, without taking the focus. Returns the new pane.
pub(crate) fn start(rex: &Path, cwd: &Path, command: &[String]) -> Result<String> {
    let session = shown_session(&call(rex, &["client", "ls", "--json"])?)
        .or_else(|| {
            call(rex, &["ls", "--json"])
                .ok()
                .and_then(|j| session_ids(&j).ok()?.into_iter().next())
        })
        .context("Rex has no session to open it in")?;
    let cwd = cwd.to_str().context("the repo's path isn't text")?;
    let mut args = vec![
        "run",
        "-s",
        &session,
        "--cwd",
        cwd,
        "--focus=false",
        "--interactive",
        "--",
    ];
    args.extend(command.iter().map(String::as_str));
    let pane = call(rex, &args)?.trim().to_string();
    if !pane.starts_with("block:") {
        bail!("rex run said {pane:?}, not a pane");
    }
    Ok(pane)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn reads_what_rex_says() {
        assert_eq!(
            session_ids(&fixture("rex-sessions.json")).unwrap(),
            ["session:01a1fd52-3ac4-73c0-9d43-24c4a81001a8"]
        );
        assert_eq!(terminals(&fixture("rex-blocks.json")).unwrap().len(), 3);
        let p = process(&fixture("rex-process.json")).unwrap();
        let fg = p.foreground.as_ref().unwrap();
        assert_eq!((fg.pid, fg.argv0.as_str()), (21713, "claude"));
        assert_eq!(
            status(&fixture("rex-status.json")).unwrap(),
            Some((State::Done, "claude-code".to_string()))
        );
    }

    #[test]
    fn a_pane_running_claude_code_is_an_agent() {
        let home = tempfile::tempdir().unwrap();
        let found = agent(
            "block:1".into(),
            process(&fixture("rex-process.json")).unwrap(),
            status(&fixture("rex-status.json")).unwrap(),
            home.path(),
            &Commands::default(),
        )
        .unwrap();
        assert_eq!(found.kind, Kind::ClaudeCode);
        assert_eq!(found.state, State::Done);
        assert_eq!(
            found.cwd,
            PathBuf::from("/Users/me/code/canvas-review-code")
        );
    }

    #[test]
    fn reads_a_panes_title() {
        let json = r#"{"title":"Main.rs port change from kopling","owner":{"pid":30002,"name":"2.1.332"}}"#;
        assert_eq!(
            pane_title(json).as_deref(),
            Some("Main.rs port change from kopling")
        );
        assert_eq!(pane_title("{}"), None);
    }

    #[test]
    fn a_shell_is_not_an_agent() {
        let p = Process {
            foreground: Some(Program {
                pid: 1,
                argv0: "-zsh".into(),
                invoked_path: "/bin/zsh".into(),
                cwd: Some("/r".into()),
                args: Some("-zsh".into()),
            }),
        };
        assert!(agent("b".into(), p, None, Path::new("/"), &Commands::default()).is_none());
    }

    #[test]
    fn pi_under_node_is_found_by_its_command_line() {
        let p = || Process {
            foreground: Some(Program {
                pid: 1,
                argv0: "node".into(),
                invoked_path: "/usr/bin/node".into(),
                cwd: Some("/r".into()),
                args: Some("node /home/me/.local/bin/pi --provider github-copilot".into()),
            }),
        };
        let found = agent("b".into(), p(), None, Path::new("/"), &Commands::default()).unwrap();
        assert_eq!(found.kind, Kind::Pi);
    }

    #[test]
    fn a_pane_running_your_own_command_is_its_agent() {
        let p = || Process {
            foreground: Some(Program {
                pid: 1,
                argv0: "acme-claude".into(),
                invoked_path: "/opt/acme/bin/acme-claude".into(),
                cwd: Some("/r".into()),
                args: None,
            }),
        };
        let acme = Commands::default().with(Kind::ClaudeCode, "acme-claude");
        let found = agent("b".into(), p(), None, Path::new("/"), &acme).unwrap();
        assert_eq!(found.kind, Kind::ClaudeCode);
        // Without it set, it's just a program.
        assert!(agent("b".into(), p(), None, Path::new("/"), &Commands::default()).is_none());
    }

    #[test]
    fn a_state_another_program_reported_is_unknown() {
        let p = process(&fixture("rex-process.json")).unwrap();
        let found = agent(
            "b".into(),
            p,
            Some((State::Idle, "make".into())),
            Path::new("/"),
            &Commands::default(),
        )
        .unwrap();
        assert_eq!(found.state, State::Unknown);
        // No status at all: Claude Code by its command, state unknown.
        let p = process(&fixture("rex-process.json")).unwrap();
        assert_eq!(
            agent("b".into(), p, None, Path::new("/"), &Commands::default())
                .unwrap()
                .state,
            State::Unknown
        );
    }

    #[test]
    fn rex_is_found_where_rex_installs_it() {
        let [server, app, own_app] = places(Path::new("/Users/me"));
        assert!(server.starts_with("/Users/me/Library/Application Support/com.superlogical.rex"));
        assert!(server.ends_with("Versions/Current/Rex Server.app/Contents/MacOS/rex"));
        assert!(app.starts_with("/Applications/Rex.app"));
        assert!(own_app.starts_with("/Users/me/Applications/Rex.app"));
        assert!(app.ends_with("Contents/MacOS/rex") && own_app.ends_with("Contents/MacOS/rex"));
    }

    #[test]
    fn a_new_pane_opens_where_the_app_looks() {
        let json = r#"{"clients":[
            {"connection_state":"connected","session_ids":["session:cli"]},
            {"info":{"kind":"app"},"connection_state":"connected","session_ids":["session:app"]}]}"#;
        assert_eq!(shown_session(json).as_deref(), Some("session:app"));
        assert_eq!(shown_session(r#"{"clients":[]}"#), None);
    }
}
