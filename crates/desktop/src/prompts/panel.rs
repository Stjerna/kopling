//! Settings › Prompts: a box for each prompt kopling sends to agents,
//! in `agent-prompts/` in the config folder, with the placeholders it
//! fills in, Save, Undo changes and Reset to kopling's own. A file
//! changed by hand shows, unless you are editing it: then a note says so.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{INTRO, Prompt, PromptEdit, PromptKind};
use crate::api;
use crate::settings::look::{self, Look};
use crate::settings::{Changed, Slot};
use crate::theme::Palette;

/// The Prompts section, for `settings::slot`.
pub fn view(slot: &Slot, window: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    cx.new(|cx| PromptPanel::new(slot, window, cx)).into()
}

/// One prompt's box.
struct PromptBox {
    edit: PromptEdit,
    text: Entity<TextareaState>,
    busy: bool,
    error: Option<String>,
    saved: bool,
    open_error: Option<String>,
}

pub struct PromptPanel {
    slot: Slot,
    boxes: Vec<PromptBox>,
    error: Option<String>,
    loaded: bool,
    _subs: Vec<Subscription>,
}

impl PromptPanel {
    fn new(slot: Slot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Read again when a file changes, by hand too.
        let subs =
            vec![cx.observe_global_in::<Changed>(window, |this, window, cx| this.read(window, cx))];
        let mut this = PromptPanel {
            slot,
            boxes: Vec::new(),
            error: None,
            loaded: false,
            _subs: subs,
        };
        this.read(window, cx);
        this
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move { api::prompts::all(&server) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(prompts) => this.take(prompts, window, cx),
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The server's prompts: new boxes, or new files in the old ones.
    fn take(&mut self, prompts: Vec<Prompt>, window: &mut Window, cx: &mut Context<Self>) {
        self.loaded = true;
        self.error = None;
        for prompt in prompts {
            match self
                .boxes
                .iter_mut()
                .find(|b| b.edit.prompt.kind == prompt.kind)
            {
                Some(b) => {
                    let typed = b.text.read(cx).value().to_string();
                    if let Some(text) = b.edit.take(prompt, &typed) {
                        b.text.update(cx, |t, cx| t.set_value(text, window, cx));
                    }
                }
                None => {
                    let rows = if prompt.kind == PromptKind::Reply {
                        3
                    } else {
                        8
                    };
                    let text = cx.new(|cx| TextareaState::new(window, cx).rows(rows));
                    let first = prompt.text.clone();
                    text.update(cx, |t, cx| t.set_value(first, window, cx));
                    let kind = prompt.kind;
                    self._subs
                        .push(cx.subscribe(&text, move |this, _, e: &InputEvent, cx| {
                            if let InputEvent::Change = e
                                && let Some(b) = this.find(kind)
                            {
                                b.saved = false;
                                cx.notify();
                            }
                        }));
                    self.boxes.push(PromptBox {
                        edit: PromptEdit::new(prompt),
                        text,
                        busy: false,
                        error: None,
                        saved: false,
                        open_error: None,
                    });
                }
            }
        }
    }

    fn find(&mut self, kind: PromptKind) -> Option<&mut PromptBox> {
        self.boxes.iter_mut().find(|b| b.edit.prompt.kind == kind)
    }

    /// Saves the text, or goes back to kopling's own with `reset`.
    fn save(&mut self, kind: PromptKind, reset: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.find(kind) else {
            return;
        };
        if b.busy {
            return;
        }
        let text = (!reset).then(|| b.text.read(cx).value().to_string());
        b.busy = true;
        b.error = None;
        b.saved = false;
        let server = self.slot.server.clone();
        let work =
            cx.background_spawn(async move { api::prompts::save(&server, kind, text.as_deref()) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(all) => {
                        if let Some(b) = this.find(kind) {
                            b.busy = false;
                            b.saved = true;
                        }
                        for prompt in all {
                            if let Some(b) = this.find(prompt.kind) {
                                // Only the saved one is put in step; the
                                // others keep what is typed.
                                if prompt.kind == kind {
                                    b.edit.prompt = prompt;
                                    let text = b.edit.sync();
                                    b.text.update(cx, |t, cx| t.set_value(text, window, cx));
                                } else {
                                    let typed = b.text.read(cx).value().to_string();
                                    if let Some(text) = b.edit.take(prompt, &typed) {
                                        b.text.update(cx, |t, cx| t.set_value(text, window, cx));
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if let Some(b) = this.find(kind) {
                            b.busy = false;
                            b.error = Some(format!("{e:#}"));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Undo changes: the file's text again.
    fn undo(&mut self, kind: PromptKind, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = self.find(kind) {
            let text = b.edit.sync();
            b.text.update(cx, |t, cx| t.set_value(text, window, cx));
            cx.notify();
        }
    }

    fn prompt_box(
        &self,
        b: &PromptBox,
        pal: Palette,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let kind = b.edit.prompt.kind;
        let (name, hint) = kind.about();
        let text = b.text.read(cx).value().to_string();
        let changed = b.edit.changed(&text);
        let id = kind.id();
        let note = |text: String| {
            div()
                .px(px(10.0))
                .py_2()
                .rounded(px(6.0))
                .bg(pal.surface_2)
                .text_size(px(13.0))
                .child(text)
        };
        let actions =
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .when(b.saved, |el| {
                    el.child(look::good("Saved", pal)).child(div().flex_1())
                })
                .when(b.edit.prompt.yours, |el| {
                    el.child(
                        look::button(
                            format!("prompt-reset:{id}"),
                            "Reset to kopling's own",
                            Look::Plain,
                            !b.busy,
                            pal,
                        )
                        .when(!b.busy, |el| {
                            el.on_click(cx.listener(move |this, _, window, cx| {
                                this.save(kind, true, window, cx)
                            }))
                        }),
                    )
                })
                .when(changed, |el| {
                    el.child(
                        look::button(
                            format!("prompt-undo:{id}"),
                            "Undo changes",
                            Look::Plain,
                            !b.busy,
                            pal,
                        )
                        .when(!b.busy, |el| {
                            el.on_click(
                                cx.listener(move |this, _, window, cx| this.undo(kind, window, cx)),
                            )
                        }),
                    )
                })
                .child({
                    let on = !b.busy && changed;
                    look::button(
                        format!("prompt-save:{id}"),
                        crate::widgets::steady(
                            if b.busy { "Saving…" } else { "Save" },
                            &["Saving…", "Save"],
                        ),
                        Look::Primary,
                        on,
                        pal,
                    )
                    .when(on, |el| {
                        el.on_click(cx.listener(move |this, _, window, cx| {
                            this.save(kind, false, window, cx)
                        }))
                    })
                });
        let placeholders =
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(b.edit.prompt.placeholders.iter().map(|p| {
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(13.0))
                        .child(
                            div()
                                .flex_none()
                                .font_family(mono.clone())
                                .child(format!("{{{}}}", p.name)),
                        )
                        .child(div().text_color(pal.muted).child(p.about.clone()))
                }));
        let this = cx.entity().downgrade();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pb_4()
            .border_b_1()
            .border_color(pal.border)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .child(look::heading(name))
                    .child(look::hint(
                        if b.edit.prompt.yours {
                            "Yours"
                        } else {
                            "kopling's own"
                        },
                        pal,
                    )),
            )
            .child(look::hint(hint, pal))
            .child(crate::widgets::spot(
                look::field(pal, mono.clone())
                    .bg(pal.bg)
                    .child(Textarea::new(&b.text).appearance(false)),
                format!("prompt-text:{id}"),
            ))
            .child(placeholders)
            .when(b.edit.moved(&text), |el| {
                el.child(note(
                    "The file changed while you edited. Undo changes to see it, or Save to \
                     keep yours."
                        .to_string(),
                ))
            })
            .children(b.edit.warning(&text).map(|w| note(w.to_string())))
            .children(b.error.clone().map(|e| look::error(e, pal)))
            .child(actions)
            .children(b.edit.prompt.path.clone().map(|path| {
                look::file_line(
                    &self.slot,
                    &path,
                    kind.file(),
                    b.edit.file_label(),
                    b.open_error.clone(),
                    move |e, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if let Some(b) = this.find(kind) {
                                b.open_error = e;
                            }
                            cx.notify();
                        });
                    },
                    pal,
                    mono.clone(),
                )
            }))
    }
}

impl Render for PromptPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let boxes: Vec<Div> = self
            .boxes
            .iter()
            .map(|b| self.prompt_box(b, pal, mono.clone(), cx))
            .collect();
        div()
            .id("prompt-panel")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pt_1()
            .pb_4()
            .child(look::hint(INTRO, pal))
            .when(!self.loaded && self.error.is_none(), |el| {
                el.child(look::hint("Loading…", pal))
            })
            .children(self.error.clone().map(|e| look::error(e, pal)))
            .children(boxes)
    }
}
