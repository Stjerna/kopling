//! The coding agents running in terminal panes on this computer: in Rex,
//! Herdr, tmux, WezTerm and kitty. Which run in a repo, whether they're free, typing a
//! prompt into one, opening a new one, and reading what one answered.
//!
//! Each only when its command is on PATH and it runs. kopling never
//! starts one. Only Rex and Herdr say whether an agent is busy.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// A host that isn't there, or didn't answer, and why.
type HostError = (Host, String);

pub mod answer;
pub mod commands;
mod fg;
mod herdr;
pub mod kind;
mod kitty;
mod opencode;
mod rex;
mod run;
pub mod setup;
mod tmux;
mod wezterm;

pub use commands::Commands;
pub use kind::Kind;

/// Where an agent runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Host {
    Rex,
    Herdr,
    Tmux,
    Wezterm,
    Kitty,
}

impl Host {
    pub const ALL: [Host; 5] = [
        Host::Rex,
        Host::Herdr,
        Host::Tmux,
        Host::Wezterm,
        Host::Kitty,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Host::Rex => "Rex",
            Host::Herdr => "Herdr",
            Host::Tmux => "tmux",
            Host::Wezterm => "WezTerm",
            Host::Kitty => "kitty",
        }
    }
}

/// The pane a run of kopling came from, like the agent that called
/// `open_canvas`: the tab connects its comments to the agent there, if
/// one runs there and the tab has no connection yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opener {
    pub host: Host,
    pub pane: String,
}

impl Opener {
    /// The pane this process runs in, as the host tells its children:
    /// `TMUX_PANE` in tmux, `REX_BLOCK` in Rex, `WEZTERM_PANE` in WezTerm,
    /// `KITTY_WINDOW_ID` in kitty. The innermost first: tmux can run in
    /// another terminal's pane. Agents pass it on to the MCP servers they
    /// start, and to the commands they run.
    pub fn here() -> Option<Opener> {
        Opener::from_env(|name| std::env::var(name).ok())
    }

    fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<Opener> {
        let var = |name| {
            var(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        [
            ("TMUX_PANE", Host::Tmux),
            ("REX_BLOCK", Host::Rex),
            ("WEZTERM_PANE", Host::Wezterm),
            ("KITTY_WINDOW_ID", Host::Kitty),
        ]
        .into_iter()
        .find_map(|(name, host)| {
            let mut pane = var(name)?;
            // A kitty reached at an address names it in its panes.
            if host == Host::Kitty
                && let Some(to) = var("KITTY_LISTEN_ON")
            {
                pane = format!("{to}:{pane}");
            }
            Some(Opener { host, pane })
        })
    }
}

/// What an agent says it's doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Working,
    /// Finished a turn, and waits at its prompt.
    Done,
    /// Waits for you: a permission, a question, a login.
    Blocked,
    Error,
    /// It doesn't say.
    Unknown,
    /// Its terminal can't tell: you know whether it's busy.
    Untold,
}

impl State {
    fn from_name(name: &str) -> State {
        match name {
            "idle" => State::Idle,
            "working" => State::Working,
            "done" => State::Done,
            "blocked" => State::Blocked,
            "error" => State::Error,
            _ => State::Unknown,
        }
    }

    /// Whether a prompt may be typed in now. Never while it works, and
    /// never while it's blocked: the text could answer its question.
    /// Always when its terminal can't tell.
    pub fn free(self) -> bool {
        matches!(self, State::Idle | State::Done | State::Untold)
    }
}

/// An agent in a pane, as a host reports it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub pane: String,
    pub kind: Kind,
    pub cwd: PathBuf,
    pub state: State,
    pub session: Option<String>,
    pub title: Option<String>,
}

/// An agent in a pane, working in a repo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub host: Host,
    /// Like `block:…` in Rex, `w1:p1` in Herdr, `%3` in tmux, `3` in
    /// WezTerm, `unix:/tmp/kitty-12:3` in kitty.
    pub pane: String,
    pub kind: Kind,
    pub cwd: PathBuf,
    /// The worktree it runs in, when it's another one of the repo.
    pub worktree: Option<PathBuf>,
    pub state: State,
    /// Its session, when it can be found.
    pub session: Option<String>,
    /// The pane's title, as the agent sets it: what the session is
    /// about, like "Fix the login redirect". Not when it's only the
    /// agent's name.
    pub title: Option<String>,
}

/// The context a host reads agents with.
pub(crate) struct Cx<'a> {
    pub home: &'a Path,
    pub commands: &'a Commands,
}

/// A terminal agents run in: it lists them, types into one, and opens a
/// new one.
pub(crate) trait Terminal: Sync {
    /// Every agent in it. An error when it doesn't answer.
    fn list(&self, cx: &Cx) -> Result<Vec<Found>>;

    /// The agent in one pane, as it is now.
    fn get(&self, pane: &str, cx: &Cx) -> Option<Found> {
        self.list(cx).ok()?.into_iter().find(|f| f.pane == pane)
    }

    /// Types `text` into `pane` as one prompt, and presses Enter.
    fn send(&self, pane: &str, text: &str) -> Result<()>;

    /// Opens `kind` in a new pane in `repo`, with `args`, without taking
    /// the focus. Returns the pane.
    fn start(&self, repo: &Path, kind: Kind, args: &[String], cx: &Cx) -> Result<String>;
}

/// The terminals, where they are on this computer.
#[derive(Debug, Clone, Default)]
pub struct Hosts {
    pub rex: Option<PathBuf>,
    pub herdr: Option<PathBuf>,
    pub tmux: Option<PathBuf>,
    pub kitty: Option<PathBuf>,
    pub wezterm: Option<PathBuf>,
    /// The home folder, where agents keep their sessions.
    pub home: PathBuf,
}

impl Hosts {
    /// The ones on PATH, and Rex where it installs itself.
    pub fn find() -> Hosts {
        let home = std::env::home_dir().unwrap_or_default();
        Hosts {
            rex: rex::find(&home),
            herdr: run::which("herdr"),
            tmux: run::which("tmux"),
            kitty: kitty::find(),
            wezterm: wezterm::find(),
            home,
        }
    }

    /// The agents installed here: their command is on PATH, so a new
    /// session of them can open.
    pub fn installed() -> Vec<Kind> {
        let commands = Commands::load();
        Kind::ALL
            .into_iter()
            .filter(|k| commands.installed(*k))
            .collect()
    }

    /// The hosts on this computer.
    pub fn here(&self) -> Vec<Host> {
        Host::ALL.into_iter().filter(|h| self.has(*h)).collect()
    }

    /// Whether there's any, so comments can go to an agent.
    pub fn any(&self) -> bool {
        !self.here().is_empty()
    }

    pub fn has(&self, host: Host) -> bool {
        self.program(host).is_some()
    }

    fn program(&self, host: Host) -> Option<&Path> {
        match host {
            Host::Rex => self.rex.as_deref(),
            Host::Herdr => self.herdr.as_deref(),
            Host::Tmux => self.tmux.as_deref(),
            Host::Kitty => self.kitty.as_deref(),
            Host::Wezterm => self.wezterm.as_deref(),
        }
    }

    fn terminal(&self, host: Host) -> Option<Box<dyn Terminal + '_>> {
        let program = self.program(host)?;
        Some(match host {
            Host::Rex => Box::new(rex::Rex(program)),
            Host::Herdr => Box::new(herdr::Herdr(program)),
            Host::Tmux => Box::new(tmux::Tmux(program)),
            Host::Kitty => Box::new(kitty::Kitty(program)),
            Host::Wezterm => Box::new(wezterm::WezTerm(program)),
        })
    }

    /// Every agent on this computer, by host. A host that isn't there,
    /// or doesn't answer, has none: it's in the second list, with why.
    fn everyone(&self) -> (Vec<(Host, Found)>, Vec<HostError>) {
        let commands = &Commands::load();
        let cx = &Cx {
            home: &self.home,
            commands,
        };
        let terminals: Vec<_> = Host::ALL
            .into_iter()
            .filter_map(|h| Some((h, self.terminal(h)?)))
            .collect();
        let results: Vec<(Host, Result<Vec<Found>>)> = std::thread::scope(|s| {
            let asks: Vec<_> = terminals
                .iter()
                .map(|(h, t)| (*h, s.spawn(move || t.list(cx))))
                .collect();
            asks.into_iter()
                .map(|(h, a)| {
                    let r = a
                        .join()
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("it failed")));
                    (h, r)
                })
                .collect()
        });
        let mut found = Vec::new();
        let mut errors = Vec::new();
        for (host, result) in results {
            match result {
                Ok(list) => found.extend(list.into_iter().map(|f| (host, f))),
                Err(e) => errors.push((host, format!("{e:#}"))),
            }
        }
        (found, errors)
    }

    /// The agents working in `repo`, or in another worktree of it. And
    /// the hosts that failed to answer, like a terminal that isn't
    /// running, with why.
    pub fn list(&self, repo: &Path) -> (Vec<Agent>, Vec<(Host, String)>) {
        let (found, errors) = self.everyone();
        let Some(home) = RepoHome::of(repo) else {
            return (Vec::new(), errors);
        };
        let mut cache = HashMap::new();
        let mut agents: Vec<Agent> = found
            .into_iter()
            .filter_map(|(host, f)| {
                let worktree = cache
                    .entry(f.cwd.clone())
                    .or_insert_with(|| home.place(&f.cwd))
                    .clone()?;
                Some(Agent {
                    host,
                    pane: f.pane,
                    kind: f.kind,
                    cwd: f.cwd,
                    worktree,
                    state: f.state,
                    session: f.session,
                    title: f.title,
                })
            })
            .collect();
        // A terminal can run inside another's pane, like Herdr in Rex:
        // then the outer one sees the inner one, not the agent, so
        // nothing shows twice. Same repo first, then by pane.
        agents.sort_by(|a, b| {
            (a.worktree.is_some(), a.host as u8, &a.pane).cmp(&(
                b.worktree.is_some(),
                b.host as u8,
                &b.pane,
            ))
        });
        (agents, errors)
    }

    /// The agent in one pane, as it is now. `None` when the pane is gone
    /// or runs no agent.
    pub fn get(&self, host: Host, pane: &str) -> Option<Agent> {
        let terminal = self.terminal(host)?;
        let commands = Commands::load();
        let cx = Cx {
            home: &self.home,
            commands: &commands,
        };
        let found = terminal.get(pane, &cx)?;
        Some(Agent {
            host,
            pane: found.pane,
            kind: found.kind,
            cwd: found.cwd,
            worktree: None,
            state: found.state,
            session: found.session,
            title: found.title,
        })
    }

    /// Types `text` into the agent in `pane`, as one prompt, if it's
    /// still a `kind` in session `session`, and free. Checks right before.
    pub fn send(
        &self,
        host: Host,
        pane: &str,
        kind: Kind,
        session: Option<&str>,
        text: &str,
    ) -> Result<Agent> {
        let terminal = self
            .terminal(host)
            .with_context(|| format!("{} isn't on this computer", host.name()))?;
        let Some(now) = self.get(host, pane) else {
            bail!("The agent isn't running any more.");
        };
        if now.kind != kind {
            bail!(
                "{} runs in that pane now, not {}.",
                now.kind.name(),
                kind.name()
            );
        }
        if let (Some(want), Some(is)) = (session, now.session.as_deref())
            && want != is
        {
            bail!("Another session runs in that pane now.");
        }
        if !now.state.free() {
            bail!("{} is {}.", now.kind.name(), state_words(now.state));
        }
        terminal.send(pane, text)?;
        Ok(now)
    }

    /// Opens `kind` in a new pane in `repo`, in `host`: a new session, or
    /// `resume` again. Returns the pane, once the agent shows there.
    pub fn start(
        &self,
        host: Host,
        repo: &Path,
        kind: Kind,
        resume: Option<&str>,
    ) -> Result<String> {
        let terminal = self
            .terminal(host)
            .with_context(|| format!("{} isn't on this computer", host.name()))?;
        let args = match resume {
            Some(id) => kind
                .resume(id)
                .with_context(|| format!("{} can't open a session again", kind.name()))?,
            None => Vec::new(),
        };
        let commands = Commands::load();
        let cx = Cx {
            home: &self.home,
            commands: &commands,
        };
        terminal.start(repo, kind, &args, &cx)
    }

    /// The command that opens `kind` in `repo`, for you to run when
    /// neither host is here.
    pub fn command(repo: &Path, kind: Kind, resume: Option<&str>, commands: &Commands) -> String {
        let mut words = vec![quote(commands.of(kind))];
        words.extend(resume.and_then(|id| kind.resume(id)).unwrap_or_default());
        format!(
            "cd {} && {}",
            quote(&repo.to_string_lossy()),
            words.join(" ")
        )
    }
}

fn quote(s: &str) -> String {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

/// Whether a screen asks you something, like Claude Code's "Do you
/// trust this folder?" or a permission: what Enter would answer.
pub(crate) fn asks(screen: &str) -> bool {
    const QUESTIONS: [&str; 3] = [
        "Enter to confirm",
        "trust this folder",
        "Do you want to proceed?",
    ];
    QUESTIONS.iter().any(|q| screen.contains(q))
}

/// A pane's title as a name for its session: without the marks agents
/// put in front, like Claude Code's "✳ ", and `None` when it says
/// nothing more than which agent it is.
pub(crate) fn title(raw: &str, kind: Kind) -> Option<String> {
    let t = raw
        .trim()
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim();
    let plain = |s: &str| s.eq_ignore_ascii_case(t);
    if t.is_empty() || plain(kind.name()) || plain(kind.command()) {
        return None;
    }
    Some(t.chars().take(120).collect())
}

/// "busy", "waiting for you", as a sentence ends.
pub fn state_words(state: State) -> &'static str {
    match state {
        State::Idle | State::Done | State::Untold => "free",
        State::Working => "busy",
        State::Blocked => "waiting for you",
        State::Error => "stopped with an error",
        State::Unknown => "not saying whether it's busy",
    }
}

/// A repo, to tell whether a folder is in it, or in another of its
/// worktrees.
struct RepoHome {
    common: PathBuf,
    workdir: PathBuf,
}

impl RepoHome {
    fn of(repo: &Path) -> Option<RepoHome> {
        let r = git2::Repository::discover(repo).ok()?;
        Some(RepoHome {
            common: canonical(r.commondir()),
            workdir: canonical(r.workdir()?),
        })
    }

    /// `Some(None)` in this worktree, `Some(Some(dir))` in another of the
    /// repo's, `None` outside it.
    fn place(&self, dir: &Path) -> Option<Option<PathBuf>> {
        let r = git2::Repository::discover(dir).ok()?;
        if canonical(r.commondir()) != self.common {
            return None;
        }
        let workdir = canonical(r.workdir()?);
        Some((workdir != self.workdir).then_some(workdir))
    }
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trust_question_counts_as_asking() {
        let trust = " Quick safety check: Is this a project you created or one you trust?
 ❯ No, exit
   Yes, I trust this folder
 Enter to confirm · Esc to cancel";
        assert!(asks(trust));
        assert!(!asks("❯ Try \"create a util logging.py that...\""));
    }

    use kopling_test_support::git;

    #[test]
    fn the_opener_is_the_innermost_pane() {
        let env = |block: Option<&str>| {
            let block = block.map(str::to_string);
            Opener::from_env(move |name| (name == "REX_BLOCK").then(|| block.clone()).flatten())
        };
        let both = Opener::from_env(|name| match name {
            "REX_BLOCK" => Some("block:01a2".into()),
            "TMUX_PANE" => Some("%3".into()),
            _ => None,
        });
        assert_eq!(
            both,
            Some(Opener {
                host: Host::Tmux,
                pane: "%3".into()
            })
        );
        let kitty = Opener::from_env(|name| match name {
            "KITTY_WINDOW_ID" => Some("7".into()),
            "KITTY_LISTEN_ON" => Some("unix:/tmp/kitty-12".into()),
            _ => None,
        });
        assert_eq!(kitty.unwrap().pane, "unix:/tmp/kitty-12:7");
        let wezterm = Opener::from_env(|name| (name == "WEZTERM_PANE").then(|| "3".into()));
        assert_eq!(
            wezterm,
            Some(Opener {
                host: Host::Wezterm,
                pane: "3".into()
            })
        );
        assert_eq!(
            env(Some("block:01a2")),
            Some(Opener {
                host: Host::Rex,
                pane: "block:01a2".into()
            })
        );
        assert_eq!(env(Some("  ")), None);
        assert_eq!(env(None), None);
    }

    #[test]
    fn only_idle_done_and_untold_are_free() {
        assert!(State::Idle.free());
        assert!(State::Done.free());
        assert!(State::Untold.free());
        for busy in [State::Working, State::Blocked, State::Error, State::Unknown] {
            assert!(!busy.free());
        }
    }

    #[test]
    fn a_folder_is_in_the_repo_its_worktree_or_neither() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("app");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "one"]);
        let other = dir.path().join("app-review");
        git(&repo, &["worktree", "add", "-q", other.to_str().unwrap()]);
        let elsewhere = dir.path().join("lib");
        std::fs::create_dir_all(&elsewhere).unwrap();
        git(&elsewhere, &["init", "-q"]);

        let home = RepoHome::of(&repo).unwrap();
        assert_eq!(home.place(&repo), Some(None));
        assert_eq!(home.place(&repo.join("src")), Some(None));
        assert_eq!(home.place(&other), Some(Some(canonical(&other))));
        assert_eq!(home.place(&elsewhere), None);
        assert_eq!(home.place(dir.path()), None);
    }

    #[test]
    fn a_title_names_the_session_unless_its_only_the_agent() {
        let t = |raw| title(raw, Kind::ClaudeCode);
        assert_eq!(
            t("✳ Kopling message delivery test").as_deref(),
            Some("Kopling message delivery test")
        );
        assert_eq!(
            t("herdr-code-review wiring").as_deref(),
            Some("herdr-code-review wiring")
        );
        assert_eq!(t("✳ Claude Code"), None);
        assert_eq!(t("claude"), None);
        assert_eq!(t("  "), None);
    }

    #[test]
    fn the_command_to_run_yourself() {
        assert_eq!(
            Hosts::command(
                Path::new("/r/my app"),
                Kind::ClaudeCode,
                Some("abc"),
                &Commands::default()
            ),
            "cd '/r/my app' && claude --resume abc"
        );
        assert_eq!(
            Hosts::command(Path::new("/r"), Kind::Pi, None, &Commands::default()),
            "cd /r && pi"
        );
        let acme = Commands::default().with(Kind::ClaudeCode, "acme-claude");
        assert_eq!(
            Hosts::command(Path::new("/r"), Kind::ClaudeCode, Some("abc"), &acme),
            "cd /r && acme-claude --resume abc"
        );
    }
}
