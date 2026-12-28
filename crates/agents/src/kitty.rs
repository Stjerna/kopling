//! kitty: `kitty @ ls` names every window, and the programs in front in
//! each. kitty can't say whether an agent is busy. A window whose
//! screen asks you something counts as waiting for you.
//!
//! Only with remote control on. kitty is found at `KITTY_LISTEN_ON`, else
//! at its sockets in the temp folder (`listen_on unix:/tmp/kitty` makes
//! `/tmp/kitty-<pid>`), else through the terminal kopling runs in. One
//! that doesn't answer has no agents: it's not an error.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::kind::Kind;
use crate::run::{Refused, run};
use crate::{Cx, Found, State, Terminal};

/// How long one `kitty @` call may take.
const LIMIT: Duration = Duration::from_secs(2);

/// Where `kitty` is: on PATH, else in kitty.app on macOS.
pub(crate) fn find() -> Option<PathBuf> {
    crate::run::which("kitty").or_else(|| {
        let app = Path::new("/Applications/kitty.app/Contents/MacOS/kitty");
        (cfg!(target_os = "macos") && app.is_file()).then(|| app.to_path_buf())
    })
}

/// kitty, with its `kitty` command.
pub(crate) struct Kitty<'a>(pub &'a Path);

#[derive(Deserialize)]
struct OsWindow {
    #[serde(default)]
    tabs: Vec<Tab>,
}

#[derive(Deserialize)]
struct Tab {
    #[serde(default)]
    windows: Vec<Window>,
}

#[derive(Deserialize)]
struct Window {
    id: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default)]
    foreground_processes: Vec<Process>,
}

#[derive(Deserialize)]
struct Process {
    pid: u32,
    #[serde(default)]
    cmdline: Option<Vec<String>>,
    #[serde(default)]
    cwd: Option<PathBuf>,
}

/// A pane names the kitty it's in, when it's reached at an address:
/// `unix:/tmp/kitty-12:7`. Just `7` through the terminal.
pub(crate) fn pane(to: Option<&str>, id: u64) -> String {
    match to {
        Some(to) => format!("{to}:{id}"),
        None => id.to_string(),
    }
}

/// The kitty a pane is in, and its window there.
pub(crate) fn split(pane: &str) -> (Option<&str>, &str) {
    match pane.rsplit_once(':') {
        Some((to, id)) => (Some(to), id),
        None => (None, pane),
    }
}

/// The agents in what `kitty @ ls` says, reached at `to`.
pub(crate) fn parse(json: &str, to: Option<&str>, cx: &Cx) -> Result<Vec<Found>> {
    let os: Vec<OsWindow> = serde_json::from_str(json).context("kitty @ ls")?;
    Ok(os
        .into_iter()
        .flat_map(|o| o.tabs)
        .flat_map(|t| t.windows)
        .filter_map(|w| {
            // The group's leader is its oldest: the lowest pid that's an
            // agent.
            let mut procs = w.foreground_processes;
            procs.sort_by_key(|p| p.pid);
            let (process, kind) = procs.iter().find_map(|p| {
                let cmd = p.cmdline.as_ref()?;
                let kind = crate::fg::kind_of(&cmd.join(" "), cx.commands)?;
                Some((p, kind))
            })?;
            Some(Found {
                pane: pane(to, w.id),
                kind,
                cwd: process.cwd.clone().or(w.cwd)?,
                state: State::Untold,
                session: kind.session_of(process.pid, cx.home),
                title: crate::title(&w.title, kind),
            })
        })
        .collect())
}

/// Where kitty may be reached: `None` is through the terminal.
fn addresses() -> Vec<Option<String>> {
    if let Some(to) = std::env::var("KITTY_LISTEN_ON")
        .ok()
        .filter(|s| !s.is_empty())
    {
        return vec![Some(to)];
    }
    let mut dirs = vec![PathBuf::from("/tmp")];
    dirs.extend(std::env::var_os("TMPDIR").map(PathBuf::from));
    dirs.dedup();
    let mut found: Vec<Option<String>> = dirs
        .iter()
        .flat_map(|d| sockets(d))
        .map(|p| Some(format!("unix:{}", p.display())))
        .collect();
    found.push(None);
    found
}

/// kitty's sockets in `dir`: named like `kitty-<pid>`.
fn sockets(dir: &Path) -> Vec<PathBuf> {
    use std::os::unix::fs::FileTypeExt;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("kitty"))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_socket()))
        .map(|e| e.path())
        .collect()
}

impl Kitty<'_> {
    fn call(&self, to: Option<&str>, args: &[&str], input: Option<&str>) -> Result<String> {
        let mut all = vec!["@"];
        if let Some(to) = to {
            all.extend(["--to", to]);
        }
        all.extend_from_slice(args);
        let out = run(self.0, &all, input, LIMIT)?;
        if !out.ok {
            bail!(Refused(format!(
                "kitty @ {}: {}",
                args[0],
                out.stderr.trim()
            )));
        }
        Ok(out.stdout)
    }
}

impl Terminal for Kitty<'_> {
    fn list(&self, cx: &Cx) -> Result<Vec<Found>> {
        let mut found = Vec::new();
        let mut failed = None;
        for to in addresses() {
            match self.call(to.as_deref(), &["ls"], None) {
                Ok(json) => found.extend(parse(&json, to.as_deref(), cx)?),
                // No kitty at that address.
                Err(e) if e.is::<Refused>() => {}
                Err(e) => failed = Some(e),
            }
        }
        match failed {
            Some(e) if found.is_empty() => Err(e),
            _ => Ok(found),
        }
    }

    /// The agent in `pane`, waiting for you when its screen asks
    /// something: Enter would answer it.
    fn get(&self, pane: &str, cx: &Cx) -> Option<Found> {
        let (to, id) = split(pane);
        let json = self.call(to, &["ls"], None).ok()?;
        let mut found = parse(&json, to, cx)
            .ok()?
            .into_iter()
            .find(|f| f.pane == pane)?;
        let window = format!("id:{id}");
        if found.state == State::Untold
            && self
                .call(to, &["get-text", "--match", &window], None)
                .is_ok_and(|s| crate::asks(&s))
        {
            found.state = State::Blocked;
        }
        Some(found)
    }

    /// Pastes `text`, with paste markers when the program asks for them,
    /// so its lines stay one prompt, then presses Enter.
    fn send(&self, pane: &str, text: &str) -> Result<()> {
        let (to, id) = split(pane);
        let window = format!("id:{id}");
        self.call(
            to,
            &[
                "send-text",
                "--match",
                &window,
                "--bracketed-paste",
                "auto",
                "--stdin",
            ],
            Some(text),
        )
        .context("couldn't type into the pane")?;
        // Give the program a moment to take the paste in, before Enter.
        std::thread::sleep(Duration::from_millis(300));
        self.call(to, &["send-key", "--match", &window, "enter"], None)
            .map(drop)
    }

    /// A new tab, in the first kitty that answers, keeping the focus.
    fn start(&self, repo: &Path, kind: Kind, args: &[String], cx: &Cx) -> Result<String> {
        let cwd = repo.to_str().context("the repo's path isn't text")?;
        let to = addresses()
            .into_iter()
            .find(|to| self.call(to.as_deref(), &["ls"], None).is_ok())
            .context("kitty doesn't answer")?;
        let mut all = vec!["launch", "--type=tab", "--keep-focus", "--cwd", cwd];
        all.push(cx.commands.of(kind));
        all.extend(args.iter().map(String::as_str));
        let id = self.call(to.as_deref(), &all, None)?;
        let id: u64 = id
            .trim()
            .parse()
            .with_context(|| format!("kitty @ launch said {:?}, not a window", id.trim()))?;
        Ok(pane(to.as_deref(), id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Commands;

    const LS: &str = r#"[{"id":1,"tabs":[{"id":1,"windows":[
      {"id":7,"title":"✳ Fix the login","pid":100,"cwd":"/home/me",
       "cmdline":["/bin/zsh"],
       "foreground_processes":[
         {"pid":205,"cmdline":["rg","foo"],"cwd":"/home/me/app"},
         {"pid":200,"cmdline":["/opt/claude-code/bin/claude"],"cwd":"/home/me/app"}]},
      {"id":8,"title":"zsh","pid":300,"cwd":"/home/me",
       "foreground_processes":[{"pid":300,"cmdline":["-zsh"],"cwd":"/home/me"}]}
    ]}]}]"#;

    #[test]
    fn reads_what_kitty_says() {
        let home = tempfile::tempdir().unwrap();
        let cx = Cx {
            home: home.path(),
            commands: &Commands::default(),
        };
        let found = parse(LS, Some("unix:/tmp/kitty-12"), &cx).unwrap();
        assert_eq!(found.len(), 1);
        let a = &found[0];
        assert_eq!(a.pane, "unix:/tmp/kitty-12:7");
        assert_eq!(a.kind, Kind::ClaudeCode);
        assert_eq!(a.cwd, PathBuf::from("/home/me/app"));
        assert_eq!(a.state, State::Untold);
        assert_eq!(a.title.as_deref(), Some("Fix the login"));
        assert_eq!(parse(LS, None, &cx).unwrap()[0].pane, "7");
    }

    #[test]
    fn a_pane_names_its_kitty() {
        assert_eq!(
            split("unix:/tmp/kitty-12:7"),
            (Some("unix:/tmp/kitty-12"), "7")
        );
        assert_eq!(split("7"), (None, "7"));
    }
}
