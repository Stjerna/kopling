//! Opening repos: the repo picker. It is a start tab's page (see
//! `tabs`), and a dialog over a repo tab from the repo's name in the top
//! bar and **O**.
//!
//! - [`rows`]: what it lists, narrowed by what was typed. No GPUI.
//! - [`picker`]: the view, with its text fields.
//!
//! The picker doesn't open tabs itself: it checks the repo, then hands
//! it to the window (`app.rs`) with an [`OnOpen`].

pub mod canvases;
pub mod picker;
pub mod rows;

use std::rc::Rc;

use gpui_kit::*;

use crate::api;
use crate::keys::OpenRepo;
use crate::repo::model::Model;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::spot;

pub use picker::Picker;

/// How a picked repo opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// In place of the repo in this tab, or in the first tab.
    Here,
    /// In a tab of its own, next to this one.
    NewTab,
    /// Next to the repos on this canvas: Add to this canvas.
    Add,
}

/// Opens repos that were checked: given their paths and how. Several
/// open together on one canvas.
pub type OnOpen = Rc<dyn Fn(Vec<String>, How, &mut Window, &mut App)>;

/// The tab's part: the picker over it, while it shows.
#[derive(Default)]
pub struct State {
    pub picker: Option<Entity<Picker>>,
}

impl Model {
    /// Shows `picker` over the tab, as a dialog.
    pub fn show_picker(&mut self, picker: Entity<Picker>, cx: &mut Context<Self>) {
        self.home.picker = Some(picker);
        self.open_dialog(crate::repo::model::Dialog::OpenRepo, cx);
    }
}

/// Whether `path` can open, off the main thread: `Err` says why not,
/// in plain words.
pub fn check(server: &Server, path: &str) -> Result<(), String> {
    let Err(e) = api::repo::info(server, path) else {
        return Ok(());
    };
    let found = api::picker::browse(server, path).ok().map(|f| f.repo);
    Err(rows::why_not(path, found, &format!("{e:#}")))
}

/// The repo's name at the top left of the top bar. A click opens the
/// picker, as **O** does.
pub fn repo_name(name: SharedString, pal: Palette) -> Stateful<Div> {
    spot(
        div()
            .id("repo-name")
            .flex_none()
            .px_1()
            .rounded(px(4.0))
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .hover(move |el| el.bg(pal.surface_2))
            .child(name)
            .tooltip(crate::widgets::note("Open another repo", "open-repo"))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenRepo), cx)),
        "repo-name",
    )
}

/// The picker as a dialog over the tab: "Open a repo". `None` when it
/// went.
pub fn dialog(
    model: &Entity<Model>,
    pal: Palette,
    on_close: crate::widgets::OnClick,
    cx: &App,
) -> Option<AnyElement> {
    // Connect or Clone, picked in it, shows in its place.
    if crate::github::showing(cx) {
        return None;
    }
    let picker = model.read(cx).home.picker.clone()?;
    // Your GitHub pull requests and repos on its left.
    let (width, body) = crate::github::in_dialog(picker.into_any_element(), pal, cx);
    Some(crate::widgets::dialog("Open a repo", width, pal, on_close, body).into_any_element())
}
