//! Git: fetch, pull, push, commit, discard and undo.
//!
//! - The **Git** button sits in the range drawer's header. It shows
//!   `↓2` to pull and `↑1` to push. A click opens the menu.
//! - **Commit…** and **Discard…** open a dialog over the tab. The file
//!   panel has **Discard…** for one file.
//! - A note at the bottom says what an action did, with **Undo** after a
//!   discard.
//!
//! - [`data`]: what the server answers (no GPUI).
//! - [`logic`]: what the menu and dialogs say (no GPUI).
//! - [`dialogs`]: the commit form and the discard dialog.

pub mod data;
pub mod dialogs;
pub mod logic;
#[cfg(all(test, feature = "shot"))]
mod tests;

use std::time::Duration;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::graph::{DiffRange, FileNode};
use crate::keys::Close;
use crate::repo::model::{Dialog, Model};
use crate::theme::Palette;
use crate::widgets::{spot, toast};
use dialogs::{CommitForm, Discard};
use logic::{Action, RepoFile};

/// Git's part of a tab's model.
#[derive(Default)]
pub struct State {
    /// The menu shows.
    pub menu_open: bool,
    /// The row the keys are on, among those that can be picked: Fetch
    /// when it opens.
    pub lit: usize,
    /// The fetch, pull or push that runs.
    pub running: Option<Action>,
    /// What the last action did, at the bottom.
    pub note: Option<Note>,
    /// The dialog, while `Dialog::Git` shows.
    pub dialog: Option<GitDialog>,
    /// Undo runs.
    pub undoing: bool,
    /// The load after a git action is quiet: it keeps the view where it
    /// is.
    pub(crate) quiet: bool,
    /// Counts the notes, so an old timer leaves a new note up.
    shown: usize,
    /// The repo it acts on, by its index in the tab: the range drawer's,
    /// or the file's whose changes go.
    pub repo: usize,
}

/// What a git action did, for the note at the bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub message: String,
    pub error: bool,
    /// After a discard that can be undone.
    pub undo: bool,
    n: usize,
}

/// The git dialog that shows.
pub enum GitDialog {
    Commit(Entity<CommitForm>),
    Discard(Discard),
}

impl Model {
    /// The repo's uncommitted files, for commit and discard. `None`
    /// unless the range is uncommitted changes.
    pub fn git_files(&self) -> Option<Vec<RepoFile>> {
        let repo = self.repo_at(self.git.repo);
        let files = repo.graph.as_ref().map(|g| &g.files[..]).unwrap_or(&[]);
        logic::repo_files(
            &repo.key,
            repo.range.as_ref(),
            files.iter().map(|f| &**f),
            &self.reviewed_paths(),
        )
    }

    pub fn toggle_git_menu(&mut self, cx: &mut Context<Self>) {
        self.git.repo = self.range.repo;
        self.git.menu_open = !self.git.menu_open && self.repo_at(self.git.repo).info.is_some();
        self.git.lit = 0;
        cx.notify();
    }

    pub fn close_git_menu(&mut self, cx: &mut Context<Self>) {
        if self.git.menu_open {
            self.git.menu_open = false;
            cx.notify();
        }
    }

    /// Fetches, pulls or pushes, off the main thread.
    pub fn run_git(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.git.running.is_some() {
            return;
        }
        self.git.menu_open = false;
        self.git.running = Some(action);
        let source = self.repo_at(self.git.repo);
        let (server, repo) = (self.server.clone(), source.path.clone());
        let name = source.name.clone();
        let work = cx.background_spawn(async move { api::git::run(&server, &repo, action.id()) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| {
                m.git.running = None;
                match result {
                    Ok(done) => m.git_done(done.message, false, false, cx),
                    Err(e) => m.git_done(format!("{name}: {e:#}"), true, false, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens the commit dialog for the uncommitted files.
    pub fn open_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(files) = self.git_files().filter(|f| !f.is_empty()) else {
            return;
        };
        self.git.menu_open = false;
        let model = cx.entity().downgrade();
        let form = cx.new(|cx| CommitForm::new(model, files, window, cx));
        self.git.dialog = Some(GitDialog::Commit(form));
        self.open_dialog(Dialog::Git, cx);
    }

    /// Asks before throwing away `files`' changes.
    pub fn open_discard(&mut self, files: Vec<RepoFile>, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }
        self.git.menu_open = false;
        self.git.dialog = Some(GitDialog::Discard(Discard::new(files)));
        self.open_dialog(Dialog::Git, cx);
    }

    /// Asks before throwing away one file's changes.
    pub fn discard_file(&mut self, path: &str, cx: &mut Context<Self>) {
        self.git.repo = self.part_of(path).unwrap_or(0);
        let file = self
            .git_files()
            .into_iter()
            .flatten()
            .find(|f| f.canvas_path == path);
        if let Some(file) = file {
            self.open_discard(vec![file], cx);
        }
    }

    /// Closes the git dialog.
    pub fn close_git_dialog(&mut self, cx: &mut Context<Self>) {
        self.git.dialog = None;
        if self.dialog == Some(Dialog::Git) {
            self.dialog = None;
        }
        cx.notify();
    }

    /// After a git action: say what it did, and load the repo as it is
    /// now.
    pub fn git_done(&mut self, message: String, error: bool, undo: bool, cx: &mut Context<Self>) {
        self.git.shown += 1;
        let n = self.git.shown;
        self.git.note = Some(Note {
            message,
            error,
            undo,
            n,
        });
        if !error {
            let ms = if undo { logic::UNDO_MS } else { logic::NOTE_MS };
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                let _ = this.update(cx, |m, cx| {
                    if m.git.note.as_ref().is_some_and(|note| note.n == n) {
                        m.git.note = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        // The same range: a clean repo would otherwise open on its last
        // commit.
        self.keep_ranges();
        self.git.quiet = true;
        self.reload(cx);
        // A pull or a commit may bring new commits to step through.
        self.refresh_steps(cx);
        cx.notify();
    }

    pub fn dismiss_git_note(&mut self, cx: &mut Context<Self>) {
        self.git.note = None;
        cx.notify();
    }

    /// Puts back what the last discard threw away.
    pub fn undo_discard(&mut self, cx: &mut Context<Self>) {
        if self.git.undoing {
            return;
        }
        self.git.undoing = true;
        let (server, repo) = (
            self.server.clone(),
            self.repo_at(self.git.repo).path.clone(),
        );
        let work = cx.background_spawn(async move { api::git::undo_discard(&server, &repo) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| {
                m.git.undoing = false;
                match result {
                    Ok(done) => m.git_done(done.message, false, false, cx),
                    Err(e) => m.git_done(format!("{e:#}"), true, false, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }
}

/// A hover note.
fn tip(text: String) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

/// The Git button's branch icon: three dots and two lines.
fn icon(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| {
                point(
                    bounds.origin.x + px(x * 18.0 / 24.0),
                    bounds.origin.y + px(y * 18.0 / 24.0),
                )
            };
            let w = px(1.4);
            // The lines: down the left, and a curve in from the right.
            let mut line = PathBuilder::stroke(w);
            line.move_to(at(6.0, 8.5));
            line.line_to(at(6.0, 15.5));
            line.move_to(at(18.0, 10.5));
            line.curve_to(at(7.0, 16.0), at(17.0, 15.5));
            if let Ok(path) = line.build() {
                window.paint_path(path, color);
            }
            for (x, y) in [(6.0, 6.0), (6.0, 18.0), (18.0, 8.0)] {
                let mut ring = PathBuilder::stroke(w);
                let r = 2.5;
                ring.move_to(at(x + r, y));
                ring.arc_to(
                    point(px(r * 0.75), px(r * 0.75)),
                    px(0.0),
                    false,
                    true,
                    at(x - r, y),
                );
                ring.arc_to(
                    point(px(r * 0.75), px(r * 0.75)),
                    px(0.0),
                    false,
                    true,
                    at(x + r, y),
                );
                if let Ok(path) = ring.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .flex_none()
    .size(px(18.0))
}

/// The Git button: what runs, or `Git` with `↓2` to pull and `↑1` to
/// push. It goes in the range drawer's header.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> AnyElement {
    let m = model.read(cx);
    // The repo of the range drawer it is in.
    let info = m.repo_at(m.range.repo).info.as_ref();
    let sync = info.and_then(|i| i.sync.clone()).unwrap_or_default();
    let open = m.git.menu_open;
    let title = logic::button_title(info);
    let running = m.git.running;
    let ready = info.is_some();
    let toggle = model.clone();
    let count = |text: String, color: Hsla| {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .child(text)
    };
    spot(
        div()
            .id("git")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .text_size(px(13.0))
            .text_color(if open { pal.text } else { pal.muted })
            .when(open, |el| el.bg(pal.surface_2))
            .when(ready, |el| {
                el.cursor_pointer()
                    .hover(|el| el.text_color(pal.text))
                    .on_click(move |_, _, cx| toggle.update(cx, |m, cx| m.toggle_git_menu(cx)))
            })
            .tooltip(tip(title))
            .child(icon(if open { pal.text } else { pal.muted }))
            .map(|el| match running {
                Some(action) => el.child(action.verb()),
                None => el
                    .child("Git")
                    .when(sync.behind > 0, |el| {
                        el.child(count(format!("↓{}", sync.behind), pal.accent))
                    })
                    .when(sync.ahead > 0, |el| {
                        el.child(count(format!("↑{}", sync.ahead), pal.added))
                    }),
            }),
        "git",
    )
    .into_any_element()
}

/// A row in the menu.
fn item(
    name: &'static str,
    label: impl IntoElement,
    title: String,
    enabled: bool,
    color: Hsla,
    pal: Palette,
) -> Stateful<Div> {
    spot(
        div()
            .id(name)
            .flex()
            .items_center()
            .gap(px(8.0))
            .mx(px(4.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .text_color(if enabled { color } else { pal.muted })
            .when(enabled, |el| {
                el.cursor_pointer().hover(|el| el.bg(pal.surface_2))
            })
            .when(!title.is_empty(), |el| el.tooltip(tip(title)))
            .child(label),
        name,
    )
}

/// The menu, when it shows: over the drawer, below the Git button, and
/// a layer under it that closes it on a click anywhere else in the
/// drawer. One line in the drawer, after its body.
/// What a row of the menu does.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Run(Action),
    Commit,
    Discard,
}

/// The rows that can be picked now, in order.
fn picks(m: &Model) -> Vec<Pick> {
    let info = m.repo_at(m.git.repo).info.as_ref();
    let busy = m.git.running.is_some();
    let mut out: Vec<Pick> = logic::items(info)
        .into_iter()
        .filter(|it| it.disabled.is_none() && !busy)
        .map(|it| Pick::Run(it.action))
        .collect();
    if logic::no_uncommitted(m.git_files().as_deref()).is_none() {
        out.extend([Pick::Commit, Pick::Discard]);
    }
    out
}

/// Does what a row does.
fn pick(model: &Entity<Model>, p: Pick, window: &mut Window, cx: &mut App) {
    model.update(cx, |m, cx| match p {
        Pick::Run(action) => m.run_git(action, cx),
        Pick::Commit => m.open_commit(window, cx),
        Pick::Discard => {
            let files = m.git_files().unwrap_or_default();
            m.open_discard(files, cx)
        }
    })
}

pub fn menu(
    model: &Entity<Model>,
    pal: Palette,
    mono: SharedString,
    cx: &App,
) -> Option<AnyElement> {
    let m = model.read(cx);
    if !m.git.menu_open {
        return None;
    }
    let info = m.repo_at(m.git.repo).info.as_ref();
    let line = logic::branch_line(info);
    let files = m.git_files();
    let why_not = logic::no_uncommitted(files.as_deref());
    let busy = m.git.running.is_some();
    let lit = picks(m).get(m.git.lit).copied();
    let code = |text: String| {
        div()
            .font_family(mono.clone())
            .text_size(px(13.0))
            .child(text)
    };
    let branch = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap(px(4.0))
        .px(px(14.0))
        .pt(px(6.0))
        .pb(px(8.0))
        .text_color(pal.text)
        .map(|el| match &line.branch {
            Some(b) => el.child(code(b.clone())),
            None => el.child("Detached HEAD"),
        })
        .map(|el| match &line.upstream {
            Some(up) => el
                .child(div().text_color(pal.muted).child("tracks"))
                .child(div().text_color(pal.muted).child(code(up.clone()))),
            None if line.untracked => {
                el.child(div().text_color(pal.muted).child("tracks no remote branch"))
            }
            None => el,
        });
    let actions = logic::items(info).into_iter().map(|it| {
        let enabled = it.disabled.is_none() && !busy;
        let title = it.disabled.clone().unwrap_or(it.title.clone());
        let name = match it.action {
            Action::Fetch => "git-fetch",
            Action::Pull => "git-pull",
            Action::Push => "git-push",
        };
        let run = model.clone();
        let label = div()
            .flex()
            .gap(px(8.0))
            .child(it.label)
            .children(it.count.map(|c| {
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.muted)
                    .child(c)
            }));
        item(name, label, title, enabled, pal.text, pal)
            .when(lit == Some(Pick::Run(it.action)), |el| el.bg(pal.surface_2))
            .when(enabled, |el| {
                el.on_click(move |_, _, cx| run.update(cx, |m, cx| m.run_git(it.action, cx)))
            })
    });
    let commit = model.clone();
    let discard = model.clone();
    let all = files.clone().unwrap_or_default();
    let popover = div()
        .id("git-menu")
        .absolute()
        .top(px(44.0))
        .right(px(56.0))
        .min_w(px(240.0))
        .max_w(px(360.0))
        .py(px(4.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .shadow_lg()
        .text_size(px(14.0))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(branch)
        .children(actions)
        .child(div().h(px(1.0)).mx(px(6.0)).my(px(4.0)).bg(pal.border))
        .child(
            item(
                "git-commit",
                "Commit…",
                why_not
                    .unwrap_or("Commit the changed files on the canvas")
                    .into(),
                why_not.is_none(),
                pal.text,
                pal,
            )
            .when(lit == Some(Pick::Commit), |el| el.bg(pal.surface_2))
            .when(why_not.is_none(), |el| {
                el.on_click(move |_, window, cx| {
                    commit.update(cx, |m, cx| m.open_commit(window, cx))
                })
            }),
        )
        .child(
            item(
                "git-discard",
                "Discard all changes…",
                why_not
                    .unwrap_or("Throw away every uncommitted change on the canvas")
                    .into(),
                why_not.is_none(),
                pal.removed,
                pal,
            )
            .when(lit == Some(Pick::Discard), |el| el.bg(pal.surface_2))
            .when(why_not.is_none(), |el| {
                el.on_click(move |_, _, cx| {
                    let files = all.clone();
                    discard.update(cx, |m, cx| m.open_discard(files, cx))
                })
            }),
        );
    let close = model.clone();
    Some(
        div()
            .id("git-menu-layer")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                close.update(cx, |m, cx| m.close_git_menu(cx));
            })
            .child(popover)
            .into_any_element(),
    )
}

/// **Discard…** in the file panel's header, for an uncommitted file.
pub fn discard_button(
    model: &Entity<Model>,
    file: &FileNode,
    range: &DiffRange,
    pal: Palette,
) -> Option<AnyElement> {
    if *range != DiffRange::Uncommitted {
        return None;
    }
    let model = model.clone();
    let path = file.path().to_string();
    Some(
        spot(
            crate::widgets::icon_button("discard-file", crate::icons::DISCARD, pal.removed, pal)
                .tooltip(tip("Discard changes…".into()))
                .on_click(move |_, _, cx| model.update(cx, |m, cx| m.discard_file(&path, cx))),
            "discard-file",
        )
        .into_any_element(),
    )
}

/// The dialog that shows, if any. Its line in `Tab::dialog`.
pub fn dialog_of(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    dialogs::dialog(model, pal, cx)
}

/// The note at the bottom, with Undo after a discard. Its line in
/// `Tab::toasts`.
pub fn toast_of(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let note = m.git.note.as_ref()?;
    let undoing = m.git.undoing;
    let close = model.clone();
    let undo = model.clone();
    let body = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(div().flex_1().min_w_0().child(note.message.clone()))
        .when(note.undo, |el| {
            el.child(spot(
                div()
                    .id("git-undo")
                    .flex_none()
                    .px_2()
                    .py(px(2.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(pal.border)
                    .bg(pal.surface_2)
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .hover(|el| el.border_color(pal.accent))
                    .child(if undoing { "Undoing…" } else { "Undo" })
                    .on_click(move |_, _, cx| undo.update(cx, |m, cx| m.undo_discard(cx))),
                "git-undo",
            ))
        });
    let dot = if note.error { pal.removed } else { pal.added };
    Some(
        toast(
            "close-git-note",
            dot,
            pal,
            Box::new(move |_, cx| close.update(cx, |m, cx| m.dismiss_git_note(cx))),
            body,
        )
        .into_any_element(),
    )
}

/// Git's keys, on the tab's root: Esc closes the menu before anything
/// else.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>, cx: &App) -> E {
    // Enter presses Discard in its dialog, as a focused button does.
    if matches!(model.read(cx).git.dialog, Some(GitDialog::Discard(_)))
        && model.read(cx).dialog == Some(crate::repo::model::Dialog::Git)
    {
        let model = model.clone();
        return el.capture_key_down(move |e: &KeyDownEvent, _, cx| {
            if e.keystroke.key == "enter" && !e.keystroke.modifiers.modified() {
                cx.stop_propagation();
                model.update(cx, |m, cx| m.discard_now(cx));
            }
        });
    }
    if !model.read(cx).git.menu_open {
        return el;
    }
    let model = model.clone();
    let keyed = model.clone();
    let el = el.capture_action(move |_: &Close, _, cx| {
        cx.stop_propagation();
        model.update(cx, |m, cx| m.close_git_menu(cx));
    });
    // Up, Down and Tab move through the rows; Enter picks one.
    crate::widgets::menu_keys(el, move |key, window, cx| {
        let rows = picks(keyed.read(cx));
        let at = key.moved(keyed.read(cx).git.lit, rows.len());
        if key == crate::widgets::MenuKey::Pick {
            if let Some(&p) = rows.get(at) {
                pick(&keyed, p, window, cx);
            }
            return;
        }
        keyed.update(cx, |m, cx| {
            m.git.lit = at;
            cx.notify();
        });
    })
}
