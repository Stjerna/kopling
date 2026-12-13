//! The function view: a file card opens to show its changed functions,
//! classes and other symbols as cards inside it. Links then run between
//! functions, and calls inside the file join them. A click on a function
//! opens the file at it.
//!
//! The layout does the rest: `kopling_canvas::lay_out` puts the opened
//! files' functions inside them, with their links.

pub mod logic;

use std::collections::HashMap;

use gpui_kit::*;
use kopling_canvas::{NodeKind, View};

use crate::cards::{self, Mark};
use crate::diff::DiffPanel;
use crate::diff::links::{Jump, Side};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::world::{Drawn, World};

/// A file's button, worked out once per load.
struct Button {
    count: usize,
    closed: SharedString,
    open: SharedString,
}

/// The function view's part of the model. Which files are opened is
/// `Model::opened`, which the layout reads.
#[derive(Default)]
pub struct State {
    /// The button of each file with changed symbols, by canvas path.
    buttons: HashMap<String, Button>,
}

impl State {
    /// Works out the buttons for a new view.
    pub fn loaded(&mut self, view: &View) {
        self.buttons = view
            .files
            .iter()
            .filter(|f| !f.symbols.is_empty())
            .map(|f| {
                let count = f.symbols.len();
                let button = Button {
                    count,
                    closed: logic::button_text(count, false).into(),
                    open: logic::button_text(count, true).into(),
                };
                (f.path().to_string(), button)
            })
            .collect();
    }
}

impl Model {
    /// Opens a file to show its changed functions, or closes it.
    pub fn toggle_opened(&mut self, path: &str, cx: &mut Context<Self>) {
        match self.opened.iter().position(|p| p == path) {
            Some(i) => {
                self.opened.remove(i);
            }
            None => self.opened.push(path.to_string()),
        }
        self.lay_out(cx);
    }

    fn is_opened(&self, path: &str) -> bool {
        self.opened.iter().any(|p| p == path)
    }
}

/// The button right of a file's name: `▸ 3`, or `▾ 3` once open.
pub fn mark(model: &Model, path: &str, pal: &Palette, marks: &mut cards::Marks) {
    let Some(button) = model.functions.buttons.get(path) else {
        return;
    };
    let open = model.is_opened(path);
    marks.after_name = Some(Mark {
        text: if open {
            button.open.clone()
        } else {
            button.closed.clone()
        },
        color: if open { pal.text } else { pal.muted },
        fill: Some(pal.surface_2),
        border: Some(if open { pal.accent } else { pal.border }),
    });
}

/// The id the canvas's hover takes on a file's button.
pub fn hover_id(path: &str) -> String {
    format!("functions:{path}")
}

/// Whether the hover's id is the button of the file at `path`.
pub fn hovers(hovered: Option<&str>, path: &str) -> bool {
    hovered
        .and_then(|h| h.strip_prefix("functions:"))
        .is_some_and(|p| p == path)
}

/// The file whose button is at `x`, `y` on the canvas, with the note it
/// shows.
pub fn button_under(
    model: &Model,
    world: &World,
    x: f32,
    y: f32,
) -> Option<(String, SharedString)> {
    let card = world.nodes.iter().rev().find(|n| {
        matches!(n.kind, NodeKind::File { .. } | NodeKind::Symbol { .. }) && n.at.contains(x, y)
    })?;
    let NodeKind::File { path, .. } = &card.kind else {
        return None;
    };
    let button = model.functions.buttons.get(path)?;
    let open = model.is_opened(path);
    let text = if open { &button.open } else { &button.closed };
    let (bx, by, bw, bh) = cards::face::button_at(card.at.w, text);
    let (lx, ly) = (x - card.at.x, y - card.at.y);
    let hit = lx >= bx && lx <= bx + bw && ly >= by && ly <= by + bh;
    hit.then(|| {
        let note = logic::button_title(button.count, open);
        (path.clone(), note.into())
    })
}

/// The function card at `x`, `y` on the canvas: its file and its index
/// in the file's symbols.
pub fn symbol_under(world: &World, x: f32, y: f32) -> Option<(String, usize)> {
    world.nodes.iter().rev().find_map(|n| match &n.kind {
        NodeKind::Symbol { path, index } if n.at.contains(x, y) => Some((path.clone(), *index)),
        _ => None,
    })
}

/// Where the panel opens for a click on a function: at its first changed
/// line.
pub fn jump(model: &Model, path: &str, index: usize) -> Option<Jump> {
    let file = model.file(path)?;
    let symbol = file.symbols.get(index)?;
    Some(Jump {
        path: path.to_string(),
        lines: vec![logic::focus_line(file, symbol)],
        side: Some(Side::of_symbol(symbol)),
    })
}

/// Selects the file of the function `index` in `path`, and opens the
/// panel at it. The panel takes the new file first, so the jump lands in
/// it, with no way back to the file before.
pub fn open_at(
    model: &Entity<Model>,
    panel: WeakEntity<DiffPanel>,
    path: String,
    index: usize,
    cx: &mut App,
) {
    let selected = Some(path.clone());
    model.update(cx, |m, cx| m.select(selected, cx));
    let model = model.clone();
    cx.defer(move |cx| {
        let Some(jump) = jump(model.read(cx), &path, index) else {
            return;
        };
        let _ = panel.update(cx, |p, cx| p.jump_to(jump, cx));
    });
}

/// The middle of a file card's button, on the canvas.
pub fn button_center(model: &Model, card: &Drawn) -> Option<(f32, f32)> {
    let (x, y, w, h) = button_rect(model, card)?;
    Some((x + w / 2.0, y + h / 2.0))
}

/// A file card's button, on the canvas: `(x, y, w, h)`.
pub fn button_rect(model: &Model, card: &Drawn) -> Option<(f32, f32, f32, f32)> {
    let NodeKind::File { path, .. } = &card.kind else {
        return None;
    };
    let button = model.functions.buttons.get(path)?;
    let text = if model.is_opened(path) {
        &button.open
    } else {
        &button.closed
    };
    let (x, y, w, h) = cards::face::button_at(card.at.w, text);
    Some((card.at.x + x, card.at.y + y, w, h))
}
