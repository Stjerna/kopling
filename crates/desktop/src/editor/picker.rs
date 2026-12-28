//! The editors to pick from, and **Use this editor**. A view of its own,
//! so a dialog can hold it now, and the Settings dialog's Editor page
//! later:
//!
//! ```ignore
//! let picker = cx.new(|cx| EditorPicker::new(server, editors, on_picked, on_cancel, cx));
//! ```
//!
//! `on_picked` gets the server's answer once the pick is saved; keep it
//! in `Model::editor.editors`, so the open button names the editor.

use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::logic::shown_pick;
use crate::api;
use crate::api::editor::{CUSTOM, Choice, Editors};
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::spot;

/// Called with the saved pick.
pub type OnPicked = Rc<dyn Fn(Editors, &mut Window, &mut App)>;
/// Called on Cancel.
pub type OnCancel = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct EditorPicker {
    server: Server,
    /// `None` while they load.
    editors: Option<Editors>,
    /// The editor clicked, if any.
    clicked: Option<String>,
    /// The field for the user's own command, made when it first shows.
    command: Option<Entity<InputState>>,
    /// The editors not found here show.
    missing_open: bool,
    error: Option<String>,
    saving: bool,
    on_picked: OnPicked,
    on_cancel: OnCancel,
    /// Takes the keys when it shows, so the arrows move the pick and
    /// Enter saves it.
    focus: FocusHandle,
    focused: bool,
    _subs: Vec<Subscription>,
}

impl EditorPicker {
    /// Shows `editors` at once, and looks them up again: new installs
    /// show.
    pub fn new(
        server: Server,
        editors: Option<Editors>,
        on_picked: OnPicked,
        on_cancel: OnCancel,
        cx: &mut Context<Self>,
    ) -> Self {
        let asked = server.clone();
        let work = cx.background_spawn(async move { api::editor::editors(&asked) });
        cx.spawn(async move |this, cx| {
            if let Ok(editors) = work.await {
                let _ = this.update(cx, |this, cx| {
                    this.editors = Some(editors);
                    cx.notify();
                });
            }
        })
        .detach();
        EditorPicker {
            server,
            editors,
            clicked: None,
            command: None,
            missing_open: false,
            error: None,
            saving: false,
            on_picked,
            on_cancel,
            focus: cx.focus_handle(),
            focused: false,
            _subs: Vec::new(),
        }
    }

    fn picked(&self) -> String {
        shown_pick(self.editors.as_ref(), self.clicked.as_deref())
    }

    /// The editors to pick from, in order: those found, then your own
    /// command.
    fn ids(&self) -> Vec<String> {
        let found = self
            .editors
            .iter()
            .flat_map(|e| &e.editors)
            .filter(|e| e.found);
        found
            .map(|e| e.id.clone())
            .chain([CUSTOM.to_string()])
            .collect()
    }

    /// Up and Down move the pick; Enter saves it. The arrows stay the
    /// command field's while it has the focus.
    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.modified() {
            return;
        }
        let in_field = self
            .command
            .as_ref()
            .is_some_and(|f| f.read(cx).focus_handle(cx).is_focused(window));
        let way: isize = match k.key.as_str() {
            "down" | "right" if !in_field => 1,
            "up" | "left" if !in_field => -1,
            "enter" if !in_field => {
                cx.stop_propagation();
                self.save(window, cx);
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        let ids = self.ids();
        let at = ids.iter().position(|id| *id == self.picked()).unwrap_or(0) as isize;
        let next = (at + way).rem_euclid(ids.len() as isize) as usize;
        self.click(ids[next].clone(), cx);
    }

    fn click(&mut self, id: String, cx: &mut Context<Self>) {
        self.clicked = Some(id);
        cx.notify();
    }

    /// Saves the pick with the server, which checks it can run.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.editors.is_none() {
            return;
        }
        let id = self.picked();
        let command = (id == CUSTOM).then(|| {
            self.command
                .as_ref()
                .map(|c| c.read(cx).value().to_string())
                .unwrap_or_default()
        });
        let choice = Choice { id, command };
        self.saving = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::editor::choose(&server, &choice) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(editors) => {
                    this.saving = false;
                    (this.on_picked.clone())(editors, window, cx);
                }
                Err(e) => {
                    this.saving = false;
                    this.error = Some(format!("{e:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The field for the user's own command, made and focused the first
    /// time it shows, with the saved command in it.
    fn command_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(field) = &self.command {
            return field.clone();
        }
        let saved = self
            .editors
            .as_ref()
            .and_then(|e| e.chosen.as_ref())
            .and_then(|c| c.command.clone())
            .unwrap_or_default();
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("kitty nvim +{line} {file}")
                .default_value(saved)
        });
        let sub = cx.subscribe_in(&field, window, |this, _, e: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = e {
                this.save(window, cx);
            }
        });
        self._subs.push(sub);
        field.update(cx, |f, cx| f.focus(window, cx));
        self.command = Some(field.clone());
        field
    }

    /// One editor to pick: a round button, its name, and a hint.
    fn option(
        &self,
        id: &str,
        name: String,
        hint: Option<&'static str>,
        on: bool,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picked = id.to_string();
        spot(
            div()
                .id(SharedString::from(format!("editor-{id}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(6.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|el| el.bg(pal.surface_2))
                .child(radio(on, pal))
                .child(name)
                .children(hint.map(|h| div().text_size(px(13.0)).text_color(pal.muted).child(h)))
                .on_click(cx.listener(move |this, _, _, cx| this.click(picked.clone(), cx))),
            format!("editor:{id}"),
        )
    }
}

/// A radio button, filled when on.
fn radio(on: bool, pal: Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.0))
        .rounded_full()
        .border_1()
        .border_color(if on { pal.accent } else { pal.muted })
        .when(on, |el| {
            el.child(div().size(px(8.0)).rounded_full().bg(pal.accent))
        })
}

/// A small button; `primary` is filled.
fn action(
    id: &'static str,
    label: impl IntoElement,
    primary: bool,
    enabled: bool,
    pal: Palette,
) -> Stateful<Div> {
    spot(
        div()
            .id(id)
            .flex_none()
            .px(px(14.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .text_size(px(14.0))
            .when(primary, |el| {
                el.bg(pal.accent)
                    .border_color(pal.accent)
                    .text_color(pal.bg)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!primary, |el| {
                el.bg(pal.surface_2)
                    .border_color(pal.border)
                    .text_color(pal.text)
            })
            .when(enabled, |el| {
                el.cursor_pointer()
                    .hover(move |el| el.border_color(pal.accent))
            })
            .when(!enabled, |el| el.opacity(0.5))
            .child(label),
        id,
    )
}

impl Render for EditorPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let picked = self.picked();
        let (found, missing): (Vec<_>, Vec<_>) = self
            .editors
            .as_ref()
            .map(|e| e.editors.clone())
            .unwrap_or_default()
            .into_iter()
            .partition(|e| e.found);
        let hint = |text: String| div().text_size(px(13.0)).text_color(pal.muted).child(text);
        let options: Vec<Stateful<Div>> = found
            .iter()
            .map(|e| {
                let hint = e.terminal.then_some("in a new terminal window");
                self.option(&e.id, e.name.clone(), hint, picked == e.id, pal, cx)
            })
            .collect();
        let own = self.option(
            CUSTOM,
            "My own command".into(),
            None,
            picked == CUSTOM,
            pal,
            cx,
        );
        let custom = (picked == CUSTOM).then(|| {
            let field = self.command_field(window, cx);
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .border_1()
                        .border_color(pal.border)
                        .bg(pal.surface_2)
                        .rounded(px(6.0))
                        .px_1()
                        .font_family(mono.clone())
                        .text_size(px(13.0))
                        .child(Input::new(&field).appearance(false)),
                )
                .child(div().text_size(px(13.0)).text_color(pal.muted).child(
                    crate::text::draw::flowing(
                        "editor-hint",
                        &crate::text::markdown(
                            "`{file}`, `{line}` and `{column}` are filled in. Without \
                                 `{file}`, the file goes last. For a terminal editor, start it \
                                 in a terminal, like the example.",
                        ),
                        &window.text_style().font(),
                        &crate::text::draw::Look {
                            // A hint: muted.
                            pal: crate::theme::Palette {
                                text: pal.muted,
                                ..pal
                            },
                            mono: mono.clone(),
                            size: px(13.0),
                            on_link: None,
                        },
                    ),
                ))
        });
        let missing_names = missing
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let enabled = !self.saving && self.editors.is_some();
        // The keys come here when it first shows, unless the command
        // field took them.
        if !self.focused {
            self.focused = true;
            if self.command.is_none() {
                window.focus(&self.focus, cx);
            }
        }
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_1()
            .when(self.editors.is_none(), |el| {
                el.child(hint("Looking for editors…".into()))
            })
            .when(self.editors.is_some() && found.is_empty(), |el| {
                el.child(hint("No editors found".into()))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(options)
                    .child(own),
            )
            .children(custom)
            .when(!missing.is_empty(), |el| {
                let open = self.missing_open;
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(spot(
                            div()
                                .id("editors-missing")
                                .flex()
                                .gap_1()
                                .text_size(px(13.0))
                                .text_color(pal.muted)
                                .cursor_pointer()
                                .hover(|el| el.text_color(pal.text))
                                .child(if open { "▾" } else { "▸" })
                                .child("Not found on this computer")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.missing_open = !this.missing_open;
                                    cx.notify();
                                })),
                            "editors-missing",
                        ))
                        .when(open, |el| {
                            el.child(hint(format!(
                                "{missing_names}. Install one, or put its command on your PATH."
                            )))
                        }),
                )
            })
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_size(px(13.0)).text_color(pal.removed).child(e)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        action("editor-cancel", "Cancel", false, true, pal).on_click(
                            cx.listener(|this, _, window, cx| (this.on_cancel.clone())(window, cx)),
                        ),
                    )
                    .child(
                        action(
                            "editor-use",
                            crate::widgets::steady(
                                if self.saving {
                                    "Saving…"
                                } else {
                                    "Use this editor"
                                },
                                &["Use this editor"],
                            ),
                            true,
                            enabled,
                            pal,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}
