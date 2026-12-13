//! The agents kopling knows, as `kopling agent setup` does: how to tell
//! one in a pane, find its session, resume it, and read what it said.
//!
//! Claude Code is tested. Codex, opencode and pi are built from what
//! their docs and files say: a part they miss works without it.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ClaudeCode,
    Codex,
    Opencode,
    Pi,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::ClaudeCode, Kind::Codex, Kind::Opencode, Kind::Pi];

    /// Its name, as people say it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::ClaudeCode => "Claude Code",
            Kind::Codex => "Codex",
            Kind::Opencode => "opencode",
            Kind::Pi => "pi",
        }
    }

    /// Its command.
    pub fn command(self) -> &'static str {
        match self {
            Kind::ClaudeCode => "claude",
            Kind::Codex => "codex",
            Kind::Opencode => "opencode",
            Kind::Pi => "pi",
        }
    }

    /// Herdr's name for it, in `agent list` and `agent start --kind`.
    pub fn herdr(self) -> &'static str {
        self.command()
    }

    /// The kind a name stands for: a command, Herdr's name, or the `app`
    /// a program reports in Rex, like `claude-code`.
    pub fn from_name(name: &str) -> Option<Kind> {
        let name = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
        match name.as_str() {
            "claude" | "claude-code" | "claude_code" => Some(Kind::ClaudeCode),
            "codex" => Some(Kind::Codex),
            "opencode" => Some(Kind::Opencode),
            "pi" => Some(Kind::Pi),
            _ => None,
        }
    }

    /// The arguments that open session `id` again.
    pub fn resume(self, id: &str) -> Option<Vec<String>> {
        let args = |a: &[&str]| Some(a.iter().map(|s| s.to_string()).collect());
        match self {
            Kind::ClaudeCode => args(&["--resume", id]),
            Kind::Codex => args(&["resume", id]),
            Kind::Opencode => args(&["--session", id]),
            Kind::Pi => None,
        }
    }

    /// The session the agent with process `pid` runs, from its own files.
    /// Only Claude Code keeps one per process.
    pub fn session_of(self, pid: u32, home: &Path) -> Option<String> {
        match self {
            Kind::ClaudeCode => {
                let file = claude_dir(home)
                    .join("sessions")
                    .join(format!("{pid}.json"));
                let json: serde_json::Value =
                    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
                json["sessionId"].as_str().map(str::to_string)
            }
            _ => None,
        }
    }

    /// The file session `id` writes what's said to. For opencode, an
    /// export of it.
    pub fn transcript(self, id: &str, home: &Path) -> Option<PathBuf> {
        if id.is_empty() || id.contains('/') {
            return None;
        }
        match self {
            Kind::ClaudeCode => {
                let name = format!("{id}.jsonl");
                fs::read_dir(claude_dir(home).join("projects"))
                    .ok()?
                    .flatten()
                    .map(|dir| dir.path().join(&name))
                    .find(|p| p.is_file())
            }
            Kind::Codex => {
                let root = env_dir("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
                find_file(
                    &root.join("sessions"),
                    &|name| name.starts_with("rollout-") && name.ends_with(&format!("{id}.jsonl")),
                    4,
                )
            }
            Kind::Pi => {
                let root = env_dir("PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".pi/agent"));
                find_file(
                    &root.join("sessions"),
                    &|name| name.ends_with(&format!("_{id}.jsonl")),
                    2,
                )
            }
            // opencode keeps its sessions in a database: its export.
            Kind::Opencode => crate::opencode::export(id),
        }
    }
}

/// How many of the newest sessions are searched for a prompt.
const SEARCHED: usize = 10;
/// How many of Codex's newest day folders hold the sessions searched: a
/// session stays in the folder of the day it started.
const CODEX_DAYS: usize = 14;

impl Kind {
    /// The transcript `prompt` shows in, for an agent whose session isn't
    /// known: the newest of its sessions in `cwd` that has it. Rex can't
    /// tell which session a pi or Codex in a pane runs.
    ///
    /// pi keeps its sessions in a folder for each working folder. Codex
    /// keeps them by day, each with its working folder on its first line.
    /// opencode lists the sessions of a folder itself.
    /// Claude Code keeps them in a folder for each working folder too.
    pub fn transcript_with(self, cwd: &Path, home: &Path, prompt: &str) -> Option<PathBuf> {
        let files = match self {
            Kind::Pi => {
                let root = env_dir("PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".pi/agent"));
                jsonl_in(&root.join("sessions").join(pi_folder(cwd)))
            }
            Kind::Codex => {
                let root = env_dir("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
                newest_folders(&root.join("sessions"), 3, CODEX_DAYS)
                    .iter()
                    .flat_map(|d| jsonl_in(d))
                    .filter(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("rollout-"))
                    })
                    .collect()
            }
            // Found by its process, unless a wrapper of yours started it.
            Kind::ClaudeCode => {
                jsonl_in(&claude_dir(home).join("projects").join(claude_folder(cwd)))
            }
            Kind::Opencode => return crate::opencode::find(cwd, prompt),
        };
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = files
            .into_iter()
            .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.0));
        files
            .into_iter()
            .map(|(_, p)| p)
            .filter(|p| self != Kind::Codex || codex_cwd(p).is_none_or(|c| c == cwd))
            .take(SEARCHED)
            .find(|p| crate::answer::arrived(self, p, prompt))
    }
}

/// The `.jsonl` files in `dir`.
fn jsonl_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "jsonl"))
        .collect()
}

/// The `max` newest folders `depth` folders down from `dir`, by name:
/// `2026/11/30` comes before `2026/11/29`.
fn newest_folders(dir: &Path, depth: usize, max: usize) -> Vec<PathBuf> {
    if depth == 0 {
        return vec![dir.to_path_buf()];
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let mut found = Vec::new();
    for d in dirs.into_iter().rev() {
        if found.len() >= max {
            break;
        }
        found.extend(newest_folders(&d, depth - 1, max - found.len()));
    }
    found
}

/// The working folder a Codex session says it ran in, on its first
/// line: `{"type":"session_meta","payload":{"cwd":…}}`.
fn codex_cwd(path: &Path) -> Option<PathBuf> {
    use std::io::BufRead;
    let mut first = String::new();
    std::io::BufReader::new(fs::File::open(path).ok()?)
        .read_line(&mut first)
        .ok()?;
    let v: serde_json::Value = serde_json::from_str(&first).ok()?;
    if v["type"].as_str()? != "session_meta" {
        return None;
    }
    v["payload"]["cwd"].as_str().map(PathBuf::from)
}

/// Claude Code's folder for the sessions in `cwd`: `/home/me/.app` is
/// `-home-me--app`.
fn claude_folder(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// pi's folder for the sessions in `cwd`: `/home/me/app` is
/// `--home-me-app--`.
fn pi_folder(cwd: &Path) -> String {
    let cwd = cwd.to_string_lossy();
    let cwd = cwd.strip_prefix(['/', '\\']).unwrap_or(&cwd);
    format!("--{}--", cwd.replace(['/', '\\', ':'], "-"))
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Claude Code's folder: `CLAUDE_CONFIG_DIR`, or `~/.claude`.
fn claude_dir(home: &Path) -> PathBuf {
    env_dir("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"))
}

/// The first file under `dir`, at most `depth` folders down, whose name
/// `fits`.
fn find_file(dir: &Path, fits: &dyn Fn(&str) -> bool, depth: usize) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        } else if path.file_name().and_then(|n| n.to_str()).is_some_and(fits) {
            return Some(path);
        }
    }
    if depth == 0 {
        return None;
    }
    // The newest folders first: sessions are kept by date.
    dirs.sort();
    dirs.into_iter()
        .rev()
        .find_map(|d| find_file(&d, fits, depth - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stand_for_their_kind() {
        assert_eq!(Kind::from_name("claude-code"), Some(Kind::ClaudeCode));
        assert_eq!(
            Kind::from_name("/Users/me/.local/bin/claude"),
            Some(Kind::ClaudeCode)
        );
        assert_eq!(Kind::from_name("codex"), Some(Kind::Codex));
        assert_eq!(Kind::from_name("Pi"), Some(Kind::Pi));
        assert_eq!(Kind::from_name("zsh"), None);
        assert_eq!(Kind::from_name("2.1.332"), None);
    }

    #[test]
    fn claude_codes_session_comes_from_its_process() {
        let home = tempfile::tempdir().unwrap();
        let sessions = home.path().join(".claude/sessions");
        fs::create_dir_all(&sessions).unwrap();
        fs::write(
            sessions.join("21713.json"),
            r#"{"pid":21713,"sessionId":"bd48c537"}"#,
        )
        .unwrap();
        assert_eq!(
            Kind::ClaudeCode.session_of(21713, home.path()).as_deref(),
            Some("bd48c537")
        );
        assert_eq!(Kind::ClaudeCode.session_of(1, home.path()), None);
        assert_eq!(Kind::Codex.session_of(21713, home.path()), None);
    }

    #[test]
    fn a_transcript_is_found_by_its_session() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join(".claude/projects/-Users-me-app");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("abc.jsonl"), "").unwrap();
        assert_eq!(
            Kind::ClaudeCode.transcript("abc", home.path()),
            Some(project.join("abc.jsonl"))
        );
        assert_eq!(Kind::ClaudeCode.transcript("nope", home.path()), None);
        assert_eq!(Kind::ClaudeCode.transcript("../x", home.path()), None);

        let day = home.path().join(".codex/sessions/2026/11/29");
        fs::create_dir_all(&day).unwrap();
        fs::write(day.join("rollout-2026-11-29T08-00-00-abc.jsonl"), "").unwrap();
        assert!(Kind::Codex.transcript("abc", home.path()).is_some());
    }

    #[test]
    fn pis_transcript_is_the_one_in_its_folder_with_the_prompt() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".pi/agent/sessions/--home-me-app--");
        fs::create_dir_all(&dir).unwrap();
        let line = |text: &str| {
            format!(
                r#"{{"type":"message","message":{{"role":"user","content":[{{"type":"text","text":"{text}"}}]}}}}"#
            )
        };
        let has = dir.join("2026-11-30T08-00-00-000Z_a.jsonl");
        fs::write(&has, line("the comment")).unwrap();
        // A newer session in the same folder that wasn't sent it.
        fs::write(dir.join("2026-11-30T09-00-00-000Z_b.jsonl"), line("else")).unwrap();
        let cwd = Path::new("/home/me/app");
        assert_eq!(
            Kind::Pi.transcript_with(cwd, home.path(), "the comment"),
            Some(has)
        );
        assert_eq!(
            Kind::Pi.transcript_with(cwd, home.path(), "never sent"),
            None
        );
    }

    #[test]
    fn codexs_transcript_is_the_one_in_its_folder_with_the_prompt() {
        let home = tempfile::tempdir().unwrap();
        let sessions = home.path().join(".codex/sessions");
        let meta = |cwd: &str| {
            format!(r#"{{"type":"session_meta","payload":{{"id":"x","cwd":"{cwd}"}}}}"#)
        };
        let prompt = |text: &str| {
            format!(
                r#"{{"type":"event_msg","payload":{{"type":"user_message","message":"{text}"}}}}"#
            )
        };
        let write = |day: &str, name: &str, lines: &[String]| {
            let dir = sessions.join(day);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name);
            fs::write(&path, lines.join("\n")).unwrap();
            path
        };
        // Started days ago, and still the one it runs.
        let has = write(
            "2026/11/27",
            "rollout-2026-11-27T08-00-00-a.jsonl",
            &[meta("/home/me/app"), prompt("the comment")],
        );
        // The same prompt in another repo's session.
        write(
            "2026/11/30",
            "rollout-2026-11-30T08-00-00-b.jsonl",
            &[meta("/home/me/other"), prompt("the comment")],
        );
        write(
            "2026/11/30",
            "rollout-2026-11-30T09-00-00-c.jsonl",
            &[meta("/home/me/app"), prompt("else")],
        );
        let cwd = Path::new("/home/me/app");
        assert_eq!(
            Kind::Codex.transcript_with(cwd, home.path(), "the comment"),
            Some(has)
        );
        assert_eq!(
            Kind::Codex.transcript_with(cwd, home.path(), "never sent"),
            None
        );
    }

    #[test]
    fn the_newest_day_folders_come_first() {
        let root = tempfile::tempdir().unwrap();
        for day in ["2026/10/31", "2026/11/01", "2026/11/02", "2025/12/31"] {
            fs::create_dir_all(root.path().join(day)).unwrap();
        }
        let found = newest_folders(root.path(), 3, 2);
        assert_eq!(
            found,
            [
                root.path().join("2026/11/02"),
                root.path().join("2026/11/01")
            ]
        );
    }

    #[test]
    fn claude_codes_transcript_is_found_by_its_folder_too() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-home-me--app");
        fs::create_dir_all(&dir).unwrap();
        let has = dir.join("abc.jsonl");
        fs::write(
            &has,
            r#"{"type":"user","message":{"role":"user","content":"the comment"}}"#,
        )
        .unwrap();
        let cwd = Path::new("/home/me/.app");
        assert_eq!(
            Kind::ClaudeCode.transcript_with(cwd, home.path(), "the comment"),
            Some(has)
        );
        assert_eq!(
            Kind::ClaudeCode.transcript_with(cwd, home.path(), "never sent"),
            None
        );
    }

    #[test]
    fn pis_folder_is_named_after_the_path() {
        assert_eq!(
            pi_folder(Path::new("/home/me/code/my-app")),
            "--home-me-code-my-app--"
        );
    }

    #[test]
    fn resuming_takes_each_ones_own_arguments() {
        assert_eq!(Kind::ClaudeCode.resume("a").unwrap(), ["--resume", "a"]);
        assert_eq!(Kind::Codex.resume("a").unwrap(), ["resume", "a"]);
        assert_eq!(Kind::Pi.resume("a"), None);
    }
}
