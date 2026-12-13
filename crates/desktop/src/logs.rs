//! The logs, in the app: **Open Logs** in Settings › About opens a dialog with
//! the app's log (`desktop.log`), the server's (`server.log`) or the one
//! the agents' MCP servers share (`mcp.log`), newest
//! line first. Errors in red, warnings in yellow. **Show in folder** is
//! there for when the files themselves are needed, like for a bug report.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::Kopling;
use crate::control::{Look, button};
use crate::theme::Palette;
use crate::widgets::{self, OnClick};

/// The most of a log that is read: its end, where the newest lines are.
const MAX_BYTES: u64 = 256 * 1024;

/// Which log the dialog shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Which {
    #[default]
    App,
    Server,
    Agents,
}

impl Which {
    const ALL: [Which; 3] = [Which::App, Which::Server, Which::Agents];

    fn label(self) -> &'static str {
        match self {
            Which::App => "App",
            Which::Server => "Server",
            Which::Agents => "Agents",
        }
    }

    /// The log's name, as `kopling_log::path` takes it.
    fn name(self) -> &'static str {
        match self {
            Which::App => "desktop",
            Which::Server => "server",
            Which::Agents => "mcp",
        }
    }
}

/// The app's part: whether the dialog is open, and what it shows.
#[derive(Default)]
pub struct State {
    pub open: bool,
    pub which: Which,
    /// The log's lines, newest first.
    pub lines: Vec<String>,
    pub path: Option<PathBuf>,
}

/// The lines of `which`, newest first, and where it is.
fn load(which: Which) -> (Vec<String>, Option<PathBuf>) {
    let Some(path) = kopling_log::path(which.name()) else {
        return (Vec::new(), None);
    };
    let text = tail(&path).unwrap_or_default();
    (newest_first(&text), Some(path))
}

/// The end of the file at `path`: at most [`MAX_BYTES`], from the start
/// of a line.
fn tail(path: &std::path::Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let from = len.saturating_sub(MAX_BYTES);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(match (from > 0, text.find('\n')) {
        // The first line was cut: leave it out.
        (true, Some(end)) => text[end + 1..].to_string(),
        _ => text,
    })
}

/// `text`'s lines, newest first, without blank lines or colour codes.
pub fn newest_first(text: &str) -> Vec<String> {
    text.lines()
        .rev()
        .map(strip_colours)
        .filter(|line| !line.trim().is_empty())
        .collect()
}

/// `line` without terminal colour codes like `ESC[31m`, which logs from
/// before kopling left them out of files still have.
fn strip_colours(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // ESC [ ... a letter.
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// How bad a line is, from the level `tracing` writes after the time.
#[derive(Debug, PartialEq, Eq)]
enum Level {
    Error,
    Warn,
    Other,
}

fn level(line: &str) -> Level {
    match line.split_whitespace().nth(1) {
        Some("ERROR") => Level::Error,
        Some("WARN") => Level::Warn,
        _ => Level::Other,
    }
}

impl Kopling {
    /// Opens the dialog on the app's log.
    pub fn open_logs(&mut self, cx: &mut Context<Self>) {
        self.logs.open = true;
        self.show_log(self.logs.which, cx);
    }

    /// Shows `which`, read again.
    fn show_log(&mut self, which: Which, cx: &mut Context<Self>) {
        let (lines, path) = load(which);
        self.logs.which = which;
        self.logs.lines = lines;
        self.logs.path = path;
        cx.notify();
    }

    fn close_logs(&mut self, cx: &mut Context<Self>) {
        self.logs.open = false;
        self.logs.lines = Vec::new();
        cx.notify();
    }
}

/// Esc closes the dialog, before anything else, while it is open.
pub fn actions(el: Div, open: bool, cx: &mut Context<Kopling>) -> Div {
    el.when(open, |el| {
        el.capture_action(cx.listener(|this, _: &crate::keys::Close, _, cx| {
            this.close_logs(cx);
            cx.stop_propagation();
        }))
    })
}

/// The dialog, while it is open.
pub fn dialog(
    app: &Entity<Kopling>,
    state: &State,
    pal: Palette,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    if !state.open {
        return None;
    }
    let close: OnClick = {
        let app = app.clone();
        Box::new(move |_, cx| app.update(cx, |a, cx| a.close_logs(cx)))
    };
    let tall = (window.viewport_size().height.as_f32() * 0.8).min(760.0) - 110.0;
    let on = Which::ALL
        .iter()
        .position(|w| *w == state.which)
        .unwrap_or(0);
    let labels: Vec<&'static str> = Which::ALL.iter().map(|w| w.label()).collect();
    let pick = app.clone();
    let refresh = app.clone();
    let which = state.which;
    let folder = state.path.clone();
    let bar = div()
        .px_4()
        .pt_2()
        .flex()
        .items_center()
        .gap_2()
        .child(widgets::toggles(
            "log",
            &labels,
            on,
            pal,
            move |i, _, cx| pick.update(cx, |a, cx| a.show_log(Which::ALL[i], cx)),
        ))
        .child(div().flex_1())
        .child(
            button("refresh-log", "Refresh", Look::Plain, true, pal)
                .on_click(move |_, _, cx| refresh.update(cx, |a, cx| a.show_log(which, cx))),
        )
        .child(
            button(
                "show-log-folder",
                "Show in folder",
                Look::Plain,
                folder.is_some(),
                pal,
            )
            .when_some(folder, |el, path| {
                el.on_click(move |_, _, cx| cx.reveal_path(&path))
            }),
        );
    let mono = cx.theme().mono_font_family.clone();
    let lines = div()
        .id("log-lines")
        .mx_4()
        .mt_3()
        .p_2()
        .h(px(tall))
        .overflow_y_scroll()
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.bg)
        .font_family(mono)
        .text_size(px(12.0))
        .line_height(relative(1.5))
        .when(state.lines.is_empty(), |el| {
            el.text_color(pal.muted).child("Nothing logged yet.")
        })
        .children(state.lines.iter().map(|line| {
            let color = match level(line) {
                Level::Error => pal.removed,
                Level::Warn => pal.modified,
                Level::Other => pal.text,
            };
            div().text_color(color).child(line.clone())
        }));
    let path = state.path.as_ref().map(|path| {
        div()
            .px_4()
            .pt_2()
            .text_size(px(12.0))
            .text_color(pal.muted)
            .child(format!("Newest first, from {}", path.display()))
    });
    let body = div()
        .flex()
        .flex_col()
        .child(bar)
        .child(lines)
        .children(path);
    Some(widgets::dialog("Logs", 960.0, pal, close, body).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::{Level, MAX_BYTES, level, newest_first, tail};

    #[test]
    fn newest_line_first_without_blanks_or_colours() {
        let text = "first\n\n\x1b[2m2026\x1b[0m \x1b[31mERROR\x1b[0m second\n";
        assert_eq!(newest_first(text), ["2026 ERROR second", "first"]);
    }

    #[test]
    fn levels_come_from_the_word_after_the_time() {
        assert_eq!(
            level("2026-11-20T21:36:24Z ERROR kopling_server: x"),
            Level::Error
        );
        assert_eq!(
            level("2026-11-20T21:36:24Z  WARN kopling_desktop: x"),
            Level::Warn
        );
        assert_eq!(level("2026-11-20T21:36:24Z  INFO kopling: x"), Level::Other);
        assert_eq!(level("Background server running at http://…"), Level::Other);
    }

    #[test]
    fn a_long_log_is_read_from_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.log");
        let line = "x".repeat(99) + "\n";
        std::fs::write(&path, line.repeat(5000) + "last\n").unwrap();
        let text = tail(&path).unwrap();
        assert!(text.len() as u64 <= MAX_BYTES);
        assert!(text.starts_with(&line));
        assert!(text.ends_with("last\n"));
    }
}
