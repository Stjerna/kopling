//! Back and forward through the files you viewed in a tab, as in a
//! browser: the mouse's back and forward buttons, or **Alt+←** and
//! **Alt+→**. Each tab keeps its own history.
//!
//! - `logic.rs`: the history (no GPUI).
//!
//! The history follows the model: each time it changes, the file that
//! is open in the file panel, a changed one or one outside the diff,
//! counts as viewed. So every way to open a file counts, a click, **N**,
//! find-a-file or a link.

pub mod logic;

use gpui_kit::*;

use crate::repo::model::Model;
use logic::History;

pub struct State {
    pub history: History,
    _watch: Subscription,
}

impl State {
    /// Watches the tab's model for files opened.
    pub fn new(cx: &mut Context<Model>) -> Self {
        State {
            history: History::default(),
            _watch: cx.observe_self(|m, _| m.note_viewed()),
        }
    }
}

impl Model {
    /// Whether `path` can show in the file panel: a changed file, or a
    /// file outside the diff on the canvas.
    pub fn can_view(&self, path: &str) -> bool {
        self.file(path).is_some()
            || self.view.as_ref().is_some_and(|v| {
                v.ghosts.iter().any(|g| g.path == path) || v.servers.iter().any(|s| s.path == path)
            })
    }

    /// Counts the open file as viewed, if it is a new one.
    fn note_viewed(&mut self) {
        let Some(path) = self.selected.as_deref() else {
            return;
        };
        if self.viewed.history.now() != Some(path) && self.can_view(path) {
            let path = path.to_string();
            self.viewed.history.visit(&path);
        }
    }

    /// Opens the file viewed before this one.
    pub fn view_back(&mut self, cx: &mut Context<Self>) {
        // In Diff, Back first undoes the Ctrl+clicks on names: the view
        // glides to where it was.
        if let Some(view) = self.diff_view.trail.pop() {
            self.diff_view.back_to = Some(view);
            cx.notify();
            return;
        }
        let mut history = std::mem::take(&mut self.viewed.history);
        let to = history.back(|p| self.can_view(p));
        self.viewed.history = history;
        if let Some(path) = to {
            self.select(Some(path), cx);
        }
    }

    /// Opens the file viewed after this one, after going back.
    pub fn view_forward(&mut self, cx: &mut Context<Self>) {
        let mut history = std::mem::take(&mut self.viewed.history);
        let to = history.forward(|p| self.can_view(p));
        self.viewed.history = history;
        if let Some(path) = to {
            self.select(Some(path), cx);
        }
    }
}
