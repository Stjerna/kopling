//! Your own command for an agent: a wrapper like `acme-claude` that starts
//! Claude Code, passes its arguments through, and keeps its files where
//! they always are. Set in Settings › Agents, kept in settings.json as
//! `"agent_commands": {"claude_code": "acme-claude"}`.
//!
//! The usual command still counts: with `acme-claude` set, a `claude` in
//! a pane is still Claude Code.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::kind::Kind;

/// The key in settings.json.
pub const KEY: &str = "agent_commands";

/// The commands set, by agent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Commands(HashMap<Kind, String>);

impl Commands {
    /// The ones in settings.json, read now: a change counts at once.
    /// None when there's no file, or it has a mistake.
    pub fn load() -> Commands {
        let Some(file) = kopling_dirs::config_dir().map(|d| d.join("settings.json")) else {
            return Commands::default();
        };
        std::fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(|v| Commands::from_json(&v[KEY]))
            .unwrap_or_default()
    }

    /// From `{"claude_code": "acme-claude", …}`. Ones that aren't one word
    /// are left out.
    pub fn from_json(v: &Value) -> Commands {
        let Some(each) = v.as_object() else {
            return Commands::default();
        };
        Commands(
            Kind::ALL
                .into_iter()
                .filter_map(|kind| {
                    let key = serde_json::to_value(kind).ok()?;
                    let command = each.get(key.as_str()?)?.as_str()?.trim();
                    is_command(command).then(|| (kind, command.to_string()))
                })
                .collect(),
        )
    }

    pub fn with(mut self, kind: Kind, command: &str) -> Commands {
        self.0.insert(kind, command.to_string());
        self
    }

    /// The command set for `kind`, if one is.
    pub fn set(&self, kind: Kind) -> Option<&str> {
        self.0.get(&kind).map(String::as_str)
    }

    /// The command that starts `kind`: the one set, else its own.
    pub fn of(&self, kind: Kind) -> &str {
        self.set(kind).unwrap_or(kind.command())
    }

    /// The agent a program's name stands for: a command set, or one of
    /// the usual names. A path counts by its file name.
    pub fn kind_of(&self, name: &str) -> Option<Kind> {
        let file = |s: &str| s.rsplit('/').next().unwrap_or(s).to_string();
        let name_file = file(name);
        if !name_file.is_empty() {
            let mut set: Vec<(&Kind, &String)> = self.0.iter().collect();
            // The same order each time, should two share a command.
            set.sort_by_key(|(k, _)| Kind::ALL.iter().position(|a| a == *k));
            if let Some((kind, _)) = set.into_iter().find(|(_, c)| file(c) == name_file) {
                return Some(*kind);
            }
        }
        Kind::from_name(name)
    }

    /// Whether `kind` is on this computer: the command set, or its own,
    /// is on PATH.
    pub fn installed(&self, kind: Kind) -> bool {
        self.set(kind).is_some_and(found) || found(kind.command())
    }
}

/// Whether `command` can be run: a full path to a file, or a name on PATH.
pub fn found(command: &str) -> bool {
    if command.contains('/') {
        return Path::new(command).is_file();
    }
    crate::run::which(command).is_some()
}

/// Whether `typed` is one command: no spaces, nothing else.
pub fn is_command(typed: &str) -> bool {
    !typed.is_empty() && !typed.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_command_set_stands_for_its_agent() {
        let c = Commands::default().with(Kind::ClaudeCode, "acme-claude");
        assert_eq!(c.kind_of("acme-claude"), Some(Kind::ClaudeCode));
        assert_eq!(
            c.kind_of("/opt/acme/bin/acme-claude"),
            Some(Kind::ClaudeCode)
        );
        // Its own name still counts.
        assert_eq!(c.kind_of("claude"), Some(Kind::ClaudeCode));
        assert_eq!(c.kind_of("codex"), Some(Kind::Codex));
        assert_eq!(c.kind_of("acme-codex"), None);
        assert_eq!(Commands::default().kind_of("acme-claude"), None);
    }

    #[test]
    fn it_starts_with_the_command_set() {
        let c = Commands::default().with(Kind::Codex, "/opt/acme-codex");
        assert_eq!(c.of(Kind::Codex), "/opt/acme-codex");
        assert_eq!(c.of(Kind::ClaudeCode), "claude");
    }

    #[test]
    fn settings_give_one_word_commands() {
        let c = Commands::from_json(&json!({
            "claude_code": " acme-claude ",
            "codex": "acme codex",
            "opencode": "",
            "pi": 3,
            "other": "x"
        }));
        assert_eq!(c, Commands::default().with(Kind::ClaudeCode, "acme-claude"));
        assert_eq!(Commands::from_json(&json!(null)), Commands::default());
    }

    #[test]
    fn a_full_path_is_found_without_path() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("acme-claude");
        std::fs::write(&file, "").unwrap();
        assert!(found(file.to_str().unwrap()));
        assert!(!found(dir.path().join("nope").to_str().unwrap()));
    }
}
