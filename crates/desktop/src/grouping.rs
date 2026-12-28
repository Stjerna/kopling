//! What the boxes on the canvas stand for: nothing in Flow, folders, or
//! Diff: Flow with cards that show their code. Three toggles in the top
//! bar, and **B** steps through them.
//! The pick is kept in the saved view, so new tabs open the same way.
//! The cards glide to their new places, and the view to fit them.

use std::sync::Arc;

use gpui_kit::*;
use kopling_canvas::{Grouping, build_view};

use crate::api::view::{self, SavedView};
use crate::keys::{self, GroupBy, GroupByBack};
use crate::repo::model::Model;
use crate::saved_view::Saved;
use crate::theme::Palette;
use crate::widgets::toggles_noted;

/// The toggles, in order, with their names.
const LABELS: [&str; 3] = ["Flow", "Folders", "Diff"];
const ORDER: [Grouping; 3] = [Grouping::Flow, Grouping::Folder, Grouping::Diff];

/// Flow, then Folders, then Diff, then Flow again: the group-by key.
pub fn next(g: Grouping) -> Grouping {
    match g {
        Grouping::Flow => Grouping::Folder,
        Grouping::Folder => Grouping::Diff,
        Grouping::Diff => Grouping::Flow,
    }
}

/// The other way round: **Shift+B**.
pub fn previous(g: Grouping) -> Grouping {
    match g {
        Grouping::Flow => Grouping::Diff,
        Grouping::Folder => Grouping::Flow,
        Grouping::Diff => Grouping::Folder,
    }
}

impl Model {
    /// Shows the boxes `grouping` makes, and saves the pick.
    pub fn set_grouping(&mut self, grouping: Grouping, cx: &mut Context<Self>) {
        if self.options.grouping == grouping {
            return;
        }
        self.options.grouping = grouping;
        // Jumps between Diff cards mean nothing in another view.
        self.diff_view.trail.clear();
        self.diff_view.back_to = None;
        save(self, grouping, cx);
        cx.notify();
        // A load that runs has the old pick: load again after it.
        let workspace = match (&self.workspace, self.is_loading()) {
            (Some(w), false) => w.clone(),
            _ => return self.reload(cx),
        };
        let options = self.options;
        let work = cx.background_spawn(async move { build_view(&workspace, options) });
        cx.spawn(async move |this, cx| {
            let view = work.await;
            let _ = this.update(cx, |this, cx| {
                // Picked again meanwhile: that one's view comes.
                if this.options.grouping == view.grouping {
                    this.view = Some(Arc::new(view));
                    this.lay_out(cx);
                }
            });
        })
        .detach();
    }

    pub fn step_grouping(&mut self, cx: &mut Context<Self>) {
        // The Standard view has two ways to show its files, no boxes.
        if self.standard.on {
            return self.toggle_side_by_side(cx);
        }
        self.set_grouping(next(self.options.grouping), cx);
    }

    pub fn step_grouping_back(&mut self, cx: &mut Context<Self>) {
        if self.standard.on {
            return self.toggle_side_by_side(cx);
        }
        self.set_grouping(previous(self.options.grouping), cx);
    }
}

/// Keeps the pick for new tabs, here and on the server.
fn save(model: &Model, grouping: Grouping, cx: &mut App) {
    cx.default_global::<Saved>().0.group_by = Some(grouping);
    let change = SavedView {
        group_by: Some(grouping),
        ..SavedView::default()
    };
    let server = model.server.clone();
    cx.background_spawn(async move {
        if let Err(e) = view::save(&server, &change, &[]) {
            kopling_log::warn!("couldn't save the grouping: {e:#}");
        }
    })
    .detach();
}

/// Flow, Folders and Diff, for the top bar. None while there are no
/// files. Each is a spot: `grouping:0` to `grouping:2`.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<Div> {
    let m = model.read(cx);
    let graph = m.graph.as_ref()?;
    // The Standard view has no canvas: nothing for them to do.
    if graph.files.is_empty() || m.standard.on {
        return None;
    }
    let on = ORDER
        .iter()
        .position(|g| *g == m.options.grouping)
        .unwrap_or(0);
    let model = model.clone();
    let notes = [
        ("No boxes: cards sit along their dependencies", "group-by"),
        ("A box per folder", "group-by"),
        (
            "Cards show their changes, and lines run from the code that uses a name to where it is defined",
            "group-by",
        ),
    ];
    Some(toggles_noted(
        "grouping",
        &LABELS,
        &notes,
        on,
        pal,
        move |i, _, cx| model.update(cx, |m, cx| m.set_grouping(ORDER[i], cx)),
    ))
}

/// **B** steps to the next grouping, and **Shift+B** back. In the
/// Standard view both switch between one column and side by side.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &GroupBy, _, cx| m.step_grouping(cx)))
        .on_action(keys::on(model, |m, _: &GroupByBack, _, cx| {
            m.step_grouping_back(cx)
        }))
}

#[cfg(test)]
mod tests {
    use super::{Grouping, next, previous};

    #[test]
    fn b_steps_through_flow_folders_and_diff() {
        assert_eq!(next(Grouping::Flow), Grouping::Folder);
        assert_eq!(next(Grouping::Folder), Grouping::Diff);
        assert_eq!(next(Grouping::Diff), Grouping::Flow);
        for g in [Grouping::Flow, Grouping::Folder, Grouping::Diff] {
            assert_eq!(previous(next(g)), g);
        }
    }
}
