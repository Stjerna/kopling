//! tmux: `list-panes -a` names every pane, its tty and folder; `ps` says
//! what runs in front. tmux can't say whether an agent is busy.
//!
//! Only the default server, and only when it runs: kopling never starts
//! one.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::kind::Kind;
use crate::run::run;
use crate::{Cx, Found, Terminal, fg};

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
        bail!("tmux {}: {}", args[0], out.stderr.trim());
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
        let mut all = vec!["new-window", "-d", "-P", "-F", "#{pane_id}", "-c", cwd];
        all.push(cx.commands.of(kind));
        all.extend(args.iter().map(String::as_str));
        let pane = call(self.0, &all, None)?.trim().to_string();
        if !pane.starts_with('%') {
            bail!("tmux new-window said {pane:?}, not a pane");
        }
        Ok(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
