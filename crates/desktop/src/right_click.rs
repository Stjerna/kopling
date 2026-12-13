//! Right-click menus: what they share. A file's menu, the same on the
//! canvas, in the Summary and in the History, and items to copy text.
//!
//! Each place adds its menu with `context_menu` on its row; the canvas
//! finds what is under the mouse when the menu opens.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;

use crate::filters::logic::{Focus, dir_of};
use crate::graph::DiffRange;
use crate::repo::model::Model;

/// An item that copies `text`.
pub fn copy(label: &str, text: impl Into<String>) -> PopupMenuItem {
    let text = text.into();
    PopupMenuItem::new(label.to_string()).on_click(move |_, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
    })
}

/// An item that runs `f` on the tab's model.
pub fn act(
    label: impl Into<SharedString>,
    model: &Entity<Model>,
    f: impl Fn(&mut Model, &mut Context<Model>) + 'static,
) -> PopupMenuItem {
    let model = model.clone();
    PopupMenuItem::new(label).on_click(move |_, _, cx| model.update(cx, |m, cx| f(m, cx)))
}

/// Where a file is on disk: its repo's folder, and its path there.
pub fn full_path(model: &Model, path: &str) -> Option<String> {
    let at = model.at(path)?;
    Some(format!("{}/{}", at.repo.trim_end_matches('/'), at.path))
}

/// A file's path in its repo, without the canvas's repo key.
fn own_path(model: &Model, path: &str) -> String {
    model
        .at(path)
        .map_or_else(|| path.to_string(), |at| at.path)
}

/// The copy items for a file: its path in the repo, and on disk.
pub fn copy_paths(menu: PopupMenu, model: &Model, path: &str) -> PopupMenu {
    let menu = menu.item(copy("Copy path", own_path(model, path)));
    match full_path(model, path) {
        Some(full) => menu.item(copy("Copy full path", full)),
        None => menu,
    }
}

/// The menu of a changed file, or one outside the diff: open it, in
/// the editor too, mark it reviewed, show only what is near it, hide its
/// folder, copy its path, discard its changes.
pub fn file_menu(menu: PopupMenu, model: &Entity<Model>, path: &str, cx: &App) -> PopupMenu {
    let m = model.read(cx);
    let changed = m
        .graph
        .as_ref()
        .is_some_and(|g| g.files.iter().any(|f| f.path() == path));
    let p = path.to_string();
    let mut menu = menu.item(act("Open", model, move |m, cx| {
        m.select(Some(p.clone()), cx)
    }));
    let p = path.to_string();
    menu = menu.item(act("Open in editor", model, move |m, cx| {
        m.open_in_editor(p.clone(), 1, cx)
    }));
    if !changed {
        return copy_paths(menu.separator(), m, path);
    }
    if m.can_review(path) {
        let on = !m.reviewed_set().contains(path);
        let label = if on {
            "Mark reviewed"
        } else {
            "Mark not reviewed"
        };
        let p = path.to_string();
        menu = menu.item(act(label, model, move |m, cx| m.set_reviewed(&p, on, cx)));
    }
    menu = menu.separator();
    let p = path.to_string();
    let close_up = m.close_up() && m.selected.as_deref() == Some(path);
    menu = menu.item(
        act("Close-up", model, move |m, cx| {
            m.select(Some(p.clone()), cx);
            if !m.close_up() {
                m.toggle_close_up(cx);
            }
        })
        .checked(close_up),
    );
    let p = path.to_string();
    menu = menu.item(act("Show only files near it", model, move |m, cx| {
        let focus = Focus {
            path: p.clone(),
            hops: m.filters.filters.focus.as_ref().map_or(1, |f| f.hops),
        };
        m.change_filters(|f| f.focus = Some(focus), cx);
    }));
    let dir = dir_of(path).to_string();
    if !dir.is_empty() {
        menu = menu.item(hide_folders(
            &format!("Hide {}/", last_name(&dir)),
            model,
            vec![dir],
        ));
    }
    menu = copy_paths(menu.separator(), m, path);
    if uncommitted(m, path) {
        let p = path.to_string();
        menu = menu
            .separator()
            .item(act("Discard changes…", model, move |m, cx| {
                m.discard_file(&p, cx)
            }));
    }
    menu
}

/// An item that leaves `dirs` out with the filters.
pub fn hide_folders(label: &str, model: &Entity<Model>, dirs: Vec<String>) -> PopupMenuItem {
    act(label.to_string(), model, move |m, cx| {
        let dirs = dirs.clone();
        m.change_filters(|f| f.folders.extend(dirs), cx)
    })
}

/// The folders of the changed files in `dir` and under it.
pub fn folders_under(model: &Model, dir: &str) -> Vec<String> {
    let Some(graph) = &model.graph else {
        return vec![];
    };
    let mut dirs: Vec<String> = graph
        .files
        .iter()
        .map(|f| dir_of(f.path()))
        .filter(|d| *d == dir || d.starts_with(&format!("{dir}/")))
        .map(str::to_string)
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Whether `path` has uncommitted changes that Discard can take away.
fn uncommitted(model: &Model, path: &str) -> bool {
    model
        .at(path)
        .is_some_and(|at| at.range == DiffRange::Uncommitted)
}

/// The last name in a path: `b` of `a/b`.
pub fn last_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::last_name;

    #[test]
    fn last_name_is_after_the_last_slash() {
        assert_eq!(last_name("a/b/c"), "c");
        assert_eq!(last_name("c"), "c");
    }
}
