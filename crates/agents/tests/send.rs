//! Sending a prompt, through fake `rex` and `herdr` commands that answer
//! as the real ones did, and write down what they were asked to type.

#![allow(clippy::unwrap_used)] // Tests may unwrap.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use kopling_agents::{Host, Hosts, Kind};

struct Fake {
    dir: tempfile::TempDir,
}

impl Fake {
    fn new() -> Fake {
        Fake {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// What the agent reports it's doing, for the next call.
    fn state(&self, state: &str) {
        fs::write(self.path("state"), state).unwrap();
    }

    /// What the fake was asked to type, in order.
    fn typed(&self) -> String {
        fs::read_to_string(self.path("typed")).unwrap_or_default()
    }

    fn script(&self, name: &str, body: &str) -> PathBuf {
        let file = self.path(name);
        let dir = self.dir.path().display();
        fs::write(&file, format!("#!/bin/sh\ndir='{dir}'\n{body}")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        ready_to_run(&file);
        file
    }

    /// A `rex` with one pane, `block:1`, running Claude Code as process
    /// 7, whose session is `s1`.
    fn rex(&self) -> Hosts {
        let rex = self.script(
            "rex",
            r#"shift # --autostart=false
case "$*" in
  "block call -b block:1 process")
    echo '{"foreground":{"pid":7,"argv0":"claude","cwd":"/r"}}' ;;
  "block call -b block:1 program_status")
    echo "{\"records\":[{\"state\":\"$(cat "$dir/state")\",\"app\":\"claude-code\"}]}" ;;
  "block call -b block:1 write -")
    cat >> "$dir/typed" ;;
  "send-key -b block:1 enter")
    printf '<ENTER>' >> "$dir/typed" ;;
  *) echo "unknown: $*" >&2; exit 1 ;;
esac
"#,
        );
        let sessions = self.path("home/.claude/sessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(sessions.join("7.json"), r#"{"sessionId":"s1"}"#).unwrap();
        Hosts {
            rex: Some(rex),
            herdr: None,
            home: self.path("home"),
            ..Default::default()
        }
    }

    /// A `herdr` with one agent, Claude Code in `w1:p1`, session `s1`.
    fn herdr(&self) -> Hosts {
        let herdr = self.script(
            "herdr",
            r#"case "$1 $2" in
  "agent list")
    echo "{\"result\":{\"agents\":[{\"agent\":\"claude\",\"agent_status\":\"$(cat "$dir/state")\",\"pane_id\":\"w1:p1\",\"cwd\":\"$(cat "$dir/cwd")\",\"agent_session\":{\"kind\":\"id\",\"value\":\"s1\"}}]}}" ;;
  "agent prompt")
    printf '%s|%s' "$3" "$4" >> "$dir/typed"
    echo '{"result":{"type":"agent_prompted"}}' ;;
  *) echo '{"error":{"code":"x","message":"unknown"}}' >&2; exit 1 ;;
esac
"#,
        );
        fs::write(self.path("cwd"), "/r").unwrap();
        Hosts {
            rex: None,
            herdr: Some(herdr),
            home: self.path("home"),
            ..Default::default()
        }
    }
}

/// Waits until `script` runs. Right after it's written, Linux may refuse
/// to run it, as "Text file busy": a process another test started at
/// that moment holds it open for writing, for a moment. kopling would
/// then take the fake for a gone agent. The probe's argument matches
/// nothing, so the fake writes nothing down.
fn ready_to_run(script: &std::path::Path) {
    for _ in 0..100 {
        match std::process::Command::new(script).arg("--probe").output() {
            Err(e) if e.raw_os_error() == Some(26) => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            _ => return,
        }
    }
}

const PROMPT: &str = "Review comment from kopling.\nSecond line.";

fn send(hosts: &Hosts, host: Host, pane: &str, session: Option<&str>) -> anyhow::Result<()> {
    hosts
        .send(host, pane, Kind::ClaudeCode, session, PROMPT)
        .map(drop)
}

#[test]
fn rex_gets_a_paste_then_enter() {
    let f = Fake::new();
    let hosts = f.rex();
    f.state("idle");
    send(&hosts, Host::Rex, "block:1", Some("s1")).unwrap();
    let typed = f.typed();
    let data: serde_json::Value = serde_json::from_str(typed.trim_end_matches("<ENTER>")).unwrap();
    // The paste markers keep its lines in one prompt; Enter comes after.
    assert_eq!(data["data"], format!("\x1b[200~{PROMPT}\x1b[201~"));
    assert!(typed.ends_with("<ENTER>"));
}

#[test]
fn nothing_goes_to_a_busy_or_waiting_agent() {
    let f = Fake::new();
    let hosts = f.rex();
    for state in ["working", "blocked", "error", "something-new"] {
        f.state(state);
        let e = send(&hosts, Host::Rex, "block:1", Some("s1")).unwrap_err();
        assert!(e.to_string().starts_with("Claude Code is"), "{state}: {e}");
    }
    assert_eq!(f.typed(), "");
    // Done with its turn, it waits at its prompt: free.
    f.state("done");
    send(&hosts, Host::Rex, "block:1", Some("s1")).unwrap();
}

#[test]
fn nothing_goes_to_another_session_or_a_gone_pane() {
    let f = Fake::new();
    let hosts = f.rex();
    f.state("idle");
    let other = send(&hosts, Host::Rex, "block:1", Some("s2")).unwrap_err();
    assert_eq!(other.to_string(), "Another session runs in that pane now.");
    let gone = send(&hosts, Host::Rex, "block:9", None).unwrap_err();
    assert_eq!(gone.to_string(), "The agent isn't running any more.");
    let kind = hosts
        .send(Host::Rex, "block:1", Kind::Codex, None, PROMPT)
        .unwrap_err();
    assert_eq!(
        kind.to_string(),
        "Claude Code runs in that pane now, not Codex."
    );
    assert_eq!(f.typed(), "");
}

#[test]
fn herdr_types_it_itself() {
    let f = Fake::new();
    let hosts = f.herdr();
    f.state("working");
    assert!(send(&hosts, Host::Herdr, "w1:p1", Some("s1")).is_err());
    assert_eq!(f.typed(), "");
    f.state("idle");
    send(&hosts, Host::Herdr, "w1:p1", Some("s1")).unwrap();
    assert_eq!(f.typed(), format!("w1:p1|{PROMPT}"));
}

#[test]
fn the_list_says_which_agents_are_elsewhere() {
    let f = Fake::new();
    let hosts = f.herdr();
    f.state("idle");
    let repo = tempfile::tempdir().unwrap();
    kopling_test_support::git(repo.path(), &["init", "-q"]);
    fs::create_dir(repo.path().join("src")).unwrap();
    // In a folder of the repo: it's listed.
    fs::write(f.path("cwd"), repo.path().join("src").to_str().unwrap()).unwrap();
    let (agents, errors) = hosts.list(repo.path());
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(agents.len(), 1);
    assert_eq!(
        (agents[0].pane.as_str(), agents[0].session.as_deref()),
        ("w1:p1", Some("s1"))
    );
    assert_eq!(agents[0].worktree, None);
    assert_eq!(agents[0].elsewhere, None);
    // Somewhere else: it's listed too, with its folder.
    let other = tempfile::tempdir().unwrap();
    fs::write(f.path("cwd"), other.path().to_str().unwrap()).unwrap();
    let (agents, _) = hosts.list(repo.path());
    assert_eq!(agents.len(), 1);
    assert_eq!(
        agents[0].elsewhere,
        Some(other.path().canonicalize().unwrap())
    );
}

#[test]
fn a_terminal_that_is_off_is_not_one_that_failed() {
    let f = Fake::new();
    let repo = tempfile::tempdir().unwrap();
    let off = |body: &str| {
        let hosts = Hosts {
            tmux: Some(f.script("tmux", body)),
            home: f.path("home"),
            ..Default::default()
        };
        let (agents, down) = hosts.list(repo.path());
        assert!(agents.is_empty());
        assert_eq!(down.len(), 1, "{down:?}");
        assert_eq!(down[0].host, Host::Tmux);
        down[0].off
    };
    assert!(off(
        "echo 'no server running on /tmp/tmux-1/default' >&2; exit 1\n"
    ));
    // It never answers: it may have agents.
    assert!(!off("exec sleep 60\n"));
}

/// A tmux server of its own, with `claude` in a pane: a script that
/// writes down each line it reads. Stopped when dropped.
struct RealTmux {
    tmux: PathBuf,
    socket: String,
}

impl Drop for RealTmux {
    fn drop(&mut self) {
        let _ = std::process::Command::new("tmux")
            .args(["-L", &self.socket, "kill-server"])
            .output();
    }
}

#[test]
fn tmux_pastes_then_presses_enter_whatever_the_agent_does() {
    if std::process::Command::new("tmux")
        .arg("-V")
        .output()
        .is_err()
    {
        eprintln!("no tmux here: skipped");
        return;
    }
    let f = Fake::new();
    let socket = format!("kopling-test-{}", std::process::id());
    let real = RealTmux {
        tmux: f.script("tmux", &format!("exec tmux -L {socket} \"$@\"\n")),
        socket,
    };
    let claude = f.script(
        "claude",
        "while IFS= read -r line; do printf '%s\\n' \"$line\" >> \"$dir/typed\"; done\n",
    );
    let started = std::process::Command::new(&real.tmux)
        .args(["new-session", "-d", "-x", "80", "-y", "20", "-c"])
        .arg(f.dir.path())
        // tmux runs this through $SHELL. `exec`, as the app does: else
        // fish stays the pane's program, and claude never shows there.
        .arg(format!("exec {}", claude.display()))
        .status()
        .unwrap();
    assert!(started.success());
    let hosts = Hosts {
        tmux: Some(real.tmux.clone()),
        home: f.path("home"),
        ..Default::default()
    };
    let agent = (0..50)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            hosts.get(Host::Tmux, "%0")
        })
        .expect("tmux shows claude in %0");
    assert_eq!(agent.kind, Kind::ClaudeCode);
    assert_eq!(agent.state, kopling_agents::State::Untold);
    send(&hosts, Host::Tmux, "%0", None).unwrap();
    let typed = (0..50)
        .map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            f.typed()
        })
        .find(|t| t.lines().count() == 2)
        .unwrap_or_else(|| f.typed());
    assert_eq!(typed, format!("{PROMPT}\n"));
}
