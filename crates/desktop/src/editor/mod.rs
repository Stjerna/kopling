//! Open in editor: the file panel's button and **E**, each hunk's "Open
//! here", the picker the first time, and a note when opening fails.
//!
//! The server opens the file, as it is on disk, in the editor its
//! settings name (`/api/open`), so every tab has the same pick. The
//! picker is a view of its own, [`picker::EditorPicker`], so Settings can show it too.

pub mod data;
pub mod logic;
pub mod picker;

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

use crate::api;
use crate::api::editor::Editors;
use crate::repo::model::{Dialog, Model};
use crate::theme::Palette;
use crate::widgets::{OnClick, dialog, spot, toast};
use picker::EditorPicker;

/// How long the note that opening failed stays.
const NOTE_FOR: Duration = Duration::from_secs(8);

/// The tab's part: `Model::editor`.
#[derive(Default)]
pub struct State {
    /// The editors and the pick, once read. `None` until then.
    pub editors: Option<Editors>,
    /// The picker, while its dialog shows.
    pub picker: Option<Entity<EditorPicker>>,
    /// The file to open once an editor is picked: its path and line.
    then: Option<(String, u32)>,
    /// Why opening failed, and how many notes there were.
    note: Option<(String, usize)>,
    _hide: Option<Task<()>>,
}

impl Model {
    /// Reads the editors and the pick, so the button can name it.
    pub fn load_editors(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::editor::editors(&server) });
        cx.spawn(async move |this, cx| {
            if let Ok(editors) = work.await {
                let _ = this.update(cx, |m, cx| {
                    m.editor.editors = Some(editors);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Opens `path` at `line` (from 1) in the picked editor. With none
    /// picked yet, the server is asked again, since another tab may have
    /// picked one; then the picker shows, and the file opens once one is
    /// picked.
    pub fn open_in_editor(&mut self, path: String, line: u32, cx: &mut Context<Self>) {
        if self
            .editor
            .editors
            .as_ref()
            .is_some_and(|e| e.chosen.is_some())
        {
            self.send_to_editor(path, line, cx);
            return;
        }
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::editor::editors(&server) });
        cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |m, cx| {
                if let Ok(editors) = read {
                    m.editor.editors = Some(editors);
                }
                if m.editor
                    .editors
                    .as_ref()
                    .is_some_and(|e| e.chosen.is_some())
                {
                    m.send_to_editor(path, line, cx);
                } else {
                    m.pick_editor(Some((path, line)), cx);
                }
            });
        })
        .detach();
    }

    /// Asks the server to open the file, off the main thread.
    fn send_to_editor(&mut self, path: String, line: u32, cx: &mut Context<Self>) {
        let server = self.server.clone();
        // A canvas path: its repo, and its path there.
        let Some(at) = self.at(&path) else {
            return;
        };
        let (repo, path) = (at.repo, at.path);
        let work =
            cx.background_spawn(async move { api::editor::open(&server, &repo, &path, line) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| match result {
                Ok(()) => m.hide_editor_note(cx),
                Err(e) => m.editor_failed(format!("{e:#}"), cx),
            });
        })
        .detach();
    }

    /// Shows the picker. `then` is a file to open once one is picked.
    pub fn pick_editor(&mut self, then: Option<(String, u32)>, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let cancel = me.clone();
        let editors = self.editor.editors.clone();
        let server = self.server.clone();
        let picker = cx.new(|cx| {
            EditorPicker::new(
                server,
                editors,
                Rc::new(move |editors, _, cx| {
                    let _ = me.update(cx, |m, cx| m.editor_picked(editors, cx));
                }),
                Rc::new(move |_, cx| {
                    let _ = cancel.update(cx, |m, cx| m.close_editor_picker(cx));
                }),
                cx,
            )
        });
        self.editor.picker = Some(picker);
        self.editor.then = then;
        self.open_dialog(Dialog::Editor, cx);
    }

    /// Keeps the pick, closes the picker, and opens the file that waited.
    fn editor_picked(&mut self, editors: Editors, cx: &mut Context<Self>) {
        self.editor.editors = Some(editors);
        self.close_editor_picker(cx);
        if let Some((path, line)) = self.editor.then.take() {
            self.send_to_editor(path, line, cx);
        }
    }

    fn close_editor_picker(&mut self, cx: &mut Context<Self>) {
        self.editor.picker = None;
        if self.dialog == Some(Dialog::Editor) {
            self.dialog = None;
        }
        cx.notify();
    }

    /// Says why opening failed, for a while.
    fn editor_failed(&mut self, text: String, cx: &mut Context<Self>) {
        let n = self.editor.note.as_ref().map_or(0, |(_, n)| n + 1);
        self.editor.note = Some((text, n));
        self.editor._hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE_FOR).await;
            let _ = this.update(cx, |m, cx| {
                if m.editor.note.as_ref().is_some_and(|(_, k)| *k == n) {
                    m.hide_editor_note(cx);
                }
            });
        }));
        cx.notify();
    }

    fn hide_editor_note(&mut self, cx: &mut Context<Self>) {
        if self.editor.note.take().is_some() {
            cx.notify();
        }
    }
}

/// The file panel's button: "Open in editor…" until one is picked, then
/// its name. A click opens `path` at `line`.
pub fn open_button(
    model: &Entity<Model>,
    path: &str,
    line: u32,
    pal: Palette,
    cx: &App,
) -> Stateful<Div> {
    let label = logic::button_label(model.read(cx).editor.editors.as_ref());
    let note: SharedString = format!(
        "{label}: {}",
        logic::button_note(line, &crate::shortcuts::hint(cx, "open-in-editor"))
    )
    .into();
    let (model, path) = (model.clone(), path.to_string());
    spot(
        crate::widgets::icon_button("open-editor", crate::icons::OPEN, pal.text, pal)
            .tooltip(move |window, cx| Tooltip::new(note.clone()).build(window, cx))
            .on_click(move |_, _, cx| {
                let path = path.clone();
                model.update(cx, |m, cx| m.open_in_editor(path, line, cx));
            }),
        "open-editor",
    )
}

/// The picker as a dialog, "Open files in", while it shows.
pub fn dialog_of(
    model: &Entity<Model>,
    pal: Palette,
    on_close: OnClick,
    cx: &App,
) -> Option<AnyElement> {
    let picker = model.read(cx).editor.picker.clone()?;
    Some(dialog("Open files in", 480.0, pal, on_close, picker).into_any_element())
}

/// "Could not open the file: …", with Change editor…, while it shows.
pub fn toast_of(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let (text, _) = model.read(cx).editor.note.as_ref()?;
    let (hide, change) = (model.clone(), model.clone());
    let close: OnClick = Box::new(move |_, cx| hide.update(cx, |m, cx| m.hide_editor_note(cx)));
    let body = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(format!("Could not open the file: {text}")),
        )
        .child(spot(
            div()
                .id("change-editor")
                .flex_none()
                .px(px(10.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.surface_2)
                .text_size(px(13.0))
                .cursor_pointer()
                .hover(|el| el.border_color(pal.accent))
                .child("Change editor…")
                .on_click(move |_, _, cx| {
                    change.update(cx, |m, cx| {
                        m.hide_editor_note(cx);
                        m.pick_editor(None, cx);
                    })
                }),
            "change-editor",
        ));
    Some(toast("close-editor-note", pal.removed, pal, close, body).into_any_element())
}
