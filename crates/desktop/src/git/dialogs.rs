//! The commit form and the discard dialog.

use std::collections::HashMap;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Enter, InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::GitDialog;
use super::logic::{self, Picks, RepoFile};
use crate::api;
use crate::diff::links::{file_name, folder_hints};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::{dialog as frame, spot, steady};

/// The dialogs' width, as `.git-dialog`.
const WIDTH: f32 = 560.0;

/// The discard dialog's state.
pub struct Discard {
    pub files: Vec<RepoFile>,
    pub busy: bool,
    pub error: Option<String>,
}

impl Discard {
    pub fn new(files: Vec<RepoFile>) -> Self {
        Discard {
            files,
            busy: false,
            error: None,
        }
    }
}

impl Model {
    /// Throws the changes away, off the main thread. The dialog closes
    /// when it worked, and says why when it didn't.
    pub fn discard_now(&mut self, cx: &mut Context<Self>) {
        let Some(GitDialog::Discard(d)) = &mut self.git.dialog else {
            return;
        };
        if d.busy {
            return;
        }
        d.busy = true;
        d.error = None;
        let paths = logic::paths_of(&d.files);
        let (server, repo) = (
            self.server.clone(),
            self.repo_at(self.git.repo).path.clone(),
        );
        let work = cx.background_spawn(async move { api::git::discard(&server, &repo, &paths) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| match result {
                Ok(done) => {
                    if matches!(m.git.dialog, Some(GitDialog::Discard(_))) {
                        m.close_git_dialog(cx);
                    }
                    m.git_done(done.message, false, done.undo, cx);
                }
                Err(e) => {
                    if let Some(GitDialog::Discard(d)) = &mut m.git.dialog {
                        d.busy = false;
                        d.error = Some(format!("{e:#}"));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

/// The commit dialog: a message, the files to commit, and the button.
pub struct CommitForm {
    model: WeakEntity<Model>,
    files: Vec<RepoFile>,
    picks: Picks,
    message: Entity<TextareaState>,
    busy: bool,
    pub(super) error: Option<String>,
    /// The folders to show before names that clash.
    hints: HashMap<String, String>,
    _changes: Subscription,
}

impl CommitForm {
    pub fn new(
        model: WeakEntity<Model>,
        files: Vec<RepoFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 10)
                .placeholder("What does this change do?")
        });
        let changes = cx.subscribe(&message, |_, _, e: &InputEvent, cx| {
            if let InputEvent::Change = e {
                cx.notify();
            }
        });
        message.update(cx, |m, cx| m.focus(window, cx));
        let firsts: Vec<&str> = files.iter().map(|f| f.paths[0].as_str()).collect();
        let hints = folder_hints(&firsts);
        CommitForm {
            model,
            picks: Picks::all(&files),
            files,
            message,
            busy: false,
            error: None,
            hints,
            _changes: changes,
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let text = self.message.read(cx).value().to_string();
        let chosen = self.picks.chosen(&self.files);
        if !logic::ready(&text, chosen.len(), self.busy) {
            return;
        }
        let Some(model) = self.model.upgrade() else {
            return;
        };
        self.busy = true;
        self.error = None;
        let paths = logic::paths_of(chosen);
        let m = model.read(cx);
        let (server, repo) = (m.server.clone(), m.repo_at(m.git.repo).path.clone());
        let work =
            cx.background_spawn(async move { api::git::commit(&server, &repo, &paths, &text) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(done) => {
                    let _ = this.model.update(cx, |m, cx| {
                        m.close_git_dialog(cx);
                        m.git_done(done.message, false, false, cx);
                    });
                }
                Err(e) => {
                    this.busy = false;
                    this.error = Some(format!("{e:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn pick(&mut self, picks: Picks, cx: &mut Context<Self>) {
        self.picks = picks;
        cx.notify();
    }
}

/// A small button, like `.button.button-small`.
fn small(
    name: &'static str,
    label: impl Into<SharedString>,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    spot(
        div()
            .id(name)
            .flex_none()
            .px_2()
            .py(px(2.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_size(px(12.0))
            .text_color(if on { pal.text } else { pal.muted })
            .when(on, |el| {
                el.cursor_pointer().hover(|el| el.border_color(pal.accent))
            })
            .child(label.into()),
        name,
    )
}

/// A full-size button: plain, `primary` in the accent, or `danger` in
/// red, like `.button-primary` and `.button-danger`.
fn big(
    name: &'static str,
    label: impl IntoElement,
    look: Look,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    let (bg, border, text) = match look {
        Look::Plain => (pal.surface_2, pal.border, pal.text),
        Look::Primary => (pal.accent, pal.accent, pal.surface),
        Look::Danger => (pal.removed, pal.removed, pal.surface),
    };
    spot(
        div()
            .id(name)
            .flex_none()
            .px(px(14.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(text)
            .when(!on, |el| el.opacity(0.5))
            .when(on, |el| {
                el.cursor_pointer().hover(|el| match look {
                    Look::Plain => el.border_color(pal.accent),
                    _ => el.opacity(0.9),
                })
            })
            .child(label),
        name,
    )
}

#[derive(Clone, Copy)]
enum Look {
    Plain,
    Primary,
    Danger,
}

/// A file's status, in its color, as `.git-status`.
fn status(status: &str, pal: Palette) -> Div {
    div()
        .flex_none()
        .w(px(84.0))
        .text_size(px(12.0))
        .text_color(match status {
            "added" | "modified" | "deleted" | "renamed" => pal.status(status),
            _ => pal.muted,
        })
        .child(logic::status_label(status))
}

/// A file's name, with just enough of its folder to tell it apart.
fn path(f: &RepoFile, hints: &HashMap<String, String>, mono: SharedString, pal: Palette) -> Div {
    let first = &f.paths[0];
    let hint = hints.get(first.as_str()).cloned().unwrap_or_default();
    div()
        .flex()
        .min_w_0()
        .font_family(mono)
        .text_size(px(13.0))
        .when(!hint.is_empty(), |el| {
            el.child(div().text_color(pal.muted).child(hint))
        })
        .child(div().truncate().child(file_name(first).to_string()))
}

/// Why an action failed, as `.git-error`.
fn error(text: String, pal: Palette) -> Div {
    div()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(6.0))
        .bg(pal.removed_bg)
        .text_color(pal.removed)
        .child(text)
}

/// A list of files in a box that scrolls, as `.git-files`.
fn file_box(max: f32, pal: Palette) -> Stateful<Div> {
    div()
        .id("git-files")
        .flex()
        .flex_col()
        .max_h(px(max))
        .overflow_y_scroll()
        .py_1()
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
}

impl Render for CommitForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let chosen = self.picks.chosen(&self.files).len();
        let total = self.files.len();
        let reviewed = self.files.iter().filter(|f| f.reviewed).count();
        let text = self.message.read(cx).value().to_string();
        let ready = logic::ready(&text, chosen, self.busy);
        let label = |text: &'static str| div().font_weight(FontWeight::SEMIBOLD).child(text);
        let rows = self.files.iter().enumerate().map(|(i, f)| {
            let on = self.picks.has(&f.canvas_path);
            let path_of = f.canvas_path.clone();
            spot(
                div()
                    .id(("git-file", i))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(3.0))
                    .cursor_pointer()
                    .hover(|el| el.bg(pal.surface_2))
                    .child(crate::filters::panel::checkbox(on, false, pal))
                    .child(status(&f.status, pal))
                    .child(path(f, &self.hints, mono.clone(), pal).flex_1())
                    .when(f.reviewed, |el| {
                        el.child(div().flex_none().text_color(pal.added).child("✓"))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut picks = this.picks.clone();
                        picks.toggle(&path_of);
                        this.pick(picks, cx);
                    })),
                format!("git-file:{i}"),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .px_4()
            .pt_1()
            .capture_action(cx.listener(|this, e: &Enter, _, cx| {
                if e.secondary {
                    cx.stop_propagation();
                    this.submit(cx);
                }
            }))
            .child(label("Message"))
            .child(
                div()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(pal.border)
                    .bg(pal.bg)
                    .px_1()
                    .child(
                        Textarea::new(&self.message)
                            .appearance(false)
                            .disabled(self.busy),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .gap(px(6.0))
                            .child(label("Files"))
                            .child(
                                div()
                                    .text_color(pal.muted)
                                    .child(format!("{chosen} of {total}")),
                            ),
                    )
                    .child(small("git-all", "All", true, pal).on_click(cx.listener(
                        |this, _, _, cx| {
                            let all = Picks::all(&this.files);
                            this.pick(all, cx)
                        },
                    )))
                    .child(
                        small(
                            "git-reviewed",
                            format!("Reviewed only ({reviewed})"),
                            reviewed > 0,
                            pal,
                        )
                        .tooltip(super::tip("Only the files you marked reviewed".into()))
                        .when(reviewed > 0, |el| {
                            el.on_click(cx.listener(|this, _, _, cx| {
                                let only = Picks::reviewed(&this.files);
                                this.pick(only, cx)
                            }))
                        }),
                    ),
            )
            .child(file_box(320.0, pal).children(rows))
            .children(self.error.clone().map(|e| error(e, pal)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .pt_1()
                    .child(
                        crate::settings::look::with_enter_key(big(
                            "git-commit-now",
                            steady(logic::commit_label(chosen, self.busy), &["Committing…"]),
                            Look::Primary,
                            ready,
                            pal,
                        ))
                        .when(ready, |el| {
                            el.on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
                        }),
                    ),
            )
    }
}

/// The git dialog that shows, framed. `None` when there is none.
pub fn dialog(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let close = model.clone();
    let on_close = Box::new(move |_: &mut Window, cx: &mut App| {
        close.update(cx, |m, cx| m.close_git_dialog(cx))
    });
    Some(match m.git.dialog.as_ref()? {
        GitDialog::Commit(form) => {
            frame("Commit changes", WIDTH, pal, on_close, form.clone()).into_any_element()
        }
        GitDialog::Discard(d) => {
            let title = logic::discard_title(d.files.len());
            frame(title, WIDTH, pal, on_close, discard_body(model, d, pal, cx)).into_any_element()
        }
    })
}

/// What the discard dialog lists and says, and its buttons.
fn discard_body(model: &Entity<Model>, d: &Discard, pal: Palette, cx: &App) -> Div {
    let mono = cx.theme().mono_font_family.clone();
    let firsts: Vec<&str> = d.files.iter().map(|f| f.paths[0].as_str()).collect();
    let hints = folder_hints(&firsts);
    let rows = d.files.iter().map(|f| {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(3.0))
            .child(status(&f.status, pal))
            .child(path(f, &hints, mono.clone(), pal).flex_1())
    });
    let explain = logic::DISCARD_EXPLAIN.iter().map(|line| {
        div()
            .flex()
            .gap(px(8.0))
            .text_color(pal.muted)
            .child("•")
            .child(*line)
    });
    let cancel = model.clone();
    let discard = model.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .px_4()
        .pt_1()
        .child(file_box(240.0, pal).children(rows))
        .child(div().flex().flex_col().pl_1().children(explain))
        .children(d.error.clone().map(|e| error(e, pal)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .pt_1()
                .child(
                    big("git-cancel", "Cancel", Look::Plain, true, pal).on_click(
                        move |_, _, cx| cancel.update(cx, |m, cx| m.close_git_dialog(cx)),
                    ),
                )
                .child(
                    big(
                        "git-discard-now",
                        steady(
                            if d.busy { "Discarding…" } else { "Discard" },
                            &["Discarding…"],
                        ),
                        Look::Danger,
                        !d.busy,
                        pal,
                    )
                    .when(!d.busy, |el| {
                        el.on_click(move |_, _, cx| discard.update(cx, |m, cx| m.discard_now(cx)))
                    }),
                ),
        )
}
