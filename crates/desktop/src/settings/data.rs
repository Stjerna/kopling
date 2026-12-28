//! The server's answers for Settings, in the app's own small types: the
//! plain settings in settings.json (`/api/settings`), the build's
//! modules (`/api/features`) and the GitHub login (`/api/github`). And what each plain setting is
//! called and says. No GPUI.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

/// One plain setting, like the port.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Plain {
    pub key: String,
    /// What the file says. `None` when it is left out, or has a mistake.
    #[serde(default)]
    pub value: Option<Value>,
    /// `None` when it depends, like the clone folder.
    #[serde(default)]
    pub default: Option<Value>,
    /// Only a new server uses it: after a restart.
    #[serde(default)]
    pub restart: bool,
}

/// `/api/settings`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Status {
    /// The settings file's path.
    #[serde(default)]
    pub file: Option<String>,
    /// What is wrong in it, one line each.
    #[serde(default)]
    pub problems: Vec<String>,
    #[serde(default)]
    pub settings: Vec<Plain>,
    /// Your shortcuts, by action. Ones left out keep their default.
    #[serde(default)]
    pub keys: BTreeMap<String, Vec<String>>,
}

/// A host `gh` is logged in to.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Account {
    pub host: String,
    pub login: String,
}

/// `/api/github`: who is logged in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct GitHubStatus {
    /// False when the `gh` command is missing.
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub accounts: Vec<Account>,
}

/// A config file the server opens in the editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConfigFile {
    Settings,
    SummaryPrompt,
    CommentPrompt,
    ReplyPrompt,
}

impl ConfigFile {
    /// Its name for `/api/settings/open`.
    pub fn id(self) -> &'static str {
        match self {
            ConfigFile::Settings => "settings",
            ConfigFile::SummaryPrompt => "summary_prompt",
            ConfigFile::CommentPrompt => "comment_prompt",
            ConfigFile::ReplyPrompt => "reply_prompt",
        }
    }
}

/// The settings each section shows.
pub const GENERAL: &[&str] = &["port", "idle_minutes", "auto_update", "repos_dir"];
/// A build without a code host doesn't list the ones about reviews.
pub const NOTIFICATIONS: &[&str] = &[
    "notifications.ready",
    "ready_opens_tab",
    "notifications.reply",
    "notifications.summary",
    "notifications.review_request",
    "notifications.reviewed",
    "notifications.review_request_minutes",
];
/// How code shows, everywhere.
pub const CODE: &[&str] = &["code_font", "code_size", "tab_width", "ignore_whitespace"];
pub const CANVAS: &[&str] = &["auto_zoom"];
pub const STANDARD: &[&str] = &["fold_lines"];
pub const LSP: &[&str] = &["lsp", "lsp_timeout"];
pub const GITHUB: &[&str] = &["clone_dir"];
/// Settings › Agents: your own command for each agent.
pub const AGENT_COMMANDS: &[&str] = &[
    "agent_commands.claude_code",
    "agent_commands.codex",
    "agent_commands.opencode",
    "agent_commands.pi",
];

/// What a setting is called, its unit, and a hint: only what the name
/// can't say. Empty when there is nothing.
pub struct About {
    pub name: &'static str,
    pub hint: &'static str,
    pub unit: Option<&'static str>,
}

pub fn about(key: &str) -> About {
    let (name, hint, unit) = match key {
        "port" => ("Port", "0 takes any free port.", None),
        "idle_minutes" => (
            "Stop when idle",
            "0 never stops the server.",
            Some("minutes"),
        ),
        "auto_update" => (
            "Update by itself",
            "Looks for a new release once a day.",
            None,
        ),
        "auto_zoom" => (
            "Zoom to the picked card",
            "Off: the view moves only when the card is out of sight.",
            None,
        ),
        "code_font" => ("Font", "It must be installed on this computer.", None),
        "code_size" => (
            "Size",
            "From 10 to 24. Cards on the canvas grow with the zoom instead.",
            Some("pixels"),
        ),
        "tab_width" => ("Tab width", "From 1 to 16.", Some("columns")),
        "ignore_whitespace" => (
            "Ignore whitespace",
            "Hides indentation changes too, which matter in languages like Python.",
            None,
        ),
        "fold_lines" => ("Fold big files over", "0 folds none.", Some("lines")),
        "lsp" => (
            "Use language servers",
            "They find more dependencies between files.",
            None,
        ),
        "lsp_timeout" => ("Wait for indexing", "", Some("seconds")),
        "notifications.ready" => ("A change is ready for review", "", None),
        "ready_opens_tab" => (
            "Open a tab when a change is ready",
            "In place of the notification.",
            None,
        ),
        "notifications.reply" => ("An agent answered", "", None),
        "notifications.summary" => (
            "A summary was saved",
            "This can come often while an agent works.",
            None,
        ),
        "notifications.review_request" => (
            "Someone asked for your review",
            "Needs a login in Settings › Accounts.",
            None,
        ),
        "notifications.reviewed" => (
            "Someone reviewed your change",
            "Needs a login in Settings › Accounts.",
            None,
        ),
        "notifications.review_request_minutes" => (
            "Check for reviews every",
            "Less often spares the rate limits of GitHub and GitLab.",
            Some("minutes"),
        ),
        "clone_dir" => (
            "Clone repos into",
            "Empty: next to the newest repo you opened, else ~/repos.",
            None,
        ),
        "repos_dir" => (
            "Find repos in",
            "The start page lists it under On this computer. Empty: your home folder.",
            None,
        ),
        "agent_commands.claude_code" => ("Claude Code", "", None),
        "agent_commands.codex" => ("Codex", "", None),
        "agent_commands.opencode" => ("opencode", "", None),
        "agent_commands.pi" => ("pi", "", None),
        _ => ("", "", None),
    };
    About {
        name: if name.is_empty() { "Setting" } else { name },
        hint,
        unit,
    }
}

/// How a setting is set: a box, a number, or a folder's text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Check,
    Number,
    Text,
}

impl Plain {
    pub fn kind(&self) -> Kind {
        if Self::is_text(&self.key) {
            Kind::Text
        } else if self.default.as_ref().is_some_and(Value::is_number) {
            Kind::Number
        } else {
            Kind::Check
        }
    }

    /// Whether `key` holds a folder, typed as text.
    pub fn is_folder(key: &str) -> bool {
        key == "clone_dir" || key == "repos_dir"
    }

    /// Whether `key` is typed as a number.
    pub fn is_number(key: &str) -> bool {
        matches!(
            key,
            "port"
                | "idle_minutes"
                | "lsp_timeout"
                | "notifications.review_request_minutes"
                | "code_size"
                | "tab_width"
                | "fold_lines"
        )
    }

    /// Whether `key` is typed as text: a folder, a font, or a command.
    pub fn is_text(key: &str) -> bool {
        Self::is_folder(key) || key == "code_font" || key.starts_with("agent_commands.")
    }

    /// What an empty field shows: an example, or the agent's own command.
    pub fn placeholder(key: &str) -> &'static str {
        match key {
            "agent_commands.claude_code" => "claude",
            "agent_commands.codex" => "codex",
            "agent_commands.opencode" => "opencode",
            "agent_commands.pi" => "pi",
            "code_font" => "Fira Code",
            k if Self::is_folder(k) => "~/code",
            _ => "",
        }
    }

    /// What shows: the file's value, else the default.
    pub fn shown(&self) -> Option<&Value> {
        self.value.as_ref().or(self.default.as_ref())
    }

    /// Whether the box is ticked.
    pub fn checked(&self) -> bool {
        self.shown() == Some(&Value::Bool(true))
    }

    /// What a field shows, before any typing.
    pub fn text(&self) -> String {
        match self.shown() {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(v) => v.to_string(),
        }
    }

    /// Its default in words, like "on", if it has one.
    pub fn default_words(&self) -> Option<String> {
        self.default.as_ref().map(|d| match d {
            Value::Bool(true) => "on".to_string(),
            Value::Bool(false) => "off".to_string(),
            Value::String(s) => s.clone(),
            v => v.to_string(),
        })
    }

    /// The hint under it, with when it takes effect. Empty when the name
    /// says it all.
    pub fn hint(&self) -> String {
        let mut hint = about(&self.key).hint.to_string();
        if self.restart {
            if !hint.is_empty() {
                hint.push(' ');
            }
            hint += "Takes effect after Restart Server, in Settings › About.";
        }
        hint
    }

    /// Whether `typed` can't be saved: a number that isn't one, or an
    /// empty folder.
    pub fn bad(&self, typed: &str) -> bool {
        match self.kind() {
            Kind::Number => {
                let t = typed.trim();
                t.is_empty() || !t.chars().all(|c| c.is_ascii_digit())
            }
            Kind::Text => typed.trim().is_empty(),
            Kind::Check => false,
        }
    }

    /// What to save for `typed`, if it differs from what shows. An
    /// emptied folder goes back to the default: `Some(None)`. On leaving
    /// the field, and on Enter.
    pub fn to_save(&self, typed: &str) -> Option<Option<Value>> {
        let kind = self.kind();
        if kind == Kind::Text && typed.trim().is_empty() {
            return self.value.is_some().then_some(None);
        }
        if self.bad(typed) {
            return None;
        }
        let value = match kind {
            Kind::Number => Value::from(typed.trim().parse::<u64>().ok()?),
            _ => Value::from(typed.trim()),
        };
        (self.shown() != Some(&value)).then_some(Some(value))
    }
}

/// Only the settings named in `keys`, in the server's order.
pub fn pick<'a>(status: &'a Status, keys: &[&str]) -> Vec<&'a Plain> {
    status
        .settings
        .iter()
        .filter(|s| keys.contains(&s.key.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plain(key: &str, value: Option<Value>, default: Option<Value>) -> Plain {
        Plain {
            key: key.into(),
            value,
            default,
            restart: false,
        }
    }

    #[test]
    fn reads_the_servers_answer() {
        let json = r#"{"file":"/c/kopling/settings.json","problems":["lsp_timeout: not a number"],
            "settings":[{"key":"port","value":null,"default":4747,"restart":true},
                        {"key":"clone_dir","value":"~/code","default":null,"restart":false}],
            "keys":{"next-file":["j"]}}"#;
        let status: Status = serde_json::from_str(json).unwrap();
        assert_eq!(status.file.as_deref(), Some("/c/kopling/settings.json"));
        assert_eq!(status.settings[0].kind(), Kind::Number);
        assert!(status.settings[0].restart);
        assert_eq!(status.settings[1].kind(), Kind::Text);
        assert_eq!(status.settings[1].text(), "~/code");
        assert_eq!(status.keys["next-file"], ["j"]);
        assert_eq!(pick(&status, GITHUB).len(), 1);
    }

    #[test]
    fn a_setting_shows_its_value_else_its_default() {
        let port = plain("port", None, Some(json!(4747)));
        assert_eq!(port.text(), "4747");
        let lsp = plain("lsp", Some(json!(false)), Some(json!(true)));
        assert_eq!(lsp.kind(), Kind::Check);
        assert!(!lsp.checked());
        assert!(plain("lsp", None, Some(json!(true))).checked());
        assert_eq!(plain("clone_dir", None, None).text(), "");
    }

    #[test]
    fn hints_say_the_restart_and_not_the_default() {
        let mut port = plain("port", None, Some(json!(4747)));
        port.restart = true;
        assert_eq!(
            port.hint(),
            "0 takes any free port. Takes effect after Restart Server, in Settings › About."
        );
        assert_eq!(port.default_words().as_deref(), Some("4747"));
        let mut lsp = plain("lsp_timeout", None, Some(json!(true)));
        assert_eq!(lsp.hint(), "");
        assert_eq!(lsp.default_words().as_deref(), Some("on"));
        lsp.restart = true;
        assert!(lsp.hint().starts_with("Takes effect"));
        assert_eq!(plain("clone_dir", None, None).default_words(), None);
        assert_eq!(about("idle_minutes").unit, Some("minutes"));
    }

    #[test]
    fn only_good_changes_are_saved() {
        let port = plain("port", None, Some(json!(4747)));
        assert!(port.bad("47a"));
        assert!(port.bad(" "));
        assert_eq!(port.to_save("47a"), None);
        assert_eq!(port.to_save("4747"), None);
        assert_eq!(port.to_save(" 5000 "), Some(Some(json!(5000))));
        let dir = plain("clone_dir", Some(json!("~/code")), None);
        assert_eq!(dir.to_save(""), Some(None));
        assert_eq!(dir.to_save("~/code"), None);
        assert_eq!(dir.to_save("~/src "), Some(Some(json!("~/src"))));
        assert_eq!(plain("clone_dir", None, None).to_save(""), None);
        // A command is text too; emptied, it's the agent's own again.
        let command = plain(
            "agent_commands.claude_code",
            Some(json!("acme-claude")),
            None,
        );
        assert_eq!(command.kind(), Kind::Text);
        assert_eq!(command.to_save(" "), Some(None));
        assert_eq!(
            command.to_save("acme-claude2"),
            Some(Some(json!("acme-claude2")))
        );
    }

    /// Every setting a section lists. A new one without words of its
    /// own would show with no name.
    fn listed() -> impl Iterator<Item = &'static str> {
        [
            GENERAL,
            NOTIFICATIONS,
            CODE,
            CANVAS,
            STANDARD,
            LSP,
            GITHUB,
            AGENT_COMMANDS,
        ]
        .into_iter()
        .flatten()
        .copied()
    }

    #[test]
    fn every_listed_setting_has_a_name() {
        for key in listed() {
            let about = about(key);
            assert!(!about.name.is_empty(), "{key} has no name");
            assert_ne!(about.name, "Setting", "{key} has no name");
            if key.ends_with("_minutes") {
                assert_eq!(about.unit, Some("minutes"), "{key}");
            }
        }
    }

    #[test]
    fn every_text_field_shows_an_example() {
        for key in listed().filter(|k| Plain::is_text(k)) {
            assert!(!Plain::placeholder(key).is_empty(), "{key}");
        }
    }
}
