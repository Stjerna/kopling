//! The program in the foreground of a terminal, from `ps`, for the
//! terminals that only say which tty a pane has: tmux and WezTerm. And
//! which agent a program is.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, bail};

use crate::commands::Commands;
use crate::kind::Kind;
use crate::run::run;
use crate::{Cx, Found, State};

/// A program a pane runs in front.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Program {
    pub pid: u32,
    /// Its command and arguments, as `ps` shows them.
    pub args: String,
}

/// The foreground program of every tty, by its tty as `ps` names it,
/// like `pts/3` or `s003`.
pub(crate) fn every_tty() -> Result<HashMap<String, Program>> {
    let out = run(
        Path::new("ps"),
        // -ww: whole lines. Else ps cuts them to the terminal's width, or
        // to COLUMNS, and an agent's name can be past that.
        &["-A", "-ww", "-o", "pid=,pgid=,tpgid=,tty=,args="],
        None,
        Duration::from_secs(2),
    )?;
    if !out.ok {
        bail!("ps: {}", out.stderr.trim());
    }
    Ok(parse(&out.stdout))
}

/// Each tty's foreground program: the leader of its foreground group.
pub(crate) fn parse(ps: &str) -> HashMap<String, Program> {
    let mut found: HashMap<String, Program> = HashMap::new();
    for line in ps.lines() {
        let mut words = line.split_whitespace();
        let (Some(pid), Some(pgid), Some(tpgid), Some(tty)) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            continue;
        };
        let (Ok(pid), Ok(pgid), Ok(tpgid)) = (
            pid.parse::<u32>(),
            pgid.parse::<i64>(),
            tpgid.parse::<i64>(),
        ) else {
            continue;
        };
        if tty.starts_with('?') || pgid != tpgid {
            continue;
        }
        let args = words.collect::<Vec<_>>().join(" ");
        let leads = i64::from(pid) == pgid;
        let tty = short_tty(tty).to_string();
        // The group's leader, else its first, when the leader is gone.
        match found.get(&tty) {
            Some(had) if !leads && had.pid < pid => {}
            Some(had) if i64::from(had.pid) == tpgid => {}
            _ => {
                found.insert(tty, Program { pid, args });
            }
        }
    }
    found
}

/// A tty as `ps` names it: `/dev/pts/3` is `pts/3`, `/dev/ttys003` is
/// `s003` on macOS.
pub(crate) fn short_tty(tty: &str) -> &str {
    let t = tty.trim_start_matches("/dev/");
    t.strip_prefix("tty").filter(|s| !s.is_empty()).unwrap_or(t)
}

/// The names a program goes by: its command, and the script a runtime
/// like node runs.
fn names(args: &str) -> Vec<&str> {
    let mut words = args.split_whitespace();
    let Some(first) = words.next() else {
        return Vec::new();
    };
    let file = first.rsplit('/').next().unwrap_or(first);
    let runtime = matches!(
        file,
        "node" | "bun" | "deno" | "python" | "python3" | "sh" | "bash"
    );
    match words.find(|w| !w.starts_with('-')) {
        Some(script) if runtime => vec![first, script],
        _ => vec![first],
    }
}

/// The agent a program is, by its command and arguments.
pub(crate) fn kind_of(args: &str, commands: &Commands) -> Option<Kind> {
    names(args).into_iter().find_map(|n| commands.kind_of(n))
}

/// The agent `program` is, in `pane`, in folder `cwd`. Its terminal
/// can't say whether it's busy.
pub(crate) fn agent(
    pane: String,
    program: &Program,
    cwd: PathBuf,
    title: &str,
    cx: &Cx,
) -> Option<Found> {
    let kind = kind_of(&program.args, cx.commands)?;
    Some(Found {
        pane,
        kind,
        cwd,
        state: State::Untold,
        session: kind.session_of(program.pid, cx.home),
        title: crate::title(title, kind),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PS: &str = "    1     1    -1 ?        /sbin/init
  100   100   200 pts/3    -zsh
  200   200   200 pts/3    claude --resume abc
  201   200   200 pts/3    /usr/bin/rg foo
  300   300   300 pts/4    -zsh
  400   400   410 pts/5    -zsh
  411   410   410 pts/5    node /home/me/.local/bin/pi
";

    #[test]
    fn each_ttys_foreground_is_its_groups_leader() {
        let found = parse(PS);
        assert_eq!(found["pts/3"].pid, 200);
        assert_eq!(found["pts/3"].args, "claude --resume abc");
        assert_eq!(found["pts/4"].args, "-zsh");
        // The leader is gone: the group's first.
        assert_eq!(found["pts/5"].pid, 411);
        assert!(!found.contains_key("?"));
    }

    #[test]
    fn ttys_are_named_as_ps_names_them() {
        assert_eq!(short_tty("/dev/pts/3"), "pts/3");
        assert_eq!(short_tty("/dev/ttys003"), "s003");
        assert_eq!(short_tty("s003"), "s003");
    }

    #[test]
    fn a_program_is_its_agent_by_command_or_script() {
        let home = tempfile::tempdir().unwrap();
        let cx = Cx {
            home: home.path(),
            commands: &Commands::default(),
        };
        let kind = |args: &str| {
            let p = Program {
                pid: 1,
                args: args.into(),
            };
            agent("%1".into(), &p, "/r".into(), "", &cx).map(|f| f.kind)
        };
        assert_eq!(kind("claude --resume abc"), Some(Kind::ClaudeCode));
        assert_eq!(kind("node /home/me/.local/bin/pi"), Some(Kind::Pi));
        assert_eq!(kind("node --no-warnings /usr/lib/codex"), Some(Kind::Codex));
        assert_eq!(kind("-zsh"), None);
        assert_eq!(kind("vim pi"), None);
        let found = agent(
            "%1".into(),
            &Program {
                pid: 1,
                args: "claude".into(),
            },
            "/r".into(),
            "✳ Fix the login",
            &cx,
        )
        .unwrap();
        assert_eq!(found.state, State::Untold);
        assert_eq!(found.title.as_deref(), Some("Fix the login"));
    }
}
