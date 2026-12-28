//! Themes: the one picked in Settings, light, dark or from a file, on
//! every window. The server keeps the choice in settings.json.
//!
//! - [`Current`] holds what the server sent, and the Theme section's
//!   unsaved changes (`preview`), which show at once.
//! - [`apply`] puts them on every window: the palette in `theme.rs`, and
//!   gpui-component's colors for the tab bar and the text fields.
//! - [`load`] reads them from the server: at the start, and when a
//!   config file changes (`settings::heard`).

pub mod logic;
pub mod panel;

use gpui_kit::component::{Theme as Component, ThemeMode};
use gpui_kit::*;

use crate::api;
use crate::server::Server;
use crate::theme::{self, Palette};
use logic::{Choice, Theme, Themes};

/// The themes as the server last sent them, and unsaved changes.
#[derive(Default)]
pub struct Current {
    pub themes: Option<Themes>,
    /// The Theme section's changes, before Save. `None` shows the saved one.
    pub preview: Option<Choice>,
}

impl Global for Current {}

impl Current {
    /// What shows: the unsaved choice, else the saved one.
    pub fn choice(&self) -> Choice {
        self.preview
            .clone()
            .or_else(|| self.themes.as_ref().map(|t| t.choice.clone()))
            .unwrap_or_default()
    }

    pub fn all(&self) -> Vec<Theme> {
        logic::all_themes(self.themes.as_ref())
    }
}

/// The themes now. Empty until the server answers.
pub fn current(cx: &App) -> &Current {
    static NONE: Current = Current {
        themes: None,
        preview: None,
    };
    cx.try_global::<Current>().unwrap_or(&NONE)
}

/// Whether the window shows the system's dark mode now.
pub fn system_dark(cx: &App) -> bool {
    theme::system_dark(cx.window_appearance())
}

/// The theme that shows, when the system is dark or not.
pub fn active(cx: &App, system_dark: bool) -> Theme {
    let cur = current(cx);
    let all = cur.all();
    logic::active_theme(&cur.choice().chosen, &all, system_dark).clone()
}

/// Puts the theme that shows on every window, from the next frame on.
pub fn apply(cx: &mut App) {
    let cur = current(cx);
    let (choice, all) = (cur.choice(), cur.all());
    let palette = |dark: bool| {
        let t = logic::active_theme(&choice.chosen, &all, dark);
        Palette::of_theme(t, choice.custom.get(&t.id))
    };
    theme::set_active(palette(false), palette(true));
    sync_component(cx);
    cx.refresh_windows();
}

/// gpui-component's colors, from the palette that shows: its light or
/// dark mode, then the theme's colors on the parts the app uses.
pub fn sync_component(cx: &mut App) {
    let pal = Palette::when(system_dark(cx));
    let mode = if pal.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Component::change(mode, None, cx);
    let mono = crate::code::family(&Component::global(cx).mono_font_family.clone(), cx);
    Component::update(cx, |t| {
        t.mono_font_family = mono;
        t.background = pal.bg;
        t.foreground = pal.text;
        t.border = pal.border;
        t.input = pal.border;
        t.muted = pal.surface_2;
        t.muted_foreground = pal.muted;
        t.accent = pal.surface_2;
        t.accent_foreground = pal.text;
        t.primary = pal.accent;
        t.ring = pal.accent;
        t.caret = pal.text;
        t.selection = pal.accent.opacity(0.3);
        t.popover = pal.surface;
        t.popover_foreground = pal.text;
        t.tab_bar = pal.surface_2;
        t.tab = pal.surface_2;
        t.tab_active = pal.bg;
        t.tab_foreground = pal.muted;
        t.tab_active_foreground = pal.text;
        t.button = pal.surface_2;
        t.button_foreground = pal.text;
        t.button_hover = pal.surface;
        t.list_hover = pal.surface_2;
        t.list_active = pal.accent.opacity(0.14);
    });
}

/// Shows the dark colors from now on, as a dark window does: for `shot`.
pub fn force_dark(cx: &mut App) {
    theme::force_dark();
    apply(cx);
}

/// Reads the themes from the server, off the main thread, and shows the
/// saved one. Unsaved changes in the Theme section stay.
pub fn load(server: &Server, cx: &mut App) {
    let server = server.clone();
    let work = cx.background_spawn(async move { api::theme::get(&server) });
    cx.spawn(async move |cx| {
        if let Ok(themes) = work.await {
            cx.update(|cx| saved(themes, cx));
        }
    })
    .detach();
}

/// The server's new answer: shows it, unless it's the one showing.
pub fn saved(themes: Themes, cx: &mut App) {
    if current(cx).themes.as_ref() == Some(&themes) {
        return;
    }
    let preview = current(cx).preview.clone();
    cx.set_global(Current {
        themes: Some(themes),
        preview,
    });
    apply(cx);
}

/// Shows `choice` before it is saved, or the saved one again with `None`.
pub fn preview(choice: Option<Choice>, cx: &mut App) {
    let themes = current(cx).themes.clone();
    cx.set_global(Current {
        themes,
        preview: choice,
    });
    apply(cx);
}
