//! Find a file: **/** opens a field over the canvas. Type part of a
//! file's name, and Enter goes to it: it selects its card, opens its
//! panel, and brings the card into view.
//!
//! - [`items`]: what it lists, narrowed by what was typed. No GPUI.
//! - [`search`]: the view, with its text field.

pub mod items;
pub mod search;

use gpui_kit::*;

use crate::keys::{Close, FindFile};
use crate::repo::model::{Model, Overlay};
use search::FileSearch;

/// Find-a-file's part of a tab's model.
#[derive(Default)]
pub struct State {
    /// The field and its list, while they show. Made fresh each time.
    pub search: Option<Entity<FileSearch>>,
    /// The card it went to last. The canvas brings it into view, even a
    /// card with no panel, like a file outside the diff.
    pub reveal: Option<String>,
}

impl Model {
    /// Whether find-a-file shows.
    pub fn find_open(&self) -> bool {
        self.overlay == Some(Overlay::Find)
    }

    /// Closes find-a-file.
    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        if self.find_open() {
            self.overlay = None;
        }
        self.find.search = None;
        cx.notify();
    }

    /// Goes to the card of the file at `path`, as a pick in find-a-file
    /// does: selects it, which opens its panel, and brings it into view.
    /// A closed group of the same edit with the file in it opens first.
    pub fn go_to_file(&mut self, path: String, cx: &mut Context<Self>) {
        let group = self
            .view
            .as_ref()
            .and_then(|v| items::closed_group(&v.batches, &self.expanded, &path));
        if let Some(key) = group {
            self.toggle_group(key, cx);
        }
        self.find.reveal = Some(path.clone());
        self.select(Some(path), cx);
        self.close_find(cx);
    }
}

/// Opens find-a-file over the tab, with the cursor in its field. Not
/// over a dialog, and not before the canvas has loaded.
pub fn open(model: &Entity<Model>, window: &mut Window, cx: &mut App) {
    let m = model.read(cx);
    if m.dialog.is_some() || m.view.is_none() || m.find_open() {
        return;
    }
    let back = window.focused(cx);
    let search = cx.new(|cx| FileSearch::new(model.clone(), back, window, cx));
    model.update(cx, |m, cx| {
        // One overlay at a time.
        m.close_range(cx);
        m.find.search = Some(search);
        m.overlay = Some(Overlay::Find);
        cx.notify();
    });
}

/// Find-a-file over the canvas, when it shows. Its line in
/// `Tab::overlay`.
pub fn overlay(model: &Entity<Model>, cx: &App) -> Option<AnyElement> {
    let search = model.read(cx).find.search.clone()?;
    // Drawn again only when it changes, not each frame the canvas moves.
    let view = AnyView::from(search).cached(StyleRefinement::default().size_full());
    Some(div().absolute().inset_0().child(view).into_any_element())
}

/// Find-a-file's keys, on the tab's root: **/** opens it, from anywhere
/// in the tab. Esc closes it, and gives the keys back to the tab.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>, cx: &App) -> E {
    let opener = model.clone();
    let el = el.on_action(move |_: &FindFile, window, cx| open(&opener, window, cx));
    let m = model.read(cx);
    let Some(search) = m
        .find
        .search
        .clone()
        .filter(|_| m.find_open() && m.dialog.is_none())
    else {
        return el;
    };
    el.on_action(move |_: &Close, window, cx| search.update(cx, |s, cx| s.close(window, cx)))
}
