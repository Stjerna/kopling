//! kopling's icon in the Mac's menu bar, on the right, as long as the
//! app runs: with no window too (see `life`). Its menu says whether the
//! server runs, and on which port, lists the tabs, and shows the window,
//! Settings or the logs, restarts or stops the server, or quits.
//!
//! The icon is `icon/glyph.png`, which `dev/glyph.py` draws from the
//! app's icon. A dot joins it (`glyph-dot.png`) when a notification
//! comes while you're in another app, until you open the menu or come
//! back.
//!
//! GPUI has no API for it, so the Mac part talks to AppKit itself. The
//! menu is built each time it opens, from [`snapshot`]: what it shows,
//! [`lines`], has no AppKit in it and is tested. Elsewhere, nothing.

use gpui_kit::*;

use crate::control::{OpenLogs, RestartServer, StartServer, StopServer};
use crate::keys::OpenSettings;
use crate::life::{self, Known};
use crate::server::Server;

/// What a row of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Show,
    /// Shows tab `i`.
    Tab(usize),
    Settings,
    /// Restarts the server, or starts it when none runs.
    Restart,
    /// Stops the server: the window asks first.
    Stop,
    Logs,
    CopyVersions,
    Quit,
}

/// The tabs' tags start here: tab `i` is `TABS + i`.
const TABS: isize = 100;

impl Command {
    /// The menu item's tag, which brings it back in [`Command::of_tag`].
    pub fn tag(self) -> isize {
        match self {
            Command::Show => 1,
            Command::Settings => 2,
            Command::Restart => 3,
            Command::Logs => 4,
            Command::CopyVersions => 5,
            Command::Quit => 6,
            Command::Stop => 7,
            Command::Tab(i) => TABS + i as isize,
        }
    }

    pub fn of_tag(tag: isize) -> Option<Command> {
        Some(match tag {
            1 => Command::Show,
            2 => Command::Settings,
            3 => Command::Restart,
            4 => Command::Logs,
            5 => Command::CopyVersions,
            6 => Command::Quit,
            7 => Command::Stop,
            t if t >= TABS => Command::Tab((t - TABS) as usize),
            _ => return None,
        })
    }
}

/// What the menu shows, read when it opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub server: Known,
    /// This app's version.
    pub app: String,
    /// Each tab's name, and whether it is the one in front. Empty with no
    /// window.
    pub tabs: Vec<(String, bool)>,
}

/// One line of the menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Row(Row),
    Separator,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub title: String,
    /// None: a line to read, grayed out.
    pub does: Option<Command>,
    /// Its key, with Cmd, shown on the right: only shown, as the menu
    /// bar's own menus have the keys.
    pub key: &'static str,
    /// A check mark: the tab in front.
    pub checked: bool,
    /// The app's icon before it: the first row.
    pub icon: bool,
}

fn row(title: impl Into<String>, does: Option<Command>) -> Line {
    Line::Row(Row {
        title: title.into(),
        does,
        ..Row::default()
    })
}

fn keyed(title: &str, does: Command, key: &'static str) -> Line {
    Line::Row(Row {
        title: title.into(),
        does: Some(does),
        key,
        ..Row::default()
    })
}

/// The menu's lines, for `s`.
pub fn lines(s: &Snapshot) -> Vec<Line> {
    let mut out = vec![Line::Row(Row {
        title: "kopling".into(),
        does: Some(Command::Show),
        icon: true,
        ..Row::default()
    })];
    let (state, running) = match &s.server {
        Known::Looking => ("🟡 Looking for the server…".to_string(), false),
        Known::Running { port, .. } => (format!("🟢 Running on port {port}"), true),
        Known::Stopped => ("🔴 Server stopped".to_string(), false),
    };
    out.push(row(state, None));
    out.push(Line::Separator);
    out.push(row(format!("App  {} (open beta)", s.app), None));
    if let Known::Running { version, .. } = &s.server
        && !version.is_empty()
    {
        out.push(row(format!("Server  {version}"), None));
    }
    out.push(row("Copy Versions", Some(Command::CopyVersions)));
    if !s.tabs.is_empty() {
        out.push(Line::Separator);
        out.push(row("Tabs", None));
        for (i, (name, front)) in s.tabs.iter().enumerate() {
            out.push(Line::Row(Row {
                title: name.clone(),
                does: Some(Command::Tab(i)),
                checked: *front,
                ..Row::default()
            }));
        }
    }
    out.push(Line::Separator);
    out.push(row("Show kopling", Some(Command::Show)));
    out.push(keyed("Settings…", Command::Settings, ","));
    let restart = if running {
        "Restart Server"
    } else {
        "Start Server"
    };
    out.push(row(restart, Some(Command::Restart)));
    if running {
        out.push(row("Stop Server…", Some(Command::Stop)));
    }
    out.push(row("Open Logs", Some(Command::Logs)));
    out.push(Line::Separator);
    out.push(keyed("Quit kopling", Command::Quit, "q"));
    out
}

/// What the menu shows now.
pub fn snapshot(cx: &mut App) -> Snapshot {
    let server = cx.global::<Known>().clone();
    let tabs = match life::kopling(cx) {
        Some((_, app)) => {
            let app = app.read(cx);
            app.tabs
                .iter()
                .enumerate()
                .map(|(i, page)| (page.name(cx).to_string(), i == app.active))
                .collect()
        }
        None => Vec::new(),
    };
    Snapshot {
        server,
        app: env!("CARGO_PKG_VERSION").to_string(),
        tabs,
    }
}

/// The versions, as Copy Versions copies them.
pub fn versions(s: &Snapshot) -> String {
    let server = match &s.server {
        Known::Running { version, .. } if !version.is_empty() => version.as_str(),
        _ => "not running",
    };
    format!("kopling app {}\nkopling server {server}", s.app)
}

/// Does what a row asks.
pub fn run(command: Command, cx: &mut App) {
    match command {
        Command::Show => life::show(cx),
        Command::Tab(i) => {
            life::show(cx);
            life::with_kopling(cx, |this, window, cx| {
                if i < this.tabs.len() {
                    this.select(i, window, cx);
                }
            });
        }
        Command::Settings => life::show_and(Box::new(OpenSettings), cx),
        Command::Logs => life::show_and(Box::new(OpenLogs), cx),
        // Other windows and agents use it too, so the window asks first.
        Command::Stop => life::show_and(Box::new(StopServer), cx),
        Command::Restart => {
            let running = matches!(cx.global::<Known>(), Known::Running { .. });
            // The window's own, which shows how it goes.
            let action: Box<dyn Action> = if running {
                Box::new(RestartServer)
            } else {
                Box::new(StartServer)
            };
            if let Some((handle, _)) = life::kopling(cx) {
                let _ = handle.update(cx, |_, window, cx| window.dispatch_action(action, cx));
            } else {
                // No window: in the background. The app hears of the
                // server as it comes up.
                cx.background_spawn(async move {
                    let done = if running {
                        Server::restart()
                    } else {
                        Server::connect().map(|_| ())
                    };
                    if let Err(e) = done {
                        kopling_log::error!("menu bar: the server didn't start: {e:#}");
                    }
                })
                .detach();
            }
        }
        Command::CopyVersions => {
            let text = versions(&snapshot(cx));
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        Command::Quit => cx.quit(),
    }
}

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::{back, badge, start, unseen};

/// Puts the icon in the menu bar. Only on a Mac.
#[cfg(not(target_os = "macos"))]
pub fn start(_: &mut App) {}

/// A notification came: the dot shows. Only on a Mac.
#[cfg(not(target_os = "macos"))]
pub fn unseen(_: &mut App) {}

/// You came back to the app: the dot goes. Only on a Mac.
#[cfg(not(target_os = "macos"))]
pub fn back() {}

/// The red count on the Dock icon: how many notifications are unread.
/// None takes it away. Only on a Mac.
#[cfg(not(target_os = "macos"))]
pub fn badge(_: Option<String>) {}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's prelude has a `test` of its own.
    use super::{Command, Known, Line, Snapshot, lines, versions};

    fn titles(s: &Snapshot) -> Vec<String> {
        lines(s)
            .into_iter()
            .map(|l| match l {
                Line::Row(r) => r.title,
                Line::Separator => "—".into(),
            })
            .collect()
    }

    #[test]
    fn a_tag_brings_its_command_back() {
        for c in [
            Command::Show,
            Command::Tab(0),
            Command::Tab(7),
            Command::Settings,
            Command::Restart,
            Command::Stop,
            Command::Logs,
            Command::CopyVersions,
            Command::Quit,
        ] {
            assert_eq!(Command::of_tag(c.tag()), Some(c));
        }
        assert_eq!(Command::of_tag(0), None);
    }

    #[test]
    fn says_where_the_server_runs_and_lists_the_tabs() {
        let s = Snapshot {
            server: Known::Running {
                port: 4747,
                version: "0.27.0".into(),
            },
            app: "0.27.0".into(),
            tabs: vec![("web".into(), false), ("api".into(), true)],
        };
        let t = titles(&s);
        assert!(t.contains(&"🟢 Running on port 4747".to_string()));
        assert!(t.contains(&"Server  0.27.0".to_string()));
        assert!(t.contains(&"Restart Server".to_string()));
        assert!(t.contains(&"Stop Server…".to_string()));
        let Some(Line::Row(api)) = lines(&s)
            .into_iter()
            .find(|l| matches!(l, Line::Row(r) if r.title == "api"))
        else {
            panic!("no api tab");
        };
        assert!(api.checked);
        assert_eq!(api.does, Some(Command::Tab(1)));
        assert_eq!(t.last().unwrap(), "Quit kopling");
    }

    #[test]
    fn with_no_server_and_no_window_it_offers_to_start_one() {
        let s = Snapshot {
            server: Known::Stopped,
            app: "0.27.0".into(),
            tabs: Vec::new(),
        };
        let t = titles(&s);
        assert!(t.contains(&"🔴 Server stopped".to_string()));
        assert!(t.contains(&"Start Server".to_string()));
        assert!(!t.contains(&"Stop Server…".to_string()));
        assert!(!t.contains(&"Tabs".to_string()));
        assert!(!t.iter().any(|t| t.starts_with("Server ")));
        assert_eq!(
            versions(&s),
            "kopling app 0.27.0\nkopling server not running"
        );
    }
}
