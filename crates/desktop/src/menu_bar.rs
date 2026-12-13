//! The Mac's menu bar: kopling, File, Edit, View, Window and Help, as a
//! Mac app has them. Only on a Mac; elsewhere the ☰ menu (`menu`) is all.
//!
//! A row runs an action the app has already, from `keys::KEYS` by its
//! id, so the menu and the keys can't drift apart. GPUI shows the row's
//! key from the keymap and grays the row out where nothing takes the
//! action, like Refresh with no repo open.
//!
//! A key with no Cmd, Ctrl or Alt, like `/` for Find a file, doesn't
//! show: the menu would take it as you type in a text field. Those rows
//! run [`FromMenu`], which no key has, and which the window's root
//! hands on as the action itself.
//!
//! [`set`] runs again each time the keys change (`keys::bind`), for the
//! menu to show the keys you picked in Settings.

use std::collections::BTreeMap;

use gpui_kit::component::input;
use gpui_kit::*;

use crate::app::Kopling;
use crate::keys::{self, KEYS};

actions!(kopling, [HideOthers, ShowAll, Zoom, OpenAbout]);

/// Runs the action of `KEYS`' row with this id: a menu row whose key
/// the menu mustn't show.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = kopling, no_json)]
pub struct FromMenu(pub &'static str);

/// One row of a menu, before it is GPUI's.
pub enum Row {
    /// An action of `KEYS`, by id, with its keys.
    Key(&'static str, &'static str),
    /// An action no key has, or the Mac's own, like Copy.
    Other(&'static str, fn() -> Box<dyn Action>, Option<OsAction>),
    Separator,
    /// The Mac's Services menu.
    Services,
    /// Grayed-out text, like the version.
    Note(&'static str),
}

use Row::{Key, Note, Other, Separator, Services};

/// The menus, with their rows. A menu called "Window" lists the windows
/// too, and one called "Help" gets the Mac's search box.
pub fn layout() -> Vec<(&'static str, Vec<Row>)> {
    vec![
        (
            "kopling",
            vec![
                Other("About kopling", || Box::new(OpenAbout), None),
                Note(crate::settings::about::VERSION),
                Separator,
                Key("Settings…", "settings"),
                Other(
                    "Check for Updates…",
                    || Box::new(crate::control::UpdateKopling),
                    None,
                ),
                Separator,
                Services,
                Separator,
                Key("Hide kopling", "hide"),
                Other("Hide Others", || Box::new(HideOthers), None),
                Other("Show All", || Box::new(ShowAll), None),
                Separator,
                Key("Quit kopling", "quit"),
            ],
        ),
        (
            "File",
            vec![
                Key("New Tab", "new-tab"),
                Key("Open Repo…", "open-repo"),
                Separator,
                Key("Close Tab", "close-tab"),
                Key("Reopen Closed Tab", "reopen-tab"),
            ],
        ),
        (
            "Edit",
            vec![
                Other("Undo", || Box::new(input::Undo), Some(OsAction::Undo)),
                Other("Redo", || Box::new(input::Redo), Some(OsAction::Redo)),
                Separator,
                Other("Cut", || Box::new(input::Cut), Some(OsAction::Cut)),
                // In a text field its own; elsewhere the text you
                // selected, as Cmd+C: see `actions`.
                Other("Copy", || Box::new(input::Copy), Some(OsAction::Copy)),
                Other("Paste", || Box::new(input::Paste), Some(OsAction::Paste)),
                Other(
                    "Select All",
                    || Box::new(input::SelectAll),
                    Some(OsAction::SelectAll),
                ),
                Separator,
                Key("Find a File…", "find-file"),
                Key("Find in File…", "find-in-file"),
            ],
        ),
        (
            "View",
            vec![
                Key("Filters", "toggle-filters"),
                Key("Group By", "group-by"),
                Separator,
                Key("Zoom In", "zoom-in"),
                Key("Zoom Out", "zoom-out"),
                Key("Fit the Canvas", "all-steps"),
                Separator,
                Key("Back", "go-back"),
                Key("Forward", "go-forward"),
                Separator,
                Key("Refresh", "refresh"),
            ],
        ),
        (
            "Window",
            vec![
                Key("Minimize", "minimize"),
                Other("Zoom", || Box::new(Zoom), None),
                Separator,
                Other("Show kopling", || Box::new(crate::life::ShowKopling), None),
                Separator,
                Key("Show Next Tab", "next-tab"),
                Key("Show Previous Tab", "previous-tab"),
            ],
        ),
        (
            "Help",
            vec![
                Key("Keyboard Shortcuts", "shortcuts"),
                Other(
                    "Take the Tour",
                    || Box::new(crate::tutorial::StartTour(1)),
                    None,
                ),
                Separator,
                Other("Open Logs", || Box::new(crate::control::OpenLogs), None),
            ],
        ),
    ]
}

/// Whether the menu may show `key`: only with Cmd, Ctrl or Alt.
pub fn shows(key: &str) -> bool {
    ["cmd+", "ctrl+", "alt+", "super+"]
        .iter()
        .any(|m| key.contains(m))
}

/// Whether the row for `id` runs its action itself, so its key shows:
/// when each of its keys may show, or it has none. `mine` is
/// settings.json's `keys`.
pub fn runs_itself(id: &str, mine: &BTreeMap<String, Vec<String>>, mac: bool) -> bool {
    keys::bindings(mine, mac)
        .iter()
        .find(|(k, _)| k.id == id)
        .is_some_and(|(_, keys)| keys.iter().all(|k| shows(k)))
}

/// GPUI's menus, with the keys `mine` gives.
pub fn menus(mine: &BTreeMap<String, Vec<String>>, mac: bool) -> Vec<Menu> {
    let action = |name: &str, action: Box<dyn Action>, os_action| MenuItem::Action {
        name: name.to_string().into(),
        action,
        os_action,
        checked: false,
        disabled: false,
    };
    layout()
        .into_iter()
        .map(|(name, rows)| {
            Menu::new(name).items(rows.into_iter().filter_map(|row| match row {
                Key(label, id) => {
                    let k = KEYS.iter().find(|k| k.id == id)?;
                    Some(if runs_itself(id, mine, mac) {
                        action(label, k.action(), None)
                    } else {
                        MenuItem::action(label, FromMenu(k.id))
                    })
                }
                Other(label, make, os) => Some(action(label, make(), os)),
                Separator => Some(MenuItem::separator()),
                Services => Some(MenuItem::os_submenu("Services", SystemMenuType::Services)),
                Note(label) => Some(MenuItem::Action {
                    name: label.into(),
                    action: Box::new(OpenAbout),
                    os_action: None,
                    checked: false,
                    disabled: true,
                }),
            }))
        })
        .collect()
}

/// Puts the menus in the Mac's menu bar, with the keys bound now. Does
/// nothing elsewhere.
pub fn set(cx: &mut App, mine: &BTreeMap<String, Vec<String>>) {
    if keys::MAC {
        cx.set_menus(menus(mine, true));
    }
}

/// The menu's own actions for the window, on its root. Those that work
/// with no window, like Hide Others, are the app's: see `life::init`.
pub fn actions(el: Div, cx: &mut Context<Kopling>) -> Div {
    el.on_action(cx.listener(|_, e: &FromMenu, window, cx| {
        if let Some(k) = KEYS.iter().find(|k| k.id == e.0) {
            window.dispatch_action(k.action(), cx);
        }
    }))
    .on_action(cx.listener(|_, _: &Zoom, window, _| window.zoom_window()))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's `test` would come with it, in `#[test]`'s
    // place.
    use std::collections::BTreeMap;

    use super::{KEYS, Row, layout, menus, runs_itself};

    fn ids() -> Vec<&'static str> {
        layout()
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .filter_map(|row| match row {
                Row::Key(_, id) => Some(id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_row_is_an_action_the_keys_have() {
        for id in ids() {
            assert!(KEYS.iter().any(|k| k.id == id), "no key `{id}`");
        }
    }

    #[test]
    fn a_key_you_type_does_not_show() {
        let none = BTreeMap::new();
        assert!(runs_itself("new-tab", &none, true));
        assert!(runs_itself("quit", &none, true));
        assert!(runs_itself("refresh", &none, true));
        assert!(!runs_itself("find-file", &none, true));
        assert!(!runs_itself("zoom-in", &none, true));
        assert!(!runs_itself("shortcuts", &none, true));
    }

    #[test]
    fn the_keys_you_pick_show_or_not_as_the_defaults() {
        // This app's own take keys with Cmd, Ctrl or Alt only: they show.
        let mine = BTreeMap::from([("new-tab".to_string(), vec!["cmd+n".to_string()])]);
        assert!(runs_itself("new-tab", &mine, true));
        // The ones you type take a key with no modifier: they never show.
        let mine = BTreeMap::from([("find-file".to_string(), vec!["k".to_string()])]);
        assert!(!runs_itself("find-file", &mine, true));
        // One that can't be a shortcut keeps its default.
        let mine = BTreeMap::from([("find-file".to_string(), vec!["cmd+k".to_string()])]);
        assert!(!runs_itself("find-file", &mine, true));
    }

    #[test]
    fn has_the_mac_menus() {
        let names: Vec<_> = menus(&BTreeMap::new(), true)
            .into_iter()
            .map(|m| m.name.to_string())
            .collect();
        assert_eq!(names, ["kopling", "File", "Edit", "View", "Window", "Help"]);
    }
}
