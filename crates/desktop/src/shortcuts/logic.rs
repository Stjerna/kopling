//! Your own shortcuts: which keys can be one, each action's keys with
//! yours put in, what is wrong in yours, and the keys two actions share.
//! This app's own keys, like Ctrl+T, are in the same list, after the ones
//! you type. No GPUI.
//!
//! `mac` is a plain argument: a Mac has Cmd where Linux has Ctrl, and
//! draws keys with its own signs, like ⌘. `keys::MAC` says which this is.

use std::collections::BTreeMap;

use crate::keys::{KEYS, Kind};

/// Your keys, from `keys` in settings.json, by action id.
pub type Mine = BTreeMap<String, Vec<String>>;

/// Whether `key` can be a shortcut: one letter, with `shift+` if you
/// like, or one other key you type, like `/` or `]`. Not digits: they
/// pick parts.
pub fn valid_key(key: &str) -> bool {
    let bare = key.strip_prefix("shift+");
    let mut chars = bare.unwrap_or(key).chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return false;
    };
    match bare {
        Some(_) => c.is_ascii_lowercase(),
        None => c.is_ascii_lowercase() || !(c.is_whitespace() || c.is_alphanumeric()),
    }
}

/// Keys a text field needs, which this app's own keys leave alone. In
/// the order [`in_order`] puts them.
const FIELD_KEYS: &[&str] = &[
    "ctrl+a",
    "ctrl+c",
    "ctrl+v",
    "ctrl+x",
    "ctrl+z",
    "ctrl+y",
    "ctrl+shift+z",
    "ctrl+left",
    "ctrl+right",
    "ctrl+shift+left",
    "ctrl+shift+right",
    "ctrl+home",
    "ctrl+end",
    "ctrl+backspace",
    "ctrl+delete",
];

/// A Mac's: what a text field needs there, and what the Mac keeps for
/// itself, like Cmd+Tab. Cmd+Q, Cmd+H and Cmd+M are fixed keys.
const MAC_FIELD_KEYS: &[&str] = &[
    "cmd+a",
    "cmd+c",
    "cmd+v",
    "cmd+x",
    "cmd+z",
    "cmd+shift+z",
    "cmd+left",
    "cmd+right",
    "cmd+up",
    "cmd+down",
    "cmd+shift+left",
    "cmd+shift+right",
    "cmd+shift+up",
    "cmd+shift+down",
    "cmd+alt+up",
    "cmd+alt+down",
    "alt+left",
    "alt+right",
    "alt+shift+left",
    "alt+shift+right",
    "alt+shift+up",
    "alt+shift+down",
    "cmd+backspace",
    "cmd+delete",
    "alt+backspace",
    "alt+delete",
    "ctrl+a",
    "ctrl+e",
    "ctrl+shift+a",
    "ctrl+shift+e",
    "cmd+tab",
    "cmd+shift+tab",
    "cmd+`",
    "cmd+alt+h",
];

/// The modifiers, in the order a key's name has them: `cmd+shift+t`.
const MODIFIERS: [&str; 4] = ["cmd", "ctrl", "alt", "shift"];

/// `key` with its modifiers in one order, so `shift+cmd+t` is
/// `cmd+shift+t`. A key you wrote yourself may have them in any.
fn in_order(key: &str) -> String {
    let (mods, bare) = split_mods(key);
    let mut name = String::new();
    for m in MODIFIERS.iter().filter(|m| mods.contains(m)) {
        name.push_str(m);
        name.push('+');
    }
    name.push_str(bare);
    name
}

/// A key's modifiers, and the key: `cmd+shift+t` as `[cmd, shift]` and
/// `t`. `super` counts as `cmd`. A `+` alone is the key.
fn split_mods(key: &str) -> (Vec<&'static str>, &str) {
    let mut mods = Vec::new();
    let mut rest = key;
    while let Some((m, after)) = rest.split_once('+').filter(|(_, a)| !a.is_empty()) {
        let m = match m {
            "super" => "cmd",
            m => match MODIFIERS.iter().find(|n| **n == m) {
                Some(n) => *n,
                None => break,
            },
        };
        if mods.contains(&m) {
            break;
        }
        mods.push(m);
        rest = after;
    }
    (mods, rest)
}

/// Keys this app's own actions, like a new tab, can take besides a
/// letter or a digit.
/// `{` and `}` are Shift and `[` or `]`, as a Mac names them with Cmd.
const APP_BARE: &[&str] = &[
    "tab", "pageup", "pagedown", "left", "right", "up", "down", "home", "end", "[", "]", "{", "}",
    ",", ".", ";", "'", "/", "\\", "`",
];

/// Whether `key` can be one of this app's own shortcuts: Ctrl, Alt or
/// both, Shift if you like, then a letter, a digit, Tab, an arrow, or a
/// sign, like `ctrl+t` or `alt+left`. On a Mac Cmd too, like `cmd+t`.
/// Not the keys a text field needs.
pub fn valid_app_key(key: &str, mac: bool) -> bool {
    let (mods, rest) = split_mods(key);
    let has = |m| mods.contains(&m);
    let field = if mac { MAC_FIELD_KEYS } else { FIELD_KEYS };
    let held = has("ctrl") || has("alt") || (mac && has("cmd"));
    // Super is the desktop's, off a Mac.
    let cmd_ok = mac || !has("cmd");
    let bare_ok = APP_BARE.contains(&rest)
        || (rest.len() == 1
            && rest
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
        || (rest.len() > 1
            && rest.starts_with('f')
            && rest[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)));
    held && cmd_ok && bare_ok && !field.contains(&in_order(key).as_str())
}

/// Whether `key` can be a shortcut for the action `id`: one you type
/// for an action that takes those, one with Ctrl or Alt (or Cmd on a
/// Mac) for this app's own, and not one a fixed key has, like Ctrl+R.
pub fn valid_for(id: &str, key: &str, mac: bool) -> bool {
    match is_app(id) {
        true => valid_app_key(key, mac) && fixed_owner(key, mac).is_none(),
        false => valid_key(key),
    }
}

/// The fixed action that has `key`, like `refresh` for `ctrl+r`, or
/// for `cmd+r` on a Mac.
pub fn fixed_owner(key: &str, mac: bool) -> Option<&'static crate::keys::Key> {
    let key = in_order(key);
    KEYS.iter()
        .find(|k| k.fixed() && k.keys_on(mac).contains(&key.as_str()))
}

/// The name of a key pressed with Cmd, Ctrl or Alt, as the file writes
/// it, like `ctrl+shift+tab` or `cmd+t`.
pub fn app_key_name(key: &str, cmd: bool, ctrl: bool, alt: bool, shift: bool) -> String {
    let mut name = String::new();
    for (on, m) in [
        (cmd, "cmd+"),
        (ctrl, "ctrl+"),
        (alt, "alt+"),
        (shift, "shift+"),
    ] {
        if on {
            name.push_str(m);
        }
    }
    name.push_str(&key.to_lowercase());
    name
}

/// The name of a key pressed, as the file writes it, like `shift+n`.
/// `key` is the key, `typed` the character it types, if any.
pub fn key_name(key: &str, typed: Option<&str>, shift: bool) -> String {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphabetic()
    {
        let shift = if shift || c.is_ascii_uppercase() {
            "shift+"
        } else {
            ""
        };
        return format!("{shift}{}", c.to_ascii_lowercase());
    }
    // `?` is Shift and `/`: name it by what it types.
    match typed {
        Some(t) if t.chars().count() == 1 && !t.chars().all(char::is_whitespace) => t.into(),
        _ => key.into(),
    }
}

/// How a modifier looks: `ctrl` as "Ctrl", or on a Mac with its sign,
/// as on its keys and in its menus: ⌃ Control, ⌥ Option, ⇧ Shift and
/// ⌘ Command. Off a Mac, Cmd is the Super key.
pub fn modifier_cap(m: &str, mac: bool) -> &'static str {
    match (m, mac) {
        ("ctrl", false) => "Ctrl",
        ("alt", false) => "Alt",
        ("shift", false) => "Shift",
        ("cmd" | "super", false) => "Super",
        ("ctrl", true) => "⌃",
        ("alt", true) => "⌥",
        ("shift", true) => "⇧",
        ("cmd" | "super", true) => "⌘",
        _ => "",
    }
}

/// The key a Mac holds where Linux holds Ctrl: `cmd` or `ctrl`.
pub fn command(mac: bool) -> &'static str {
    if mac { "cmd" } else { "ctrl" }
}

/// How a key looks: `shift+n` as ["Shift", "N"], `ctrl+pagedown` as
/// ["Ctrl", "Page Down"]. On a Mac with its signs, in its order:
/// `cmd+shift+t` as ["⇧", "⌘", "T"].
pub fn key_caps(key: &str, mac: bool) -> Vec<String> {
    let (mut mods, rest) = split_mods(key);
    // A Mac's menus go ⌃ ⌥ ⇧ ⌘; elsewhere as the name has them.
    if mac {
        let order = ["ctrl", "alt", "shift", "cmd"];
        mods.sort_by_key(|m| order.iter().position(|o| o == m));
    }
    let mut caps: Vec<String> = mods
        .iter()
        .map(|m| modifier_cap(m, mac).to_string())
        .collect();
    caps.push(
        match rest {
            "escape" => "Esc",
            "pagedown" => "Page Down",
            "pageup" => "Page Up",
            "left" => "←",
            "right" => "→",
            "up" => "↑",
            "down" => "↓",
            "tab" => "Tab",
            "home" => "Home",
            "end" => "End",
            "space" => "Space",
            "enter" => "Enter",
            other => return [caps, vec![other.to_uppercase()]].concat(),
        }
        .to_string(),
    );
    caps
}

/// Keys you can't change, as Settings lists them after yours: as caps,
/// and what they do, with the app's own after.
pub fn fixed_rows(mac: bool) -> Vec<(Vec<String>, &'static str)> {
    let cmd = modifier_cap(command(mac), mac);
    let shift = modifier_cap("shift", mac);
    let mut rows: Vec<(Vec<&str>, &'static str)> = vec![
        (vec!["1 – 9"], "In a big change: review only that part"),
        (vec!["0"], "Show every part again"),
        (vec![shift, "Arrows"], "Open the nearest file that way"),
        (vec!["Arrows"], "Scroll the open file, or pan the canvas"),
        (vec!["Esc"], "Close the open file, drawer or dialog"),
        (
            vec![shift, "Click"],
            "In the commit list: everything between two commits",
        ),
        (
            vec![cmd, "Click"],
            "On a name in the code: go to where it is defined",
        ),
        (vec!["+"], "Zoom in"),
        (vec!["-"], "Zoom out"),
        (vec!["Page Down"], "Scroll the open file a page down"),
        (vec!["Page Up"], "Scroll the open file a page up"),
        (vec![cmd, "R"], "Load the changes again"),
        (vec![cmd, ","], "Open Settings"),
        (vec!["F12"], "Print frame times since the last F12"),
        (vec![cmd, "1 – 8"], "Go to that tab"),
        (vec![cmd, "9"], "Go to the last tab"),
        (vec!["Mouse back"], "Back to the file you viewed before"),
        (vec!["Mouse forward"], "Forward to the next file you viewed"),
    ];
    if mac {
        rows.extend([
            (vec![cmd, "Q"], "Quit kopling"),
            (vec![cmd, "H"], "Hide kopling"),
            (vec![cmd, "M"], "Minimize the window"),
        ]);
    }
    rows.into_iter()
        .map(|(keys, what)| (keys.into_iter().map(String::from).collect(), what))
        .collect()
}

/// What Settings says when you press a key with a modifier for an
/// action that takes keys you type.
pub fn held_error(mac: bool) -> &'static str {
    if mac {
        "Cmd, Ctrl and Alt keys stay the app's. Pick a key without them."
    } else {
        "Ctrl, Alt and Super keys stay the app's. Pick a key without them."
    }
}

/// What Settings says when one of this app's own keys lacks Ctrl or Alt
/// (or Cmd, on a Mac).
pub fn app_hold_error(mac: bool) -> &'static str {
    if mac {
        "Hold Cmd, Ctrl or Alt with the key, like ⌘ T."
    } else {
        "Hold Ctrl or Alt with the key, like Ctrl T."
    }
}

/// What Settings says when `shown` can't be one of this app's own keys.
pub fn app_bad_key(shown: &str, mac: bool) -> String {
    let with = if mac {
        "Cmd, Ctrl or Alt"
    } else {
        "Ctrl or Alt"
    };
    format!("{shown} can't be a shortcut. Pick a letter, a digit, Tab or an arrow, with {with}.")
}

/// The note under the keys: which work while you type.
pub fn typing_hint(mac: bool) -> &'static str {
    if mac {
        "Letter keys do nothing while you type in a field. Keys with Cmd or Ctrl work there too."
    } else {
        "Letter keys do nothing while you type in a field. Keys with Ctrl work there too."
    }
}

/// Each changeable action's keys with yours put in, in list order, and
/// what is wrong in yours. `mac`: they are a Mac's, and look like one's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bindings {
    pub keys: Vec<(&'static str, Vec<String>)>,
    pub problems: Vec<String>,
    pub mac: bool,
}

impl Bindings {
    /// The keys `id` has now. Empty when it is off.
    pub fn of(&self, id: &str) -> &[String] {
        self.keys
            .iter()
            .find(|(k, _)| *k == id)
            .map_or(&[], |(_, keys)| keys.as_slice())
    }

    /// The action each key does: the first one in the list that has it.
    pub fn owner(&self, key: &str) -> Option<&'static str> {
        self.keys
            .iter()
            .find(|(_, keys)| keys.iter().any(|k| k == key))
            .map(|(id, _)| *id)
    }

    /// The action's first key as it looks, like "Shift N". Empty when
    /// it is off.
    pub fn label(&self, id: &str) -> String {
        self.of(id)
            .first()
            .map(|k| key_caps(k, self.mac).join(" "))
            .unwrap_or_default()
    }

    /// For a tooltip: " (S)" with the action's first key, or nothing
    /// when it is off.
    pub fn hint(&self, id: &str) -> String {
        match self.label(id) {
            l if l.is_empty() => l,
            l => format!(" ({l})"),
        }
    }
}

/// The changeable actions: the ones you type, in their order, then this
/// app's own.
fn actions() -> impl Iterator<Item = &'static crate::keys::Key> {
    KEYS.iter().filter(|k| !k.fixed())
}

/// Each action's keys with yours put in, and what is wrong in yours.
/// `mac` picks the Mac's defaults, like `cmd+t`. Yours are kept as you
/// wrote them, on either.
pub fn bindings(mine: &Mine, mac: bool) -> Bindings {
    let mut problems = Vec::new();
    let mut keys: Vec<(&'static str, Vec<String>)> = actions()
        .map(|a| (a.id, a.keys_on(mac).iter().map(|k| k.to_string()).collect()))
        .collect();
    for (id, set) in mine {
        let Some(slot) = keys.iter_mut().find(|(k, _)| k == id) else {
            problems.push(format!(
                "`keys.{id}` is not a shortcut. Names are like next-file."
            ));
            continue;
        };
        let bad: Vec<String> = set
            .iter()
            .filter(|k| !valid_for(id, k, mac))
            .map(|k| format!("\"{k}\""))
            .collect();
        if !bad.is_empty() {
            problems.push(format!(
                "`keys.{id}` uses its default: {} can't be a shortcut.",
                bad.join(", ")
            ));
            continue;
        }
        let mut unique: Vec<String> = Vec::new();
        for k in set {
            if !unique.contains(k) {
                unique.push(k.clone());
            }
        }
        slot.1 = unique;
    }
    Bindings {
        keys,
        problems,
        mac,
    }
}

/// For each key more than one action has: the actions, in list order.
pub fn clashes(b: &Bindings) -> BTreeMap<String, Vec<&'static str>> {
    let mut by: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for (id, set) in &b.keys {
        for k in set {
            by.entry(k.clone()).or_default().push(id);
        }
    }
    by.retain(|_, ids| ids.len() > 1);
    by
}

/// The other actions that share a key with `id`, for its row's note:
/// changeable ones, then fixed ones, like Zoom in for `+`.
pub fn shares(b: &Bindings, id: &str) -> Vec<&'static str> {
    let all = clashes(b);
    let mut out = Vec::new();
    for k in b.of(id) {
        let fixed = fixed_owner(k, b.mac).map(|f| f.id);
        for other in all.get(k).into_iter().flatten().chain(fixed.as_ref()) {
            if *other != id && !out.contains(other) {
                out.push(*other);
            }
        }
    }
    out
}

/// What the action `id` does, as Settings lists it: a changeable one,
/// or else a fixed one.
pub fn what(id: &str) -> &'static str {
    actions()
        .chain(KEYS.iter())
        .find(|a| a.id == id)
        .map_or("", |a| a.what)
}

/// Whether `id` is one of this app's own actions, like `new-tab`.
pub fn is_app(id: &str) -> bool {
    KEYS.iter().any(|k| k.id == id && k.kind == Kind::App)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine(pairs: &[(&str, &[&str])]) -> Mine {
        pairs
            .iter()
            .map(|(id, keys)| (id.to_string(), keys.iter().map(|k| k.to_string()).collect()))
            .collect()
    }

    #[test]
    fn names_letters_in_lower_case_with_shift_when_held() {
        assert_eq!(key_name("n", Some("n"), false), "n");
        assert_eq!(key_name("n", Some("N"), true), "shift+n");
        assert_eq!(key_name("N", None, false), "shift+n");
        assert_eq!(key_name("?", Some("?"), true), "?");
        assert_eq!(key_name("/", Some("?"), true), "?");
        assert_eq!(key_name("]", Some("]"), false), "]");
        assert_eq!(key_name("space", Some(" "), false), "space");
        assert_eq!(key_name("f5", None, false), "f5");
    }

    #[test]
    fn takes_letters_shifted_letters_and_other_typed_keys() {
        for ok in ["j", "shift+j", "/", "]", "?"] {
            assert!(valid_key(ok), "{ok}");
        }
        for bad in ["J", "1", "ctrl+j", "shift+/", "space", "jj", "", " "] {
            assert!(!valid_key(bad), "{bad}");
        }
    }

    #[test]
    fn draws_shift_n_as_shift_n() {
        assert_eq!(key_caps("shift+n", false), ["Shift", "N"]);
        assert_eq!(key_caps("/", false), ["/"]);
    }

    #[test]
    fn yours_replace_an_actions_defaults_and_the_rest_keep_theirs() {
        let b = bindings(&mine(&[("next-file", &["j"])]), false);
        assert_eq!(b.owner("j"), Some("next-file"));
        assert_eq!(b.owner("n"), None);
        assert_eq!(b.owner("p"), Some("previous-file"));
    }

    #[test]
    fn no_keys_turn_an_action_off() {
        let b = bindings(&mine(&[("toggle-filters", &[])]), false);
        assert_eq!(b.owner("f"), None);
        assert_eq!(b.hint("toggle-filters"), "");
    }

    #[test]
    fn a_shared_key_goes_to_the_first_action_and_shows_the_clash() {
        let b = bindings(&mine(&[("next-file", &["j"])]), false);
        // scroll-down has j too, and comes later.
        assert_eq!(b.owner("j"), Some("next-file"));
        assert_eq!(clashes(&b)["j"], ["next-file", "scroll-down"]);
        assert_eq!(shares(&b, "scroll-down"), ["next-file"]);
        assert_eq!(shares(&b, "next-file"), ["scroll-down"]);
        assert!(shares(&b, "review").is_empty());
    }

    #[test]
    fn a_key_that_cant_be_one_keeps_the_default_and_says_why() {
        let b = bindings(
            &mine(&[("next-file", &["ctrl+j"]), ("no-such", &["x"])]),
            false,
        );
        assert_eq!(b.of("next-file"), ["n", "l"]);
        assert_eq!(b.problems.len(), 2);
        let all = b.problems.join("\n");
        assert!(all.contains("keys.no-such"), "{all}");
        assert!(all.contains("\"ctrl+j\""), "{all}");
    }

    #[test]
    fn tells_shift_n_from_n() {
        let b = bindings(&Mine::new(), false);
        assert_eq!(b.owner("shift+n"), Some("next-commit"));
        assert_eq!(b.owner("n"), Some("next-file"));
        assert_eq!(b.hint("next-commit"), " (])");
        assert_eq!(b.label("file-left"), "Shift H");
    }

    #[test]
    fn this_apps_keys_need_ctrl_or_alt() {
        for ok in [
            "ctrl+t",
            "ctrl+shift+tab",
            "alt+left",
            "ctrl+alt+n",
            "ctrl+pagedown",
            "ctrl+f5",
            "alt+1",
        ] {
            assert!(valid_app_key(ok, false), "{ok}");
        }
        for bad in [
            "t",
            "shift+t",
            "tab",
            "ctrl+",
            "ctrl+c",
            "ctrl+v",
            "ctrl+left",
            "ctrl+enter",
            "ctrl+tt",
        ] {
            assert!(!valid_app_key(bad, false), "{bad}");
        }
        assert!(valid_for("new-tab", "ctrl+n", false));
        assert!(!valid_for("new-tab", "n", false));
        assert!(!valid_for("next-file", "ctrl+n", false));
    }

    #[test]
    fn names_keys_with_ctrl_and_alt() {
        assert_eq!(
            app_key_name("tab", false, true, false, true),
            "ctrl+shift+tab"
        );
        assert_eq!(app_key_name("left", false, false, true, false), "alt+left");
        assert_eq!(app_key_name("T", false, true, false, false), "ctrl+t");
    }

    #[test]
    fn draws_keys_with_ctrl_and_alt() {
        assert_eq!(key_caps("ctrl+shift+tab", false), ["Ctrl", "Shift", "Tab"]);
        assert_eq!(key_caps("ctrl+pageup", false), ["Ctrl", "Page Up"]);
        assert_eq!(key_caps("alt+right", false), ["Alt", "→"]);
        assert_eq!(key_caps("+", false), ["+"]);
        assert_eq!(key_caps("ctrl+t", false), ["Ctrl", "T"]);
    }

    #[test]
    fn this_apps_keys_are_listed_after_the_web_uis_and_can_change() {
        let b = bindings(&mine(&[("new-tab", &["ctrl+n"])]), false);
        assert_eq!(b.of("new-tab"), ["ctrl+n"]);
        assert_eq!(b.of("next-tab"), ["ctrl+tab", "ctrl+pagedown"]);
        assert_eq!(b.hint("new-tab"), " (Ctrl N)");
        assert_eq!(b.label("go-back"), "Alt ←");
        assert!(b.problems.is_empty(), "{:?}", b.problems);
        let ids: Vec<&str> = b.keys.iter().map(|(id, _)| *id).collect();
        let web = ids.iter().position(|id| *id == "shortcuts").unwrap();
        assert!(ids.iter().position(|id| *id == "new-tab").unwrap() > web);
        assert!(is_app("close-tab") && !is_app("next-file"));
    }

    #[test]
    fn a_fixed_key_cant_be_one_of_yours() {
        // Ctrl+R loads the changes again.
        let b = bindings(
            &mine(&[("new-tab", &["ctrl+r"]), ("close-tab", &["ctrl+1"])]),
            false,
        );
        assert_eq!(b.of("new-tab"), ["ctrl+t"]);
        assert_eq!(b.of("close-tab"), ["ctrl+w"]);
        assert_eq!(b.problems.len(), 2);
        assert_eq!(fixed_owner("ctrl+r", false).map(|k| k.id), Some("refresh"));
        assert_eq!(fixed_owner("ctrl+9", false).map(|k| k.id), Some("tab"));
        assert!(fixed_owner("ctrl+t", false).is_none());
    }

    #[test]
    fn a_web_key_a_fixed_one_has_shows_the_clash() {
        // `-` zooms out.
        let b = bindings(&mine(&[("next-file", &["n"]), ("review", &["r"])]), false);
        assert!(shares(&b, "next-file").is_empty());
        let b = Bindings {
            keys: vec![("next-file", vec!["-".to_string()])],
            problems: Vec::new(),
            mac: false,
        };
        assert_eq!(shares(&b, "next-file"), ["zoom-out"]);
        assert_eq!(what("zoom-out"), "Zoom out");
    }

    #[test]
    fn a_key_given_twice_counts_once() {
        let b = bindings(&mine(&[("next-file", &["j", "j"])]), false);
        assert_eq!(b.of("next-file"), ["j"]);
    }

    #[test]
    fn a_mac_shows_its_keys_with_its_signs() {
        assert_eq!(key_caps("cmd+t", true), ["⌘", "T"]);
        assert_eq!(key_caps("cmd+shift+t", true), ["⇧", "⌘", "T"]);
        assert_eq!(key_caps("shift+cmd+t", true), ["⇧", "⌘", "T"]);
        assert_eq!(key_caps("ctrl+shift+tab", true), ["⌃", "⇧", "Tab"]);
        assert_eq!(key_caps("alt+left", true), ["⌥", "←"]);
        assert_eq!(key_caps("cmd+}", true), ["⌘", "}"]);
        assert_eq!(key_caps("shift+n", true), ["⇧", "N"]);
        assert_eq!(key_caps("cmd+enter", true), ["⌘", "Enter"]);
        // Off a Mac, as before.
        assert_eq!(key_caps("cmd+t", false), ["Super", "T"]);
        assert_eq!(key_caps("ctrl+shift+tab", false), ["Ctrl", "Shift", "Tab"]);
    }

    #[test]
    fn a_macs_hints_have_cmd() {
        let b = bindings(&Mine::new(), true);
        assert_eq!(b.hint("new-tab"), " (⌘ T)");
        assert_eq!(b.hint("close-tab"), " (⌘ W)");
        assert_eq!(b.label("reopen-tab"), "⇧ ⌘ T");
        assert_eq!(b.label("go-back"), "⌘ [");
        assert_eq!(b.of("next-tab"), ["ctrl+tab", "cmd+}"]);
        assert!(b.problems.is_empty(), "{:?}", b.problems);
        // The keys you type are the same on a Mac.
        assert_eq!(b.hint("next-file"), " (N)");
        let linux = bindings(&Mine::new(), false);
        assert_eq!(linux.hint("new-tab"), " (Ctrl T)");
    }

    #[test]
    fn a_macs_app_keys_take_cmd_ctrl_or_alt() {
        for ok in [
            "cmd+t",
            "cmd+shift+t",
            "shift+cmd+t",
            "cmd+}",
            "cmd+[",
            "ctrl+tab",
            "ctrl+t",
            "alt+t",
            "cmd+alt+n",
            "ctrl+c",
            "ctrl+left",
        ] {
            assert!(valid_app_key(ok, true), "{ok}");
        }
        for bad in [
            "t",
            "shift+t",
            "cmd+",
            "cmd+a",
            "cmd+c",
            "cmd+v",
            "cmd+x",
            "cmd+z",
            "cmd+shift+z",
            "shift+cmd+z",
            "cmd+left",
            "cmd+right",
            "alt+left",
            "alt+right",
            "cmd+backspace",
            "cmd+tab",
            "cmd+enter",
        ] {
            assert!(!valid_app_key(bad, true), "{bad}");
        }
        // Off a Mac, Cmd is Super: the desktop's.
        assert!(!valid_app_key("cmd+t", false));
        assert!(!valid_app_key("ctrl+cmd+t", false));
    }

    #[test]
    fn a_macs_fixed_keys_cant_be_yours() {
        assert_eq!(fixed_owner("cmd+r", true).map(|k| k.id), Some("refresh"));
        assert_eq!(fixed_owner("cmd+,", true).map(|k| k.id), Some("settings"));
        assert_eq!(fixed_owner("cmd+9", true).map(|k| k.id), Some("tab"));
        assert_eq!(fixed_owner("cmd+q", true).map(|k| k.id), Some("quit"));
        assert!(fixed_owner("ctrl+r", true).is_none());
        assert!(fixed_owner("cmd+r", false).is_none());
        assert!(fixed_owner("cmd+q", false).is_none());
        assert!(!valid_for("new-tab", "cmd+r", true));
        assert!(!valid_for("new-tab", "cmd+h", true));
        assert!(valid_for("new-tab", "cmd+n", true));
        assert!(valid_for("new-tab", "ctrl+r", true));
    }

    #[test]
    fn saved_keys_work_as_written_on_either() {
        // A Linux user's Ctrl key is kept on a Mac, and a Mac's own on it.
        let b = bindings(
            &mine(&[("new-tab", &["ctrl+n"]), ("close-tab", &["cmd+e"])]),
            true,
        );
        assert_eq!(b.of("new-tab"), ["ctrl+n"]);
        assert_eq!(b.of("close-tab"), ["cmd+e"]);
        assert!(b.problems.is_empty(), "{:?}", b.problems);
        // Off a Mac, Cmd can't be one: the default stays, and says why.
        let b = bindings(&mine(&[("close-tab", &["cmd+e"])]), false);
        assert_eq!(b.of("close-tab"), ["ctrl+w"]);
        assert_eq!(b.problems.len(), 1);
    }

    #[test]
    fn names_keys_with_cmd() {
        assert_eq!(app_key_name("t", true, false, false, false), "cmd+t");
        assert_eq!(app_key_name("T", true, false, false, true), "cmd+shift+t");
        assert_eq!(app_key_name("}", true, false, false, false), "cmd+}");
        assert_eq!(app_key_name("n", true, false, true, false), "cmd+alt+n");
    }

    #[test]
    fn the_fixed_list_has_a_macs_keys_on_a_mac() {
        let find = |rows: &[(Vec<String>, &str)], what: &str| {
            rows.iter()
                .find(|(_, w)| *w == what)
                .map(|(k, _)| k.join(" "))
        };
        let mac = fixed_rows(true);
        assert_eq!(find(&mac, "Load the changes again").unwrap(), "⌘ R");
        assert_eq!(find(&mac, "Open Settings").unwrap(), "⌘ ,");
        assert_eq!(find(&mac, "Go to that tab").unwrap(), "⌘ 1 – 8");
        assert_eq!(find(&mac, "Go to the last tab").unwrap(), "⌘ 9");
        assert_eq!(
            find(&mac, "On a name in the code: go to where it is defined").unwrap(),
            "⌘ Click"
        );
        assert_eq!(find(&mac, "Quit kopling").unwrap(), "⌘ Q");
        let linux = fixed_rows(false);
        assert_eq!(find(&linux, "Load the changes again").unwrap(), "Ctrl R");
        assert_eq!(
            find(&linux, "Open the nearest file that way").unwrap(),
            "Shift Arrows"
        );
        assert!(find(&linux, "Quit kopling").is_none());
        assert_eq!(linux.len() + 3, mac.len());
    }

    #[test]
    fn a_macs_messages_say_cmd() {
        assert!(app_hold_error(true).contains("Cmd"));
        assert!(app_hold_error(true).contains("⌘ T"));
        assert!(!app_hold_error(false).contains("Cmd"));
        assert!(app_bad_key("⌘ ⏎", true).contains("Cmd, Ctrl or Alt"));
        assert!(app_bad_key("Ctrl X", false).ends_with("with Ctrl or Alt."));
        assert!(held_error(true).starts_with("Cmd"));
        assert!(typing_hint(true).contains("Cmd"));
    }
}
