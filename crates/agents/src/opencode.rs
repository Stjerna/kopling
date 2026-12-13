//! What opencode said, from its own commands.
//!
//! opencode keeps its sessions in a SQLite database whose tables change
//! between versions, so kopling doesn't read it. `opencode export <id>`
//! prints a session as JSON instead, and `opencode session list` lists the
//! sessions of the folder it runs in. An export is saved to a file, so it
//! reads like the other agents' transcripts.
//!
//! Built from opencode's source (v1.19.6), not tried on a real session.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::answer::Said;
use crate::run;

/// How long one opencode command may take: it starts a whole runtime.
const LIMIT: Duration = Duration::from_secs(15);
/// How many of the newest sessions in a folder are searched for a prompt.
const SEARCHED: usize = 5;
/// How old a saved export may be before it's made again. Each export
/// starts opencode, so not on every look.
const FRESH: Duration = Duration::from_secs(3);

/// The folder exports are saved in.
fn dir() -> PathBuf {
    std::env::temp_dir().join("kopling-opencode")
}

/// Whether `id` can be a file name.
fn plain(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Exports session `id` to its file, and returns the file.
pub(crate) fn export(id: &str) -> Option<PathBuf> {
    if !plain(id) {
        return None;
    }
    let opencode = run::which("opencode")?;
    let out = run::run(&opencode, &["export", id], None, LIMIT).ok()?;
    // Only JSON: anything else is an error it printed.
    if !out.ok || serde_json::from_str::<Value>(&out.stdout).is_err() {
        kopling_log::debug!("opencode export {id} failed: {}", out.stderr.trim());
        return None;
    }
    let dir = dir();
    fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{id}.json"));
    fs::write(&path, out.stdout).ok()?;
    Some(path)
}

/// Exports the session at `path` again, unless it was just exported.
pub(crate) fn refresh(path: &Path) {
    let fresh = fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < FRESH));
    if fresh {
        return;
    }
    if let Some(id) = path.file_stem().and_then(|s| s.to_str()) {
        export(id);
    }
}

/// The export of the newest session in `cwd` that `prompt` shows in.
pub(crate) fn find(cwd: &Path, prompt: &str) -> Option<PathBuf> {
    let opencode = run::which("opencode")?;
    let max = SEARCHED.to_string();
    let out = run::run_in(
        &opencode,
        &["session", "list", "--format", "json", "--max-count", &max],
        Some(cwd),
        None,
        LIMIT,
    )
    .ok()?;
    if !out.ok {
        return None;
    }
    sessions(&out.stdout, cwd)
        .iter()
        .filter_map(|id| export(id))
        .find(|p| crate::answer::arrived(crate::Kind::Opencode, p, prompt))
}

/// The sessions `opencode session list --format json` printed, newest
/// first, without those that say they're in another folder.
fn sessions(json: &str, cwd: &Path) -> Vec<String> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut list: Vec<&Value> = list
        .iter()
        .filter(|s| s["directory"].as_str().is_none_or(|d| Path::new(d) == cwd))
        .collect();
    list.sort_by_key(|s| std::cmp::Reverse(s["updated"].as_i64().unwrap_or(0)));
    list.iter()
        .filter_map(|s| s["id"].as_str().map(str::to_string))
        .collect()
}

/// What's said in an export: `{"messages": [{"info": {"role": …},
/// "parts": [{"type": "text", "text": …}]}]}`. Text opencode adds itself
/// (`synthetic`) or leaves out (`ignored`) isn't said.
pub(crate) fn said(text: &str) -> Vec<Said> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(messages) = v["messages"].as_array() else {
        return Vec::new();
    };
    messages
        .iter()
        .filter_map(|m| {
            let parts: Vec<&str> = m["parts"]
                .as_array()?
                .iter()
                .filter(|p| p["type"].as_str() == Some("text"))
                .filter(|p| p["synthetic"].as_bool() != Some(true))
                .filter(|p| p["ignored"].as_bool() != Some(true))
                .filter_map(|p| p["text"].as_str())
                .collect();
            if parts.is_empty() {
                return None;
            }
            let text = parts.join("\n\n");
            match m["info"]["role"].as_str()? {
                "user" => Some(Said::Prompt(text)),
                "assistant" => Some(Said::Agent(text)),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::answer::answer;

    #[test]
    fn an_exports_last_text_after_the_prompt_is_the_answer() {
        let export = r#"{
          "info": {"id": "ses_1", "directory": "/home/me/app"},
          "messages": [
            {"info": {"role": "user"}, "parts": [
              {"type": "text", "text": "the comment"},
              {"type": "text", "text": "file contents", "synthetic": true}
            ]},
            {"info": {"role": "assistant"}, "parts": [
              {"type": "reasoning", "text": "hm"},
              {"type": "tool", "tool": "edit"}
            ]},
            {"info": {"role": "assistant"}, "parts": [
              {"type": "step-start"},
              {"type": "text", "text": "Fixed it."}
            ]}
          ]
        }"#;
        let said = said(export);
        assert_eq!(said[0], Said::Prompt("the comment".into()));
        assert_eq!(answer(&said, "the comment").as_deref(), Some("Fixed it."));
    }

    #[test]
    fn sessions_in_another_folder_are_left_out() {
        let list = r#"[
          {"id": "ses_old", "updated": 1, "directory": "/home/me/app"},
          {"id": "ses_other", "updated": 3, "directory": "/home/me/other"},
          {"id": "ses_new", "updated": 2, "directory": "/home/me/app"}
        ]"#;
        assert_eq!(
            sessions(list, Path::new("/home/me/app")),
            ["ses_new", "ses_old"]
        );
        assert!(sessions("not json", Path::new("/")).is_empty());
    }

    #[test]
    fn only_plain_ids_become_files() {
        assert!(plain("ses_2b1f9c-A"));
        assert!(!plain("../x"));
        assert!(!plain(""));
    }
}
