//! The settings file: what the user picked, kept between runs. The page's
//! own storage is lost when the port changes.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::editor;
use crate::theme;
use crate::view;

#[derive(Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<editor::Choice>,
    #[serde(default, skip_serializing_if = "theme::Choice::is_default")]
    pub theme: theme::Choice,
    /// Where the home screen clones repos into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clone_dir: Option<PathBuf>,
    /// The folder the repo picker starts in when no repo is open, as on
    /// the desktop app's start page. The home folder without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repos_dir: Option<PathBuf>,
    /// Minutes the background server waits with no tab open before it
    /// stops. None or 0 keeps it running. Set by hand or with
    /// `kopling idle-timeout`: the page has no control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_minutes: Option<u64>,
    /// Port the server listens on, unless `--port` says otherwise. 0 takes
    /// any free one. Set by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Use language servers for links. On unless false. `--no-lsp` turns
    /// them off for one run. Set by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lsp: Option<bool>,
    /// Seconds to wait for a language server to finish indexing, unless
    /// `--lsp-timeout` says otherwise. Set by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lsp_timeout: Option<u64>,
    /// Update by itself once a day. On unless false. Set by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    /// Picking a card glides and zooms the view to it. On unless false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_zoom: Option<bool>,
    /// The font code shows in, by its family name. The desktop app's own
    /// without it, or when it isn't installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_font: Option<String>,
    /// The size of code in a file's diff, in pixels. 13 unless set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_size: Option<u32>,
    /// How many columns a tab takes, at most. 8 unless set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_width: Option<u32>,
    /// The Standard view folds a file with more changed lines than this.
    /// 400 unless set; 0 folds none for its size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold_lines: Option<u32>,
    /// The canvas and the Standard view leave out changes that are only
    /// whitespace, as `git diff -w` does. Off unless true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_whitespace: Option<bool>,
    /// How the page looks, as the viewer last left it.
    #[serde(default, skip_serializing_if = "view::View::is_empty")]
    pub view: view::View,
    /// Your keyboard shortcuts, by action, like `next-file`. Ones left out
    /// keep their default. The page knows the actions and checks the keys.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: Keys,
    /// When an agent says its change is ready for review, the desktop
    /// app opens it in a tab, in place of the notification. Off unless
    /// true. Without the app running, the notification shows as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_opens_tab: Option<bool>,
    /// Which system notifications the server sends. Left out, only
    /// reviews and changes that are ready: see
    /// `notify::Kind::on_by_default`. The Settings
    /// dialog sets each, as `notifications.reply` and so on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notifications: Option<Notifications>,
    /// Your own command for an agent, like `acme-claude` for Claude
    /// Code: a wrapper that passes its arguments through. kopling finds
    /// and opens the agent with it. Settings › Agents sets each, as
    /// `agent_commands.claude_code` and so on.
    #[serde(default, skip_serializing_if = "AgentCommands::is_empty")]
    pub agent_commands: AgentCommands,
    /// The agent and terminal a canvas's comments go to before you
    /// choose: a new session of it opens with the first comment. The
    /// desktop app reads it; Settings › Agents sets each, as
    /// `default_agent.agent` and `default_agent.terminal`.
    #[serde(default, skip_serializing_if = "DefaultAgent::is_empty")]
    pub default_agent: DefaultAgent,
    /// What narrows the pull requests waiting for your review, on the
    /// home screen and for notifications. The desktop app sets it.
    #[cfg(feature = "github")]
    #[serde(
        default,
        skip_serializing_if = "kopling_github::home::PullRequestFilters::is_default"
    )]
    pub pull_request_filters: kopling_github::home::PullRequestFilters,
}

/// `false` turns every notification off, and `true` on. An object turns
/// them on or off one at a time; ones left out take their default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Notifications {
    All(bool),
    Each(EachNotification),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EachNotification {
    /// `kopling ready`: an agent says its change is ready for review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_request: Option<bool>,
    /// Someone approved your pull request, or asked for changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<bool>,
    /// How often to ask GitHub and GitLab about both. 5 unless set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_request_minutes: Option<u64>,
}

/// Your own commands for the agents. `kopling_agents::Commands` reads
/// them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentCommands {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pi: Option<String>,
}

impl AgentCommands {
    pub fn is_empty(&self) -> bool {
        self == &AgentCommands::default()
    }
}

/// The default agent and terminal for comments, by their ids, like
/// `claude_code` and `tmux`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultAgent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
}

impl DefaultAgent {
    pub fn is_empty(&self) -> bool {
        self == &DefaultAgent::default()
    }
}

/// The agents a default can name.
const AGENTS: &[&str] = &["claude_code", "codex", "opencode", "pi"];
/// The terminals a default can name.
const TERMINALS: &[&str] = &["rex", "herdr", "tmux", "wezterm", "kitty"];

/// One of `known`, as the page sends it.
fn one_of(value: Value, known: &[&str]) -> Result<Value> {
    match value.as_str() {
        Some(id) if known.contains(&id) => Ok(value),
        _ => bail!("one of {}", known.join(", ")),
    }
}

/// A whole number from `least` to `most`.
fn between(value: Value, least: u64, most: u64) -> Result<Value> {
    match value.as_u64() {
        Some(n) if (least..=most).contains(&n) => Ok(value),
        _ => bail!("a whole number from {least} to {most}"),
    }
}

/// One command, as typed: trimmed, a single word.
fn agent_command(value: Value) -> Result<Value> {
    match value.as_str().map(str::trim) {
        Some(typed) if kopling_agents::commands::is_command(typed) => Ok(Value::from(typed)),
        Some(typed) if !typed.is_empty() => bail!("one command, without spaces, like acme-claude"),
        _ => bail!("a command, like acme-claude"),
    }
}

/// Shortcuts by action. Each takes one key or a list, and `[]` turns it
/// off.
pub type Keys = BTreeMap<String, OneOrMore>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OneOrMore {
    One(String),
    More(Vec<String>),
}

impl OneOrMore {
    pub fn list(&self) -> Vec<String> {
        match self {
            OneOrMore::One(key) => vec![key.clone()],
            OneOrMore::More(keys) => keys.clone(),
        }
    }
}

/// The folder settings and themes are kept in.
pub use kopling_dirs::config_dir;

fn settings_file() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.json"))
}

pub fn read() -> Settings {
    load().0
}

/// What is wrong in the settings file, one line each. Settings with a
/// mistake take their default until it is fixed.
pub fn problems() -> Vec<String> {
    load().1
}

const EVERY: &str = "every setting uses its default: ";

/// The settings, and what is wrong in the file.
fn load() -> (Settings, Vec<String>) {
    let Some(bytes) = settings_file().and_then(|file| std::fs::read(file).ok()) else {
        return (Settings::default(), Vec::new());
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(map)) => lenient(map),
        Ok(_) => (
            Settings::default(),
            vec![EVERY.to_string() + "it is not a JSON object"],
        ),
        Err(e) => (
            Settings::default(),
            vec![format!("{EVERY}it is not valid JSON: {e}")],
        ),
    }
}

/// Reads what it can. A setting with a mistake is left out, so the
/// others still count.
fn lenient(mut map: Map<String, Value>) -> (Settings, Vec<String>) {
    let mut problems = Vec::new();
    if let Some(Value::Object(view)) = map.get_mut("view") {
        *view = keep_good::<view::View>(std::mem::take(view), "view.", &mut problems);
    }
    if let Some(Value::Object(keys)) = map.get_mut("keys") {
        *keys = keep_good::<Keys>(std::mem::take(keys), "keys.", &mut problems);
    }
    let map = keep_good::<Settings>(map, "", &mut problems);
    let settings = serde_json::from_value(Value::Object(map)).unwrap_or_default();
    (settings, problems)
}

/// The entries of `map` that `T` can read on their own.
fn keep_good<T: DeserializeOwned>(
    map: Map<String, Value>,
    prefix: &str,
    problems: &mut Vec<String>,
) -> Map<String, Value> {
    map.into_iter()
        .filter(|(key, value)| match alone::<T>(key, value) {
            Ok(_) => true,
            Err(e) => {
                problems.push(format!("`{prefix}{key}` uses its default: {e}"));
                false
            }
        })
        .collect()
}

fn alone<T: DeserializeOwned>(key: &str, value: &Value) -> serde_json::Result<T> {
    serde_json::from_value(Value::Object(Map::from_iter([(key.into(), value.clone())])))
}

/// One change to the file at a time, so changes from several tabs don't
/// undo each other.
static LOCK: Mutex<()> = Mutex::new(());

/// Reads, changes and writes the settings, one change at a time.
pub fn update(change: impl FnOnce(&mut Settings)) -> Result<()> {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut settings = read();
    change(&mut settings);
    write(&settings)
}

/// Saves `settings`. What kopling can't read in the file stays as it was,
/// so a typo is never lost. A file that is not JSON is not touched.
pub fn write(settings: &Settings) -> Result<()> {
    let (file, old) = file_map()?;
    let Value::Object(new) = serde_json::to_value(settings)? else {
        bail!("settings are not a JSON object");
    };
    save_map(&file, &keep_unread::<Settings>(old, new))
}

/// The settings file's path, and what it holds. Empty when there is no
/// file. Fails when it is not a JSON object, so it is never written over.
fn file_map() -> Result<(PathBuf, Map<String, Value>)> {
    let Some(file) = settings_file() else {
        bail!("could not find a folder to save settings in");
    };
    let map = match std::fs::read(&file) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => map,
            Ok(_) => bail!(
                "{} is not a JSON object. Fix it or remove it.",
                file.display()
            ),
            Err(e) => bail!(
                "{} is not valid JSON ({e}). Fix it or remove it.",
                file.display()
            ),
        },
        Err(_) => Map::new(),
    };
    Ok((file, map))
}

fn save_map(file: &std::path::Path, map: &Map<String, Value>) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // A new file swapped in, so a crash can't leave half of one.
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(map)?)
        .and_then(|()| std::fs::rename(&tmp, file))
        .with_context(|| format!("could not save {}", file.display()))
}

/// A setting with one plain value, which the Settings dialog sets by its
/// key.
pub struct Plain {
    pub key: &'static str,
    pub default: fn() -> Value,
    /// Only a new server uses it: after `kopling stop`.
    pub restart: bool,
    /// Turns what the page sends into what the file keeps, or says why
    /// it can't.
    pub tidy: fn(Value) -> Result<Value>,
}

/// The plain settings, in the order the page shows them. Their defaults
/// are the ones the CLI and the server use.
pub const PLAIN: &[Plain] = &[
    Plain {
        key: "port",
        default: || Value::from(crate::DEFAULT_PORT),
        restart: true,
        tidy: Ok,
    },
    Plain {
        key: "idle_minutes",
        default: || Value::from(0),
        restart: false,
        tidy: Ok,
    },
    Plain {
        key: "auto_update",
        default: || Value::from(true),
        restart: false,
        tidy: Ok,
    },
    Plain {
        key: "auto_zoom",
        default: || Value::from(true),
        restart: false,
        tidy: Ok,
    },
    // How code shows. The app has the same defaults and limits.
    Plain {
        key: "code_font",
        default: || Value::Null,
        restart: false,
        tidy: |value| match value.as_str().map(str::trim) {
            Some(name) if !name.is_empty() => Ok(Value::from(name)),
            _ => bail!("a font's name, like Fira Code"),
        },
    },
    Plain {
        key: "code_size",
        default: || Value::from(13),
        restart: false,
        tidy: |value| between(value, 10, 24),
    },
    Plain {
        key: "tab_width",
        default: || Value::from(8),
        restart: false,
        tidy: |value| between(value, 1, 16),
    },
    Plain {
        key: "ignore_whitespace",
        default: || Value::from(false),
        restart: false,
        tidy: Ok,
    },
    Plain {
        key: "fold_lines",
        default: || Value::from(400),
        restart: false,
        tidy: Ok,
    },
    Plain {
        key: "lsp",
        default: || Value::from(true),
        restart: true,
        tidy: Ok,
    },
    Plain {
        key: "lsp_timeout",
        default: || Value::from(crate::DEFAULT_LSP_TIMEOUT),
        restart: true,
        tidy: Ok,
    },
    // Notifications, one at a time: keys inside `notifications`.
    Plain {
        key: "notifications.ready",
        default: || Value::from(true),
        restart: false,
        tidy: Ok,
    },
    Plain {
        key: "ready_opens_tab",
        default: || Value::from(false),
        restart: false,
        tidy: Ok,
    },
    Plain {
        key: "notifications.reply",
        default: || Value::from(false),
        restart: false,
        tidy: Ok,
    },
    Plain {
        key: "notifications.summary",
        default: || Value::from(false),
        restart: false,
        tidy: Ok,
    },
    // Only builds with a code host ask it for them.
    #[cfg(any(feature = "github", feature = "gitlab"))]
    Plain {
        key: "notifications.review_request",
        default: || Value::from(true),
        restart: false,
        tidy: Ok,
    },
    #[cfg(any(feature = "github", feature = "gitlab"))]
    Plain {
        key: "notifications.reviewed",
        default: || Value::from(true),
        restart: false,
        tidy: Ok,
    },
    #[cfg(any(feature = "github", feature = "gitlab"))]
    Plain {
        key: "notifications.review_request_minutes",
        default: || Value::from(crate::notify::REVIEW_MINUTES),
        restart: false,
        tidy: |value| match value.as_u64() {
            Some(minutes) if minutes > 0 => Ok(value),
            _ => bail!("whole minutes, 1 or more"),
        },
    },
    // Settings › Agents, one for each agent: keys inside
    // `agent_commands`.
    Plain {
        key: "agent_commands.claude_code",
        default: || Value::Null,
        restart: false,
        tidy: agent_command,
    },
    Plain {
        key: "agent_commands.codex",
        default: || Value::Null,
        restart: false,
        tidy: agent_command,
    },
    Plain {
        key: "agent_commands.opencode",
        default: || Value::Null,
        restart: false,
        tidy: agent_command,
    },
    Plain {
        key: "agent_commands.pi",
        default: || Value::Null,
        restart: false,
        tidy: agent_command,
    },
    // Settings › Agents: where comments go before you choose.
    Plain {
        key: "default_agent.agent",
        default: || Value::Null,
        restart: false,
        tidy: |value| one_of(value, AGENTS),
    },
    Plain {
        key: "default_agent.terminal",
        default: || Value::Null,
        restart: false,
        tidy: |value| one_of(value, TERMINALS),
    },
    // Only builds with GitHub show it, but every build reads it.
    Plain {
        key: "clone_dir",
        // Next to the newest recent repo, else ~/repos: see the home screen.
        default: || Value::Null,
        restart: false,
        tidy: |value| match value.as_str() {
            Some(typed) => Ok(Value::from(expand(typed)?.display().to_string())),
            None => bail!("a folder, like ~/code"),
        },
    },
    Plain {
        key: "repos_dir",
        // The home folder: see `/api/browse`.
        default: || Value::Null,
        restart: false,
        tidy: |value| match value.as_str() {
            Some(typed) => Ok(Value::from(expand(typed)?.display().to_string())),
            None => bail!("a folder, like ~/code"),
        },
    },
];

/// A full path from what the user typed. `~` is the home folder.
pub fn expand(typed: &str) -> Result<PathBuf> {
    let typed = typed.trim();
    let home = std::env::home_dir();
    let path = match (typed, typed.strip_prefix("~/"), &home) {
        ("~", _, Some(home)) => home.clone(),
        (_, Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(typed),
    };
    if !path.is_absolute() {
        bail!("use a full path, like /home/you/code or ~/code");
    }
    Ok(path)
}

/// The settings file, if there is a folder for it.
pub fn path() -> Option<PathBuf> {
    settings_file()
}

/// What the file says for a plain setting: `None` when it is left out,
/// or has a mistake.
pub fn plain_value(key: &str) -> Option<Value> {
    let (_, map) = file_map().ok()?;
    let (top, inner) = split(key);
    let value = map.get(top)?;
    alone::<Settings>(top, value).ok()?;
    match (inner, value) {
        (None, _) => Some(value.clone()),
        // `"notifications": false` sets every one.
        (Some(inner), Value::Bool(_)) => {
            let is_box = PLAIN.iter().any(|p| {
                p.key == key && (p.default)().is_boolean() && split(p.key).1 == Some(inner)
            });
            is_box.then(|| value.clone())
        }
        (Some(inner), Value::Object(each)) => each.get(inner).cloned(),
        (Some(_), _) => None,
    }
}

/// `notifications.reply` is `reply` inside `notifications`.
fn split(key: &str) -> (&str, Option<&str>) {
    match key.split_once('.') {
        Some((top, inner)) => (top, Some(inner)),
        None => (key, None),
    }
}

/// The boxes inside `top`, by their inner keys: what `"notifications":
/// false` turns off.
fn inner_boxes(top: &str) -> impl Iterator<Item = &'static str> {
    PLAIN.iter().filter_map(move |p| match split(p.key) {
        (t, Some(inner)) if t == top && (p.default)().is_boolean() => Some(inner),
        _ => None,
    })
}

/// Sets a plain setting, or leaves it out of the file with `None`, which
/// means its default. The rest of the file stays as it was.
pub fn set_plain(key: &str, value: Option<Value>) -> Result<()> {
    let Some(plain) = PLAIN.iter().find(|p| p.key == key) else {
        bail!("`{key}` is not a setting the page changes");
    };
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (file, mut map) = file_map()?;
    let value = value
        .map(plain.tidy)
        .transpose()
        .map_err(|e| anyhow::anyhow!("`{key}`: {e}"))?;
    let (top, inner) = split(key);
    let value = match inner {
        None => value,
        Some(inner) => {
            let mut each = match map.get(top) {
                Some(Value::Object(each)) => each.clone(),
                // `"notifications": false` set every one: keep that for
                // the others.
                Some(Value::Bool(all)) => inner_boxes(top)
                    .map(|k| (k.to_string(), Value::Bool(*all)))
                    .collect(),
                _ => Map::new(),
            };
            match value {
                Some(value) => each.insert(inner.to_string(), value),
                None => each.remove(inner),
            };
            (!each.is_empty()).then_some(Value::Object(each))
        }
    };
    match value {
        Some(value) => {
            alone::<Settings>(top, &value).map_err(|e| anyhow::anyhow!("`{key}`: {e}"))?;
            map.insert(top.to_string(), value);
        }
        None => {
            map.remove(top);
        }
    }
    save_map(&file, &map)
}

/// Sets the keys for one shortcut, or leaves it out of the file with
/// `None`, which means its default. The rest of the file stays as it was.
pub fn set_keys(action: &str, keys: Option<Vec<String>>) -> Result<()> {
    if action.is_empty() {
        bail!("which shortcut?");
    }
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (file, mut map) = file_map()?;
    let mut all = match map.remove("keys") {
        Some(Value::Object(all)) => all,
        Some(_) => bail!("`keys` in settings.json is not an object. Fix it or remove it."),
        None => Map::new(),
    };
    match keys {
        Some(keys) if keys.len() == 1 => all.insert(action.into(), Value::from(keys[0].clone())),
        Some(keys) => all.insert(action.into(), Value::from(keys)),
        None => all.remove(action),
    };
    if !all.is_empty() {
        map.insert("keys".into(), Value::Object(all));
    }
    save_map(&file, &map)
}

/// `new`, plus what `old` has that kopling did not read: unknown keys and
/// values with a mistake. A setting kopling read and then cleared stays
/// cleared.
fn keep_unread<T: DeserializeOwned + Serialize>(
    mut old: Map<String, Value>,
    mut new: Map<String, Value>,
) -> Map<String, Value> {
    nested::<view::View>(&mut old, &mut new, "view");
    nested::<Keys>(&mut old, &mut new, "keys");
    for (key, value) in old {
        if !new.contains_key(&key) && !read_as::<T>(&key, &value) {
            new.insert(key, value);
        }
    }
    new
}

/// [`keep_unread`] inside the object at `key`, which `N` reads.
fn nested<N: DeserializeOwned + Serialize>(
    old: &mut Map<String, Value>,
    new: &mut Map<String, Value>,
    key: &str,
) {
    if !matches!(old.get(key), Some(Value::Object(_))) {
        return;
    }
    let Some(Value::Object(old_inner)) = old.remove(key) else {
        return;
    };
    let new_inner = match new.remove(key) {
        Some(Value::Object(inner)) => inner,
        _ => Map::new(),
    };
    let inner = keep_unread::<N>(old_inner, new_inner);
    if !inner.is_empty() {
        new.insert(key.into(), Value::Object(inner));
    }
}

/// Whether `T` reads `key` as a setting it keeps.
fn read_as<T: DeserializeOwned + Serialize>(key: &str, value: &Value) -> bool {
    alone::<T>(key, value)
        .ok()
        .and_then(|read| serde_json::to_value(read).ok())
        .is_some_and(|read| read.get(key).is_some())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        let Value::Object(map) = value else {
            panic!("not an object")
        };
        map
    }

    #[test]
    fn an_agent_command_is_one_word() {
        assert_eq!(
            agent_command(json!(" acme-claude ")).unwrap(),
            json!("acme-claude")
        );
        assert!(agent_command(json!("acme claude")).is_err());
        assert!(agent_command(json!("  ")).is_err());
        assert!(agent_command(json!(3)).is_err());
        // Each agent's key is a setting; another isn't.
        let set: AgentCommands =
            alone::<Settings>("agent_commands", &json!({"claude_code": "acme-claude"}))
                .unwrap()
                .agent_commands;
        assert_eq!(set.claude_code.as_deref(), Some("acme-claude"));
        assert!(alone::<Settings>("agent_commands", &json!({"cursor": "x"})).is_err());
    }

    #[test]
    fn a_default_agent_names_a_known_one() {
        assert_eq!(one_of(json!("tmux"), TERMINALS).unwrap(), json!("tmux"));
        assert!(one_of(json!("zellij"), TERMINALS).is_err());
        assert!(one_of(json!(3), AGENTS).is_err());
        let set = alone::<Settings>(
            "default_agent",
            &json!({"agent": "claude_code", "terminal": "tmux"}),
        )
        .unwrap()
        .default_agent;
        assert_eq!(set.agent.as_deref(), Some("claude_code"));
        assert!(alone::<Settings>("default_agent", &json!({"shell": "x"})).is_err());
    }

    #[test]
    fn a_mistake_only_costs_its_own_setting() {
        let file = json!({
            "lsp_timeout": "300",
            "port": 8080,
            "view": { "group_by": "tree", "live": false },
        });
        let (settings, problems) = lenient(object(file));
        assert_eq!(settings.port, Some(8080));
        assert_eq!(settings.lsp_timeout, None);
        assert_eq!(settings.view.live, Some(false));
        assert_eq!(settings.view.group_by, None);
        assert_eq!(problems.len(), 2, "{problems:?}");
        for key in ["`lsp_timeout`", "`view.group_by`"] {
            assert!(problems.iter().any(|p| p.starts_with(key)), "{problems:?}");
        }
    }

    #[test]
    fn saving_keeps_what_it_could_not_read() {
        let old = object(json!({
            "lsp_timeout": "300",
            "port": 8080,
            "idle_minutes": 5,
            "my_note": "hi",
            "view": { "group_by": "tree", "live": false },
        }));
        let (mut settings, _) = lenient(old.clone());
        settings.port = Some(9090);
        settings.idle_minutes = None;
        settings.view.live = None;
        let new = object(serde_json::to_value(&settings).unwrap());
        let saved = keep_unread::<Settings>(old, new);
        assert_eq!(
            Value::Object(saved),
            json!({
                "lsp_timeout": "300",
                "port": 9090,
                "my_note": "hi",
                "view": { "group_by": "tree" },
            })
        );
    }

    #[test]
    fn a_shortcut_with_a_mistake_only_costs_itself_and_stays_in_the_file() {
        let old = object(json!({
            "keys": { "next-file": "j", "next-commit": ["]", "shift+j"], "review": 5 },
        }));
        let (mut settings, problems) = lenient(old.clone());
        assert_eq!(settings.keys.len(), 2);
        assert_eq!(settings.keys["next-commit"].list(), ["]", "shift+j"]);
        assert!(problems[0].starts_with("`keys.review`"), "{problems:?}");

        settings.keys.remove("next-file");
        let new = object(serde_json::to_value(&settings).unwrap());
        assert_eq!(
            Value::Object(keep_unread::<Settings>(old, new)),
            json!({ "keys": { "next-commit": ["]", "shift+j"], "review": 5 } })
        );
    }
}
