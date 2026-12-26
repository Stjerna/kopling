//! Every key the app knows: one table of actions, each with its id, what
//! it does and its default keys. The ones you can change are read from
//! `keys` in settings.json (`/api/settings`). The fixed ones come after,
//! as in Settings › Shortcuts.
//!
//! A view does an action with `.on_action` on the tab's root: see
//! `repo/tab.rs`. Keys are written as settings.json writes them, like
//! `shift+n` or `/`.

use std::collections::BTreeMap;

use gpui_kit::*;

/// The key context of a repo's tab. Its keys work anywhere in it.
pub const TAB: &str = "Repo";
/// The key context gpui-component gives a text field. A key you type,
/// like `n` or `/`, does nothing while one has the focus.
pub const TEXT_FIELD: &str = "Input";
/// The key context of a dialog that holds the focus, like Settings. A
/// key you type does nothing there either.
pub const DIALOG: &str = "Dialog";
/// The key context of the whole window, round the tabs and the first
/// page. Keys for tabs, like Ctrl+T, work anywhere in it.
pub const WINDOW: &str = "Kopling";

/// Whether this is a Mac, where Cmd takes Ctrl's place: Cmd+T for a new
/// tab, not Ctrl+T. Only read at the edges: the rest takes `mac` as a
/// plain argument, so the Mac's keys can be tested anywhere.
pub const MAC: bool = cfg!(target_os = "macos");

actions!(
    kopling,
    [
        PickChanges,
        OpenRepo,
        FindFile,
        FindInFile,
        NextFile,
        PreviousFile,
        Review,
        ToggleFilters,
        ToggleHistory,
        ToggleComments,
        ToggleSummary,
        GroupBy,
        GroupByBack,
        ToggleStandard,
        OpenInEditor,
        WholeFile,
        NextCommit,
        PreviousCommit,
        NextStep,
        PreviousStep,
        TickStep,
        FileLeft,
        FileDown,
        FileUp,
        FileRight,
        ScrollDown,
        ScrollUp,
        ArrowPreviousFile,
        ArrowNextFile,
        Shortcuts,
    ]
);

// The fixed ones. Two lists, as one long one is too deep for the macro.
actions!(
    kopling,
    [
        PanLeft,
        PanRight,
        PanUp,
        PanDown,
        ZoomIn,
        ZoomOut,
        Fit,
        PageDown,
        PageUp,
        Top,
        Bottom,
        Close,
        CopyText,
        Refresh,
        FrameTimes,
        OpenSettings,
        CloseUp,
    ]
);

// This app's own, for tabs and the files you viewed: see `tabs` and
// `viewed`.
actions!(
    kopling,
    [
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        ReopenTab,
        GoBack,
        GoForward,
        Quit,
        Hide,
        Minimize,
    ]
);

/// Shows a tab: **Ctrl+1** to **Ctrl+8** that one, **Ctrl+9** the last
/// (Cmd on a Mac).
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = kopling, no_json)]
pub struct PickTab(pub usize);

/// Picks a step of the summary: **1** to **9**, or **0** for the whole
/// change. See `summary::steps`.
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = kopling, no_json)]
pub struct PickStep(pub usize);

/// Whose an action is, and so whether you can change its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One you type, with its id and keys. You can change them.
    Web,
    /// This app's own, like Ctrl+T for a new tab. You can change them
    /// too, to keys with Ctrl or Alt, or Cmd on a Mac.
    App,
    /// Keys you can't change, like the arrows.
    Fixed,
}

/// Where an action's keys work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// In a repo's tab. A key you type does nothing in a text field.
    Tab,
    /// Anywhere in the window, a text field too: Ctrl+T.
    Window,
    /// Anywhere in the window but a text field: Alt+←, which must not
    /// take you away from a comment you write.
    WindowNotTyping,
}

/// One action: its id, what it does, its default keys, and whether you
/// can change them.
pub struct Key {
    pub id: &'static str,
    pub what: &'static str,
    /// The default keys on Linux and Windows. See [`Key::keys_on`].
    pub keys: &'static [&'static str],
    /// The default keys on a Mac, when they differ: Cmd+T for Ctrl+T.
    mac: Option<&'static [&'static str]>,
    pub kind: Kind,
    pub scope: Scope,
    action: fn() -> Box<dyn Action>,
}

impl Key {
    /// Fixed, like the arrows.
    pub fn fixed(&self) -> bool {
        self.kind == Kind::Fixed
    }

    /// The action its keys do: `PickStep(0)` for `all-steps`.
    pub fn action(&self) -> Box<dyn Action> {
        (self.action)()
    }

    /// The default keys, on a Mac or not. Empty for a Mac's own action,
    /// like Quit, elsewhere.
    pub fn keys_on(&self, mac: bool) -> &'static [&'static str] {
        match self.mac {
            Some(keys) if mac => keys,
            _ => self.keys,
        }
    }
}

/// `k`, with other default keys on a Mac.
const fn on_mac(k: Key, keys: &'static [&'static str]) -> Key {
    Key {
        mac: Some(keys),
        ..k
    }
}

const fn key(
    id: &'static str,
    keys: &'static [&'static str],
    what: &'static str,
    action: fn() -> Box<dyn Action>,
) -> Key {
    Key {
        id,
        what,
        keys,
        mac: None,
        kind: Kind::Web,
        scope: Scope::Tab,
        action,
    }
}

const fn fixed(
    id: &'static str,
    keys: &'static [&'static str],
    what: &'static str,
    action: fn() -> Box<dyn Action>,
) -> Key {
    Key {
        kind: Kind::Fixed,
        ..key(id, keys, what, action)
    }
}

/// One of this app's own, which you can change, and where it works.
const fn app(
    id: &'static str,
    keys: &'static [&'static str],
    what: &'static str,
    scope: Scope,
    action: fn() -> Box<dyn Action>,
) -> Key {
    Key {
        kind: Kind::App,
        scope,
        ..key(id, keys, what, action)
    }
}

/// Every action, in the order Settings shows them: the ones you type
/// first, in their order, then this app's own, then the fixed ones. A
/// key two share does the first that a view takes: the arrows scroll an
/// open file, or pan the canvas.
pub const KEYS: &[Key] = &[
    key("pick-changes", &["g"], "Branches and commits", || {
        Box::new(PickChanges)
    }),
    key(
        "open-repo",
        &["o"],
        "Open another repo, here or in a new tab",
        || Box::new(OpenRepo),
    ),
    key("find-file", &["/"], "Find a file on the canvas", || {
        Box::new(FindFile)
    }),
    key(
        "next-file",
        &["n", "l"],
        "Next file in reading order",
        || Box::new(NextFile),
    ),
    key(
        "previous-file",
        &["p", "h"],
        "Previous file in reading order",
        || Box::new(PreviousFile),
    ),
    key(
        "review",
        &["r"],
        "Mark the open file reviewed, or not",
        || Box::new(Review),
    ),
    key(
        "toggle-filters",
        &["f"],
        "Open or close the filters",
        || Box::new(ToggleFilters),
    ),
    key(
        "toggle-history",
        &["u"],
        "Open or close the live history",
        || Box::new(ToggleHistory),
    ),
    key(
        "toggle-comments",
        &["c"],
        "Open or close the comments",
        || Box::new(ToggleComments),
    ),
    key(
        "toggle-summary",
        &["s"],
        "Open or close the agent's summary",
        || Box::new(ToggleSummary),
    ),
    key(
        "group-by",
        &["b"],
        "Step through Flow, Folders and Diff. In the Standard view: Unified or Side by side",
        || Box::new(GroupBy),
    ),
    key(
        "group-by-back",
        &["shift+b"],
        "Step back through Flow, Folders and Diff. In the Standard view: Unified or Side by side",
        || Box::new(GroupByBack),
    ),
    key(
        "toggle-standard",
        &["v"],
        "Switch between the Standard view and the canvas",
        || Box::new(ToggleStandard),
    ),
    key(
        "open-in-editor",
        &["e"],
        "Open the open file in your editor",
        || Box::new(OpenInEditor),
    ),
    key(
        "whole-file",
        &["w"],
        "Show the whole file, or only the changes",
        || Box::new(WholeFile),
    ),
    key("next-commit", &["]", "shift+n"], "Next commit", || {
        Box::new(NextCommit)
    }),
    key(
        "previous-commit",
        &["[", "shift+p"],
        "Previous commit",
        || Box::new(PreviousCommit),
    ),
    key("next-step", &["."], "Next step of the summary", || {
        Box::new(NextStep)
    }),
    key(
        "previous-step",
        &[","],
        "Previous step of the summary",
        || Box::new(PreviousStep),
    ),
    key(
        "tick-step",
        &["shift+r"],
        "Tick the picked step off, or take its tick off",
        || Box::new(TickStep),
    ),
    key(
        "file-left",
        &["shift+h"],
        "Open the nearest file to the left",
        || Box::new(FileLeft),
    ),
    key(
        "file-down",
        &["shift+j"],
        "Open the nearest file below",
        || Box::new(FileDown),
    ),
    key(
        "file-up",
        &["shift+k"],
        "Open the nearest file above",
        || Box::new(FileUp),
    ),
    key(
        "file-right",
        &["shift+l"],
        "Open the nearest file to the right",
        || Box::new(FileRight),
    ),
    key("scroll-down", &["j"], "Scroll the open file down", || {
        Box::new(ScrollDown)
    }),
    key("scroll-up", &["k"], "Scroll the open file up", || {
        Box::new(ScrollUp)
    }),
    key(
        "shortcuts",
        &["?"],
        "Show these shortcuts, in Settings",
        || Box::new(Shortcuts),
    ),
    // This app's own: tabs, as in a browser, and the files you viewed.
    // On a Mac, as Safari and Chrome there: Cmd for Ctrl. Cmd+Shift+]
    // comes as `cmd+}`, as GPUI names it: Shift makes `]` a `}`.
    on_mac(
        app(
            "new-tab",
            &["ctrl+t"],
            "Open a new tab",
            Scope::Window,
            || Box::new(NewTab),
        ),
        &["cmd+t"],
    ),
    on_mac(
        app(
            "close-tab",
            &["ctrl+w"],
            "Close the tab",
            Scope::Window,
            || Box::new(CloseTab),
        ),
        &["cmd+w"],
    ),
    on_mac(
        app(
            "next-tab",
            &["ctrl+tab", "ctrl+pagedown"],
            "Next tab",
            Scope::Window,
            || Box::new(NextTab),
        ),
        &["ctrl+tab", "cmd+}"],
    ),
    on_mac(
        app(
            "previous-tab",
            &["ctrl+shift+tab", "ctrl+pageup"],
            "Previous tab",
            Scope::Window,
            || Box::new(PreviousTab),
        ),
        &["ctrl+shift+tab", "cmd+{"],
    ),
    on_mac(
        app(
            "reopen-tab",
            &["ctrl+shift+t"],
            "Open the tab you closed last again",
            Scope::Window,
            || Box::new(ReopenTab),
        ),
        &["cmd+shift+t"],
    ),
    // Find in the open file, as in a browser or an editor.
    on_mac(
        app(
            "find-in-file",
            &["ctrl+f"],
            "Find text in the open file, like a name. In the Standard view: in every file",
            Scope::Tab,
            || Box::new(FindInFile),
        ),
        &["cmd+f"],
    ),
    // Alt+← moves a word on a Mac: Cmd+[ there, as Safari's Back.
    on_mac(
        app(
            "go-back",
            &["alt+left"],
            "Back to the file you viewed before",
            Scope::WindowNotTyping,
            || Box::new(GoBack),
        ),
        &["cmd+["],
    ),
    on_mac(
        app(
            "go-forward",
            &["alt+right"],
            "Forward to the next file you viewed",
            Scope::WindowNotTyping,
            || Box::new(GoForward),
        ),
        &["cmd+]"],
    ),
    // Close-up. Fixed, as a key you can change must be one you type,
    // or hold Ctrl or Alt.
    fixed(
        "close-up",
        &["z"],
        "Show only the open file's links on the canvas, or all again",
        || Box::new(CloseUp),
    ),
    // Fixed. The arrows scroll the open file first: see `KEYS`.
    fixed(
        "scroll-down",
        &["down"],
        "Scroll the open file down",
        || Box::new(ScrollDown),
    ),
    fixed("scroll-up", &["up"], "Scroll the open file up", || {
        Box::new(ScrollUp)
    }),
    // With a file open, ← and → step through the files; closed, they
    // pan the canvas.
    fixed(
        "previous-file",
        &["left"],
        "Previous file in reading order",
        || Box::new(ArrowPreviousFile),
    ),
    fixed(
        "next-file",
        &["right"],
        "Next file in reading order",
        || Box::new(ArrowNextFile),
    ),
    fixed(
        "page-down",
        &["pagedown", "space"],
        "Scroll the open file a page down",
        || Box::new(PageDown),
    ),
    fixed(
        "page-up",
        &["pageup"],
        "Scroll the open file a page up",
        || Box::new(PageUp),
    ),
    fixed("top", &["home"], "Go to the top of the open file", || {
        Box::new(Top)
    }),
    fixed("bottom", &["end"], "Go to the end of the open file", || {
        Box::new(Bottom)
    }),
    fixed("pan-left", &["left"], "Pan the canvas", || {
        Box::new(PanLeft)
    }),
    fixed("pan-right", &["right"], "Pan the canvas", || {
        Box::new(PanRight)
    }),
    fixed("pan-up", &["up"], "Pan the canvas", || Box::new(PanUp)),
    fixed("pan-down", &["down"], "Pan the canvas", || {
        Box::new(PanDown)
    }),
    fixed("zoom-in", &["+", "="], "Zoom in", || Box::new(ZoomIn)),
    fixed("zoom-out", &["-"], "Zoom out", || Box::new(ZoomOut)),
    fixed(
        "step",
        &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
        "Review only that step of the summary",
        || Box::new(PickStep(1)),
    ),
    fixed(
        "all-steps",
        &["0"],
        "Show every step again, or fit the canvas",
        || Box::new(PickStep(0)),
    ),
    fixed(
        "file-left",
        &["shift+left"],
        "Open the nearest file to the left",
        || Box::new(FileLeft),
    ),
    fixed(
        "file-down",
        &["shift+down"],
        "Open the nearest file below",
        || Box::new(FileDown),
    ),
    fixed(
        "file-up",
        &["shift+up"],
        "Open the nearest file above",
        || Box::new(FileUp),
    ),
    fixed(
        "file-right",
        &["shift+right"],
        "Open the nearest file to the right",
        || Box::new(FileRight),
    ),
    fixed(
        "close",
        &["escape"],
        "Close the open file, panel or dialog",
        || Box::new(Close),
    ),
    // Anywhere but a text field, which copies its own.
    Key {
        scope: Scope::WindowNotTyping,
        ..on_mac(
            fixed("copy", &["ctrl+c"], "Copy the text you selected", || {
                Box::new(CopyText)
            }),
            &["cmd+c"],
        )
    },
    on_mac(
        fixed("refresh", &["ctrl+r"], "Load the changes again", || {
            Box::new(Refresh)
        }),
        &["cmd+r"],
    ),
    fixed(
        "frame-times",
        &["f12"],
        "Print frame times since the last F12",
        || Box::new(FrameTimes),
    ),
    // Anywhere in the window: a start tab opens Settings too.
    Key {
        scope: Scope::Window,
        ..on_mac(
            fixed("settings", &["ctrl+,"], "Open Settings", || {
                Box::new(OpenSettings)
            }),
            &["cmd+,"],
        )
    },
    Key {
        scope: Scope::Window,
        ..on_mac(
            fixed(
                "tab",
                &[
                    "ctrl+1", "ctrl+2", "ctrl+3", "ctrl+4", "ctrl+5", "ctrl+6", "ctrl+7", "ctrl+8",
                    "ctrl+9",
                ],
                "Go to that tab. The 9 goes to the last one",
                || Box::new(PickTab(1)),
            ),
            &[
                "cmd+1", "cmd+2", "cmd+3", "cmd+4", "cmd+5", "cmd+6", "cmd+7", "cmd+8", "cmd+9",
            ],
        )
    },
    // A Mac's own, which a Mac app has in its menu: none elsewhere.
    Key {
        scope: Scope::Window,
        ..on_mac(
            fixed("quit", &[], "Quit kopling", || Box::new(Quit)),
            &["cmd+q"],
        )
    },
    Key {
        scope: Scope::Window,
        ..on_mac(
            fixed("hide", &[], "Hide kopling", || Box::new(Hide)),
            &["cmd+h"],
        )
    },
    Key {
        scope: Scope::Window,
        ..on_mac(
            fixed("minimize", &[], "Minimize the window", || {
                Box::new(Minimize)
            }),
            &["cmd+m"],
        )
    },
];

/// A key as GPUI writes it: `shift+n` is `shift-n`.
fn gpui_key(key: &str) -> String {
    if key == "+" {
        return key.into();
    }
    key.replace('+', "-")
}

/// Whether `key` types a character, like `n`, `N` or `/`. Those don't
/// work while a text field has the focus.
pub fn types(key: &str) -> bool {
    let bare = key.strip_prefix("shift+").unwrap_or(key);
    bare.chars().count() == 1 || bare == "space"
}

/// Whether a key moves something behind a dialog, like an arrow that
/// pans the canvas: it does nothing while a dialog has the keys. Esc,
/// keys with Ctrl or Alt, and F keys still work there.
pub fn moves_view(key: &str) -> bool {
    let mods = ["ctrl+", "alt+", "cmd+", "super+"];
    let f_key =
        key.len() > 1 && key.starts_with('f') && key[1..].chars().all(|c| c.is_ascii_digit());
    key != "escape" && !mods.iter().any(|m| key.contains(m)) && !f_key
}

/// The keys each action has, with `mine` in place of the defaults: the
/// `keys` of settings.json, by action id. A key two changeable actions
/// share goes to the first; a key that can't be one keeps the default.
/// A fixed key you gave a changeable action is that action's alone, so
/// the two don't both run. See `shortcuts::logic`.
///
/// `mac` picks the Mac's defaults, like Cmd+T for Ctrl+T.
pub fn bindings(
    mine: &BTreeMap<String, Vec<String>>,
    mac: bool,
) -> Vec<(&'static Key, Vec<String>)> {
    let yours = crate::shortcuts::logic::bindings(mine, mac);
    KEYS.iter()
        .map(|k| {
            let keys = if k.fixed() {
                k.keys_on(mac)
                    .iter()
                    .filter(|key| yours.owner(key).is_none())
                    .map(|s| s.to_string())
                    .collect()
            } else {
                yours
                    .of(k.id)
                    .iter()
                    .filter(|key| yours.owner(key) == Some(k.id))
                    .cloned()
                    .collect()
            };
            (k, keys)
        })
        .collect()
}

/// Marks the keys this app binds, apart from gpui-component's own, like
/// Backspace and Enter in a text field.
const OURS: KeyBindingMetaIndex = KeyBindingMetaIndex(0x6b6f70);

/// Binds every action to its keys, in place of what this app bound
/// before. `mine` is settings.json's `keys`; empty for the defaults.
/// gpui-component's keys stay: a text field needs them.
pub fn bind(cx: &mut App, mine: &BTreeMap<String, Vec<String>>) {
    let theirs: Vec<KeyBinding> = cx
        .key_bindings()
        .borrow()
        .bindings()
        .filter(|b| b.meta() != Some(OURS))
        .cloned()
        .collect();
    cx.clear_key_bindings();
    cx.bind_keys(theirs);
    let typed = format!("{TAB} && !{TEXT_FIELD} && !{DIALOG}");
    let moves = format!("{TAB} && !{DIALOG}");
    let not_typing = format!("{WINDOW} && !{TEXT_FIELD}");
    // GPUI tries the last binding first, among those that match as well:
    // so in reverse, for the first in `KEYS` to go first.
    let mut all = Vec::new();
    for (k, keys) in bindings(mine, MAC).into_iter().rev() {
        for key in keys {
            let context = match k.scope {
                Scope::Window => WINDOW,
                Scope::WindowNotTyping => not_typing.as_str(),
                Scope::Tab if types(&key) => typed.as_str(),
                Scope::Tab if moves_view(&key) => moves.as_str(),
                Scope::Tab => TAB,
            };
            let context = KeyBindingContextPredicate::parse(context).expect("a valid context");
            // Each digit picks its own step, or tab: `1`, `ctrl+1` or
            // `cmd+1`.
            let digit = key
                .rsplit_once('+')
                .map_or(key.as_str(), |(_, d)| d)
                .parse();
            let action: Box<dyn Action> = match digit {
                Ok(n) if k.id == "step" => Box::new(PickStep(n)),
                Ok(n) if k.id == "tab" => Box::new(PickTab(n)),
                _ => (k.action)(),
            };
            all.push(KeyBinding::load(
                &gpui_key(&key),
                action,
                Some(std::rc::Rc::new(context)),
                false,
                None,
                cx,
            ));
        }
    }
    cx.bind_keys(
        all.into_iter()
            .filter_map(Result::ok)
            .map(|b| b.with_meta(OURS)),
    );
    // The Mac's menu bar shows the keys bound now.
    crate::menu_bar::set(cx, mine);
}

/// How a key looks on screen: `shift+n` as `Shift N`, `ctrl+tab` as
/// `Ctrl Tab`, and on a Mac `cmd+t` as `⌘ T`.
pub fn caps(key: &str, mac: bool) -> String {
    crate::shortcuts::logic::key_caps(key, mac).join(" ")
}

/// A listener for `.on_action` that hands the action to `view`.
pub fn on<A: Action, V: 'static>(
    view: &Entity<V>,
    f: impl Fn(&mut V, &A, &mut Window, &mut Context<V>) + 'static,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    let view = view.downgrade();
    move |action, window, cx| {
        let _ = view.update(cx, |view, cx| f(view, action, window, cx));
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings GPUI's own `test` macro.
    use super::{
        BTreeMap, KEYS, Kind, TAB, TEXT_FIELD, WINDOW, bindings, caps, gpui_key, moves_view, types,
    };

    #[test]
    fn every_fixed_action_has_an_id_and_keys() {
        for k in KEYS {
            let keys = !k.keys_on(false).is_empty() || !k.keys_on(true).is_empty();
            assert!(!k.id.is_empty() && keys && !k.what.is_empty(), "{}", k.id);
        }
    }

    #[test]
    fn typed_keys_are_letters_and_signs() {
        for key in ["n", "shift+n", "/", "?", "]", "0", "space"] {
            assert!(types(key), "{key}");
        }
        for key in ["escape", "left", "pagedown", "ctrl+r", "f12"] {
            assert!(!types(key), "{key}");
        }
    }

    #[test]
    fn arrows_do_nothing_behind_a_dialog() {
        for key in ["left", "shift+down", "pageup", "home", "space"] {
            assert!(moves_view(key), "{key}");
        }
        for key in ["escape", "ctrl+r", "ctrl+,", "f12"] {
            assert!(!moves_view(key), "{key}");
        }
    }

    #[test]
    fn a_typed_key_does_nothing_in_a_text_field() {
        use gpui_kit::{KeyBindingContextPredicate, KeyContext};
        let typed = KeyBindingContextPredicate::parse(&format!("{TAB} && !{TEXT_FIELD}")).unwrap();
        let fixed = KeyBindingContextPredicate::parse(TAB).unwrap();
        let tab = KeyContext::parse(TAB).unwrap();
        let field = KeyContext::parse(TEXT_FIELD).unwrap();
        let dialog = KeyContext::parse("Dialog").unwrap();
        assert!(typed.depth_of(std::slice::from_ref(&tab)).is_some());
        assert!(typed.depth_of(&[tab.clone(), dialog.clone()]).is_some());
        assert!(
            typed
                .depth_of(&[tab.clone(), dialog, field.clone()])
                .is_none()
        );
        // Esc and the arrows still work there.
        assert!(fixed.depth_of(&[tab, field]).is_some());
    }

    #[test]
    fn keys_are_written_as_gpui_writes_them() {
        assert_eq!(gpui_key("shift+n"), "shift-n");
        assert_eq!(gpui_key("ctrl+r"), "ctrl-r");
        assert_eq!(gpui_key("ctrl+shift+tab"), "ctrl-shift-tab");
        assert_eq!(gpui_key("+"), "+");
        assert_eq!(gpui_key("-"), "-");
    }

    #[test]
    fn your_keys_replace_the_defaults_of_changeable_actions_only() {
        let mine = BTreeMap::from([
            ("next-file".to_string(), vec!["m".to_string()]),
            ("close".to_string(), vec!["q".to_string()]),
        ]);
        let all = bindings(&mine, false);
        let of = |id: &str| {
            all.iter()
                .filter(|(k, _)| k.id == id)
                .map(|(_, keys)| keys.clone())
                .collect::<Vec<_>>()
        };
        // Its fixed key, →, stays.
        assert_eq!(
            of("next-file"),
            [vec!["m".to_string()], vec!["right".to_string()]]
        );
        assert_eq!(of("close"), [vec!["escape".to_string()]]);
    }

    #[test]
    fn a_shared_key_is_bound_for_the_first_action_only() {
        let mine = BTreeMap::from([("next-file".to_string(), vec!["j".to_string()])]);
        let all = bindings(&mine, false);
        let of = |id: &str| {
            all.iter()
                .find(|(k, _)| k.id == id && !k.fixed())
                .map(|(_, keys)| keys.clone())
                .unwrap()
        };
        assert_eq!(of("next-file"), ["j"]);
        assert!(of("scroll-down").is_empty());
    }

    #[test]
    fn keys_show_as_caps() {
        assert_eq!(caps("shift+n", false), "Shift N");
        assert_eq!(caps("escape", false), "Esc");
        assert_eq!(caps("?", false), "?");
        assert_eq!(caps("f12", false), "F12");
        assert_eq!(caps("ctrl+r", false), "Ctrl R");
        assert_eq!(caps("ctrl+shift+tab", false), "Ctrl Shift Tab");
        assert_eq!(caps("ctrl+pagedown", false), "Ctrl Page Down");
        assert_eq!(caps("alt+left", false), "Alt ←");
    }

    #[test]
    fn a_fixed_key_you_gave_an_action_is_that_actions_alone() {
        let mine = BTreeMap::from([("next-file".to_string(), vec!["+".to_string()])]);
        let all = bindings(&mine, false);
        let zoom = all.iter().find(|(k, _)| k.id == "zoom-in").unwrap();
        assert_eq!(zoom.1, ["="]);
        let mine = BTreeMap::from([("new-tab".to_string(), vec!["ctrl+n".to_string()])]);
        let all = bindings(&mine, false);
        let new = all.iter().find(|(k, _)| k.id == "new-tab").unwrap();
        assert_eq!(new.1, ["ctrl+n"]);
    }

    #[test]
    fn tab_keys_work_in_a_text_field_and_back_does_not() {
        use gpui_kit::{KeyBindingContextPredicate, KeyContext};
        let anywhere = KeyBindingContextPredicate::parse(WINDOW).unwrap();
        let not_typing =
            KeyBindingContextPredicate::parse(&format!("{WINDOW} && !{TEXT_FIELD}")).unwrap();
        let window = KeyContext::parse(WINDOW).unwrap();
        let tab = KeyContext::parse(TAB).unwrap();
        let field = KeyContext::parse(TEXT_FIELD).unwrap();
        let typing = [window.clone(), tab.clone(), field];
        assert!(anywhere.depth_of(&typing).is_some());
        assert!(not_typing.depth_of(&typing).is_none());
        assert!(not_typing.depth_of(&[window, tab]).is_some());
    }

    /// The default keys of `id`, on a Mac or not.
    fn defaults(id: &str, mac: bool) -> Vec<String> {
        bindings(&BTreeMap::new(), mac)
            .into_iter()
            .filter(|(k, _)| k.id == id && k.kind != Kind::Web)
            .flat_map(|(_, keys)| keys)
            .collect()
    }

    #[test]
    fn a_mac_has_cmd_where_linux_has_ctrl() {
        let mac = [
            ("new-tab", &["cmd+t"][..]),
            ("close-tab", &["cmd+w"]),
            ("reopen-tab", &["cmd+shift+t"]),
            ("next-tab", &["ctrl+tab", "cmd+}"]),
            ("previous-tab", &["ctrl+shift+tab", "cmd+{"]),
            ("go-back", &["cmd+["]),
            ("go-forward", &["cmd+]"]),
            ("refresh", &["cmd+r"]),
            ("settings", &["cmd+,"]),
            ("quit", &["cmd+q"]),
            ("hide", &["cmd+h"]),
            ("minimize", &["cmd+m"]),
        ];
        for (id, keys) in mac {
            assert_eq!(defaults(id, true), keys, "{id}");
        }
        let tabs = defaults("tab", true);
        assert_eq!(tabs.first().map(String::as_str), Some("cmd+1"));
        assert_eq!(tabs.last().map(String::as_str), Some("cmd+9"));
    }

    #[test]
    fn linux_keeps_its_keys() {
        let linux = [
            ("new-tab", &["ctrl+t"][..]),
            ("close-tab", &["ctrl+w"]),
            ("reopen-tab", &["ctrl+shift+t"]),
            ("next-tab", &["ctrl+tab", "ctrl+pagedown"]),
            ("previous-tab", &["ctrl+shift+tab", "ctrl+pageup"]),
            ("go-back", &["alt+left"]),
            ("go-forward", &["alt+right"]),
            ("refresh", &["ctrl+r"]),
            ("settings", &["ctrl+,"]),
            ("quit", &[]),
            ("hide", &[]),
            ("minimize", &[]),
        ];
        for (id, keys) in linux {
            assert_eq!(defaults(id, false), keys, "{id}");
        }
        assert_eq!(
            defaults("tab", false).last().map(String::as_str),
            Some("ctrl+9")
        );
    }

    #[test]
    fn gpui_reads_the_macs_keys() {
        use gpui_kit::{Keystroke, OperatingSystem};
        let parse = |key: &str| Keystroke::parse_with_os(&gpui_key(key), OperatingSystem::Mac);
        for key in [
            "cmd+t",
            "cmd+shift+t",
            "cmd+}",
            "cmd+[",
            "cmd+,",
            "cmd+9",
            "cmd+q",
        ] {
            let k = parse(key).unwrap_or_else(|_| panic!("{key}"));
            assert!(k.modifiers.platform && !k.modifiers.control, "{key}");
        }
        let k = parse("cmd+shift+t").unwrap();
        assert!(k.modifiers.shift);
        assert_eq!(k.key, "t");
        assert_eq!(parse("cmd+}").unwrap().key, "}");
    }

    #[test]
    fn mac_keys_show_with_the_macs_signs() {
        assert_eq!(caps("cmd+t", true), "⌘ T");
        assert_eq!(caps("cmd+shift+t", true), "⇧ ⌘ T");
        assert_eq!(caps("ctrl+tab", true), "⌃ Tab");
        assert_eq!(caps("cmd+[", true), "⌘ [");
        assert_eq!(caps("cmd+t", false), "Super T");
    }

    #[test]
    fn the_macs_keys_still_work_behind_a_dialog() {
        for key in ["cmd+r", "cmd+,", "cmd+["] {
            assert!(!moves_view(key) && !types(key), "{key}");
        }
    }
}
