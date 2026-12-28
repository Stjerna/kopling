//! tmux: `list-panes -a` names every pane, its tty and folder; `ps` says
//! what runs in front. tmux can't say whether an agent is busy. It can
//! show a pane's screen, though: one that asks you something, like
//! whether to trust the folder, counts as waiting for you.
//!
//! Only the default server, and only when it runs: kopling never starts
//! one.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::kind::Kind;
use crate::run::{Refused, run};
use crate::{Cx, Found, State, Terminal, fg};

/// How long one `tmux` call may take.
const LIMIT: Duration = Duration::from_secs(2);

/// What `list-panes` prints for each pane, a tab between each.
const FORMAT: &str = "#{pane_id}\t#{pane_tty}\t#{pane_current_path}\t#{pane_title}";

/// tmux, with its `tmux` command.
pub(crate) struct Tmux<'a>(pub &'a Path);

/// A pane, as `list-panes` says.
#[derive(Debug, PartialEq)]
pub(crate) struct Pane {
    pub id: String,
    pub tty: String,
    pub cwd: PathBuf,
    pub title: String,
}

pub(crate) fn panes(text: &str) -> Vec<Pane> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\t');
            Some(Pane {
                id: parts.next()?.to_string(),
                tty: parts.next()?.to_string(),
                cwd: PathBuf::from(parts.next()?),
                title: parts.next().unwrap_or_default().to_string(),
            })
        })
        .filter(|p| p.id.starts_with('%') && !p.cwd.as_os_str().is_empty())
        .collect()
}

fn call(tmux: &Path, args: &[&str], input: Option<&str>) -> Result<String> {
    let out = run(tmux, args, input, LIMIT)?;
    if !out.ok {
        bail!(Refused(format!("tmux {}: {}", args[0], out.stderr.trim())));
    }
    Ok(out.stdout)
}

impl Terminal for Tmux<'_> {
    fn list(&self, cx: &Cx) -> Result<Vec<Found>> {
        let panes = panes(&call(self.0, &["list-panes", "-a", "-F", FORMAT], None)?);
        let programs = fg::every_tty()?;
        Ok(panes
            .into_iter()
            .filter_map(|p| {
                let program = programs.get(fg::short_tty(&p.tty))?;
                fg::agent(p.id, program, p.cwd, &p.title, cx)
            })
            .collect())
    }

    /// The agent in `pane`, waiting for you when its screen asks
    /// something: Enter would answer it.
    fn get(&self, pane: &str, cx: &Cx) -> Option<Found> {
        let mut found = self.list(cx).ok()?.into_iter().find(|f| f.pane == pane)?;
        if found.state == State::Untold
            && call(self.0, &["capture-pane", "-p", "-t", pane], None)
                .is_ok_and(|s| crate::asks(&s))
        {
            found.state = State::Blocked;
        }
        Some(found)
    }

    /// Pastes `text` with paste markers when the program asks for them,
    /// so its lines stay one prompt, then presses Enter.
    fn send(&self, pane: &str, text: &str) -> Result<()> {
        let buffer = format!("kopling-{}", std::process::id());
        call(self.0, &["load-buffer", "-b", &buffer, "-"], Some(text))?;
        call(
            self.0,
            &["paste-buffer", "-p", "-d", "-b", &buffer, "-t", pane],
            None,
        )
        .context("couldn't type into the pane")?;
        // Give the program a moment to take the paste in, before Enter.
        std::thread::sleep(Duration::from_millis(300));
        call(self.0, &["send-keys", "-t", pane, "Enter"], None).map(drop)
    }

    /// A new window in the session last used, in the background.
    fn start(&self, repo: &Path, kind: Kind, args: &[String], cx: &Cx) -> Result<String> {
        let cwd = repo.to_str().context("the repo's path isn't text")?;
        let line = command_line(cx.commands.of(kind), args);
        let all = [
            "new-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-c",
            cwd,
            &line,
        ];
        let pane = call(self.0, &all, None)?.trim().to_string();
        if !pane.starts_with('%') {
            bail!("tmux new-window said {pane:?}, not a pane");
        }
        Ok(pane)
    }
}

/// What tmux runs in the new window, through your shell. `exec`, so the
/// agent takes the shell's place: else a shell like fish stays the
/// pane's program, and the agent never shows there.
fn command_line(program: &str, args: &[String]) -> String {
    let mut words = vec!["exec".to_string(), crate::quote(program)];
    words.extend(args.iter().map(|a| crate::quote(a)));
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_takes_the_shells_place() {
        assert_eq!(command_line("claude", &[]), "exec claude");
        let args = vec!["--resume".to_string(), "a b".to_string()];
        assert_eq!(
            command_line("/opt/my tools/pi", &args),
            "exec '/opt/my tools/pi' --resume 'a b'"
        );
    }

    #[test]
    fn reads_what_list_panes_says() {
        let text = "%0\t/dev/pts/3\t/home/me/app\t✳ Fix the login\n\
                    %1\t/dev/pts/4\t/home/me\tme@box: ~\n\
                    %2\t/dev/pts/5\t\t\n\
                    garbage\n";
        let p = panes(text);
        assert_eq!(p.len(), 2);
        assert_eq!(
            p[0],
            Pane {
                id: "%0".into(),
                tty: "/dev/pts/3".into(),
                cwd: "/home/me/app".into(),
                title: "✳ Fix the login".into(),
            }
        );
        assert_eq!(p[1].id, "%1");
    }
}
