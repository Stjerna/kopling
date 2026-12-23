//! The right-click menu of a line of code in the diff panel: comment on
//! it, open it in the editor, go to a name's definition or list its
//! uses, copy the selection, the line, or the path and line.
//!
//! A name is a piece of its own (`draw::pieces`). A right press on it
//! keeps the name and where it was pressed, here, just before the
//! line's menu opens: the menu shows its items only when it opens at
//! that same place.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;

use super::DiffPanel;
use super::data::Code;
use super::links::Definition;
use crate::comments::data::LineAt;
use crate::comments::rows::Writing;
use crate::right_click;

/// What a menu item does to the panel.
type OnPanel = dyn Fn(&mut DiffPanel, &mut Window, &mut Context<DiffPanel>);

/// A name pressed with the right button.
#[derive(Clone)]
pub(super) struct PressedName {
    pub at: Point<Pixels>,
    pub name: String,
    /// Where it is defined, when the file uses it. `None`: the file
    /// defines it, and the menu lists its uses.
    pub def: Option<Definition>,
    /// The line it is on, in the side the file counts.
    pub line: u32,
}

impl DiffPanel {
    /// Keeps the name pressed with the right button, for the menu.
    pub(super) fn press_name(&mut self, pressed: PressedName) {
        self.pressed_name = Some(pressed);
    }

    /// The menu of `code`, opened `at` a point in the window. `comment`
    /// is where a new comment on it goes, if it takes one; `selected`
    /// the text selected in the window.
    pub(super) fn line_menu(
        &self,
        menu: PopupMenu,
        panel: &WeakEntity<DiffPanel>,
        code: &Code,
        comment: Option<LineAt>,
        at: Point<Pixels>,
        selected: String,
    ) -> PopupMenu {
        let on = |f: Box<OnPanel>| {
            let panel = panel.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = panel.update(cx, |p, cx| f(p, window, cx));
            }
        };
        let mut menu = menu;
        if let Some(name) = self.pressed_name.clone().filter(|n| n.at == at) {
            let label = match &name.def {
                Some(def) if def.operation.is_some() => format!("Go to handler of {}", def.name),
                Some(_) => format!("Go to definition of {}", name.name),
                None => format!("Find uses of {}", name.name),
            };
            menu = menu.item(
                PopupMenuItem::new(label).on_click(on(Box::new(move |p, _, cx| {
                    match name.def.clone() {
                        Some(def) => p.follow(def, name.at, cx),
                        None => p.open_uses(name.name.clone(), name.line, name.at, cx),
                    }
                }))),
            );
        }
        if let Some(at) = comment {
            menu = menu.item(
                PopupMenuItem::new("Comment on this line").on_click(on(Box::new(
                    move |p, window, cx| p.write(Writing::New(at), window, cx),
                ))),
            );
        }
        if let Some(n) = code.new_no.filter(|_| self.outside.file.is_none()) {
            menu = menu.item(
                PopupMenuItem::new("Open in editor here")
                    .on_click(on(Box::new(move |p, _, cx| p.open_in_editor(Some(n), cx)))),
            );
        }
        if !menu.is_empty() {
            menu = menu.separator();
        }
        if !selected.is_empty() {
            menu = menu.item(right_click::copy("Copy selection", selected));
        }
        menu = menu.item(right_click::copy("Copy line", code.text.clone()));
        let line = code.new_no.or(code.old_no);
        match (self.path(), line) {
            (Some(path), Some(line)) => menu.item(right_click::copy(
                "Copy path and line",
                format!("{}:{line}", self.own(path)),
            )),
            _ => menu,
        }
    }
}
