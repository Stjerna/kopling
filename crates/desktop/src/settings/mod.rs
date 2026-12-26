//! Settings: one dialog, with a section for each part. Each section
//! reads and writes the same routes and files, so the two agree.
//!
//! - `data.rs`: the server's answers, and what each setting says (no GPUI).
//! - `dialog.rs`: the dialog: sections on the left, the picked one on the
//!   right.
//! - `plain.rs`: plain settings like the port: General, Language servers,
//!   and the clone folder under Accounts.
//! - `github.rs`: the Accounts section: who is logged in to
//!   GitHub, change request worktrees, and the clone folder.
//! - `gitlab.rs`: its GitLab part: who is logged in, and logging in.
//! - `themes::panel`: the Theme section.
//!
//! **A section of your own** (Prompts, Keyboard shortcuts, What's
//! new, Tutorial, Canvas, Editor, Agents): write a view, and return it
//! from its arm in [`slot`]. The dialog lists a section only when its arm
//! gives a view, and makes the view when the section is first picked. Open
//! the dialog at it with `model.open_settings(Section::X, window, cx)`.
//!
//! A repo tab holds the dialog. With no repo tab in front, as on a start
//! tab, the window holds it: see `Kopling::open_settings`.

pub mod about;
pub mod agents;
pub mod data;
pub mod default_agent;
pub mod dialog;
pub mod github;
pub mod gitlab;
pub mod look;
pub mod plain;
pub mod whats_new;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::*;

use crate::keys::OpenSettings;
use crate::repo::model::{Dialog, Model};
use crate::server::Server;
use dialog::SettingsDialog;

/// A part of Settings, in the list on the left, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    General,
    Notifications,
    Lsp,
    Editor,
    Agents,
    Prompts,
    Theme,
    Canvas,
    Standard,
    /// Accounts: GitHub and GitLab logins, worktrees, the clone folder.
    Accounts,
    Shortcuts,
    WhatsNew,
    Tutorial,
    About,
}

/// Each section: its name, its hint, and the build's modules it needs,
/// any one of them. None listed: always there.
pub const SECTIONS: &[(Section, &str, &str, &[&str])] = &[
    (
        Section::General,
        "General",
        "Port, stopping when idle, updates",
        &[],
    ),
    (
        Section::Notifications,
        "Notifications",
        "What your system tells you, with no tab open",
        &[],
    ),
    (
        Section::Lsp,
        "Language servers",
        "Links found by language servers",
        &[],
    ),
    (Section::Editor, "Editor", "Where files open", &[]),
    (
        Section::Agents,
        "Agents",
        "Which agents tell kopling when work is ready",
        &[],
    ),
    (
        Section::Prompts,
        "Prompts",
        "What kopling sends to your agent",
        &[],
    ),
    (Section::Theme, "Theme", "Colors of the page", &[]),
    (
        Section::Canvas,
        "Canvas",
        "How the canvas draws dependencies",
        &[],
    ),
    (
        Section::Standard,
        "Standard view",
        "The order of the files on the page",
        &[],
    ),
    (
        Section::Accounts,
        "Accounts",
        "GitHub and GitLab logins, worktrees, and where repos are cloned",
        &["github", "gitlab"],
    ),
    (
        Section::Shortcuts,
        "Keyboard shortcuts",
        "Every key kopling takes. Or press ?",
        &[],
    ),
    (
        Section::WhatsNew,
        "What's new",
        "The changes in each release",
        &[],
    ),
    (
        Section::Tutorial,
        "Tutorial",
        "A guided tour on a demo project, and the first-run setup",
        &[],
    ),
    (
        Section::About,
        "About",
        "Version, updates, and reporting a bug",
        &[],
    ),
];

/// Whether a section that needs one of `needs` is in a build with
/// `features`. One that needs none always is.
pub fn built_in(needs: &[&str], features: &[String]) -> bool {
    needs.is_empty() || needs.iter().any(|f| features.iter().any(|g| g == f))
}

impl Section {
    pub fn name(self) -> &'static str {
        SECTIONS
            .iter()
            .find(|(s, ..)| *s == self)
            .map_or("", |(_, name, ..)| name)
    }

    /// Its id in `shot`'s spots, like `section:theme`.
    pub fn id(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Notifications => "notifications",
            Section::Lsp => "lsp",
            Section::Editor => "editor",
            Section::Agents => "agents",
            Section::Prompts => "prompts",
            Section::Theme => "theme",
            Section::Canvas => "canvas",
            Section::Standard => "standard",
            Section::Accounts => "accounts",
            Section::Shortcuts => "shortcuts",
            Section::WhatsNew => "whats_new",
            Section::Tutorial => "tutorial",
            Section::About => "about",
        }
    }
}

/// What holds the dialog: a repo tab, or the window, with no repo tab in
/// front.
#[derive(Clone)]
pub enum Host {
    Tab(WeakEntity<Model>),
    Window(WeakEntity<crate::app::Kopling>),
}

/// What a section's view gets: the server, what holds the dialog, and
/// the dialog, to close it.
#[derive(Clone)]
pub struct Slot {
    pub server: Server,
    pub host: Host,
    pub dialog: WeakEntity<SettingsDialog>,
}

impl Slot {
    /// The repo tab that holds the dialog, if a tab does.
    pub fn model(&self) -> Option<Entity<Model>> {
        match &self.host {
            Host::Tab(model) => model.upgrade(),
            Host::Window(_) => None,
        }
    }

    /// Closes Settings, as Save in the Theme section does.
    pub fn close(&self, cx: &mut App) {
        match &self.host {
            Host::Tab(model) => {
                if let Some(model) = model.upgrade() {
                    model.update(cx, |m, cx| m.close_settings(cx));
                }
            }
            Host::Window(app) => {
                if let Some(app) = app.upgrade() {
                    app.update(cx, |app, cx| app.close_settings(cx));
                }
            }
        }
    }
}

/// Makes a section's view.
pub type MakeView = fn(&Slot, &mut Window, &mut App) -> AnyView;

/// The view of each section, or `None` while no package fills it: then
/// it isn't listed. One arm per section.
pub fn slot(section: Section) -> Option<MakeView> {
    match section {
        Section::General => Some(|s, w, cx| plain::view(s, data::GENERAL, w, cx)),
        Section::Notifications => Some(|s, w, cx| plain::view(s, data::NOTIFICATIONS, w, cx)),
        Section::Lsp => Some(|s, w, cx| plain::view(s, data::LSP, w, cx)),
        Section::Editor => Some(editor),
        Section::Agents => Some(agents::view),
        Section::Prompts => Some(crate::prompts::panel::view),
        Section::Theme => Some(crate::themes::panel::view),
        // Dependency flow: when the canvas draws moving dots.
        Section::Canvas => None,
        Section::Standard => Some(crate::standard::settings::view),
        Section::Accounts => Some(github::view),
        Section::Shortcuts => Some(crate::shortcuts::panel::view),
        Section::WhatsNew => Some(whats_new::view),
        Section::Tutorial => Some(crate::tutorial::panel::view),
        Section::About => Some(about::view),
    }
}

/// The Editor section: `editor`'s picker. A pick is kept for the open
/// button, and closes Settings.
fn editor(slot: &Slot, _: &mut Window, cx: &mut App) -> AnyView {
    let editors = slot.model().and_then(|m| m.read(cx).editor.editors.clone());
    let (picked, cancel) = (slot.clone(), slot.clone());
    let on_picked: crate::editor::picker::OnPicked = std::rc::Rc::new(move |editors, _, cx| {
        if let Some(m) = picked.model() {
            m.update(cx, |m, cx| {
                m.editor.editors = Some(editors);
                cx.notify();
            });
        }
        picked.close(cx);
    });
    let on_cancel: crate::editor::picker::OnCancel =
        std::rc::Rc::new(move |_, cx| cancel.close(cx));
    let server = slot.server.clone();
    cx.new(|cx| crate::editor::picker::EditorPicker::new(server, editors, on_picked, on_cancel, cx))
        .into()
}

/// The tab's part: the dialog, while it shows.
#[derive(Default)]
pub struct State {
    pub dialog: Option<Entity<SettingsDialog>>,
}

impl Model {
    /// Opens Settings at `section`, or moves an open one there.
    pub fn open_settings(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &self.settings.dialog {
            d.update(cx, |d, cx| d.pick(section, window, cx));
        } else {
            let model = cx.entity().downgrade();
            let server = self.server.clone();
            let d = cx.new(|cx| SettingsDialog::new(server, Host::Tab(model), section, window, cx));
            self.settings.dialog = Some(d);
        }
        if let Some(d) = &self.settings.dialog {
            let focus = d.read(cx).focus.clone();
            window.focus(&focus, cx);
        }
        self.open_dialog(Dialog::Settings, cx);
    }

    /// Closes Settings, and drops its sections: unsaved changes go.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.dialog == Some(Dialog::Settings) {
            self.close_top(cx);
        }
        self.settings.dialog = None;
        cx.notify();
    }
}

/// The dialog, for `Tab::dialog`. Settings closed by Esc or a click
/// outside drops its view on the next draw.
pub fn dialog_of(model: &Entity<Model>, cx: &App) -> Option<AnyElement> {
    let d = model.read(cx).settings.dialog.clone()?;
    // Cached, in a box that holds its place: it draws again only when it
    // changes, not each frame the canvas moves.
    let view = AnyView::from(d).cached(StyleRefinement::default().size_full());
    Some(div().absolute().inset_0().child(view).into_any_element())
}

/// The gear in the tab bar, before the bell: opens Settings.
pub fn gear(pal: crate::theme::Palette) -> Stateful<Div> {
    crate::widgets::spot(
        div()
            .id("settings-gear")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .mt(px(4.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|el| el.bg(pal.surface_2))
            .child(
                svg()
                    .path("icons/settings.svg")
                    .size(px(15.0))
                    .text_color(pal.muted),
            )
            .tooltip(|window, cx| {
                gpui_kit::component::tooltip::Tooltip::new("Settings").build(window, cx)
            })
            .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
        "settings-gear",
    )
}

/// Ctrl+, (Cmd+, on a Mac) opens Settings.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    let model = model.clone();
    el.on_action(move |_: &OpenSettings, window, cx| {
        model.update(cx, |m, cx| m.open_settings(Section::General, window, cx))
    })
}

/// Config file changes the tabs' event streams heard. Any thread.
static HEARD: AtomicU64 = AtomicU64::new(0);

/// The event stream heard `settings`: a config file changed, by hand or
/// from another tab. Called on the stream's thread. Always true: the
/// stream goes on.
pub fn note_heard() -> bool {
    HEARD.fetch_add(1, Ordering::Relaxed);
    true
}

/// Reads the theme at the start, and again, with the open sections, each
/// time a tab's stream hears a config file change.
pub fn follow<T: 'static>(server: Server, cx: &mut Context<T>) {
    crate::themes::load(&server, cx);
    crate::shortcuts::load(&server, cx);
    load_auto_zoom(&server, cx);
    cx.spawn(async move |_, cx| {
        let mut seen = HEARD.load(Ordering::Relaxed);
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let now = HEARD.load(Ordering::Relaxed);
            if now != seen {
                seen = now;
                cx.update(|cx| heard(&server, cx));
            }
        }
    })
    .detach();
}

/// A config file changed: the theme and the open sections read it again.
pub fn heard(server: &Server, cx: &mut App) {
    crate::themes::load(server, cx);
    crate::shortcuts::load(server, cx);
    load_auto_zoom(server, cx);
    let n = cx.try_global::<Changed>().map_or(0, |c| c.0);
    cx.set_global(Changed(n + 1));
}

/// Counts config file changes, so open sections know to read again:
/// `cx.observe_global::<Changed>`.
#[derive(Default, Clone, Copy)]
pub struct Changed(pub u64);

impl Global for Changed {}

/// `auto_zoom` in settings.json: whether picking a card glides and zooms
/// the view to it. On until the server says otherwise.
struct AutoZoom(bool);

impl Global for AutoZoom {}

/// Whether picking a card zooms the view to it.
pub fn auto_zoom(cx: &App) -> bool {
    cx.try_global::<AutoZoom>().is_none_or(|a| a.0)
}

/// Reads `auto_zoom` from the server, off the main thread.
fn load_auto_zoom(server: &Server, cx: &mut App) {
    let server = server.clone();
    let work = cx.background_spawn(async move { crate::api::settings::get(&server) });
    cx.spawn(async move |cx| {
        let Ok(status) = work.await else { return };
        let on = status
            .settings
            .iter()
            .find(|s| s.key == "auto_zoom")
            .and_then(|s| s.value.as_ref().or(s.default.as_ref()))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        cx.update(|cx| cx.set_global(AutoZoom(on)));
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{SECTIONS, Section, built_in};

    fn needs(section: Section) -> &'static [&'static str] {
        SECTIONS.iter().find(|(s, ..)| *s == section).unwrap().3
    }

    #[test]
    fn accounts_shows_with_either_host() {
        let accounts = needs(Section::Accounts);
        let has = |f: &[&str]| f.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(built_in(accounts, &has(&["github", "gitlab"])));
        assert!(built_in(accounts, &has(&["github"])));
        assert!(built_in(accounts, &has(&["gitlab"])));
        assert!(!built_in(accounts, &has(&[])));
        assert!(built_in(needs(Section::General), &has(&[])));
    }
}
