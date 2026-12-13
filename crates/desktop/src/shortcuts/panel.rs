//! Settings › Keyboard shortcuts: every key, with **Change** and
//! **Reset** for yours, then this app's own, like Ctrl+T (Cmd+T on a
//! Mac), which you can change too, then the fixed ones. A change saves to
//! `keys` in settings.json and works at once.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::logic::{self, key_caps};
use super::{Current, apply, current};
use crate::api;
use crate::keys::MAC;
use crate::settings::data::ConfigFile;
use crate::settings::look::{self, Look};
use crate::settings::{Changed, Slot};
use crate::theme::Palette;
use crate::widgets::spot;

/// The section, for `settings::slot`.
pub fn view(slot: &Slot, window: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    cx.new(|cx| ShortcutsPanel::new(slot, window, cx)).into()
}

pub struct ShortcutsPanel {
    slot: Slot,
    /// The action waiting for its new key.
    changing: Option<&'static str>,
    error: Option<String>,
    file: Option<String>,
    open_error: Option<String>,
    _subs: Vec<Subscription>,
}

impl ShortcutsPanel {
    fn new(slot: Slot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.entity().downgrade();
        // Waits for the new key: caught before any shortcut, so nothing
        // else gets it, Esc too.
        let intercept = cx.intercept_keystrokes(move |e, window, cx| {
            let took = this
                .update(cx, |p, cx| p.pressed(&e.keystroke, window, cx))
                .unwrap_or(false);
            if took {
                cx.stop_propagation();
            }
        });
        let subs = vec![
            intercept,
            cx.observe_global::<Current>(|_, cx| cx.notify()),
            cx.observe_global_in::<Changed>(window, |this, _, cx| this.read_file(cx)),
        ];
        let mut panel = ShortcutsPanel {
            slot,
            changing: None,
            error: None,
            file: None,
            open_error: None,
            _subs: subs,
        };
        panel.read_file(cx);
        panel
    }

    /// Reads where settings.json is, and your keys, off the main thread.
    fn read_file(&mut self, cx: &mut Context<Self>) {
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move { api::settings::get(&server) });
        cx.spawn(async move |this, cx| {
            if let Ok(status) = work.await {
                let _ = this.update(cx, |this, cx| {
                    this.file = status.file.clone();
                    apply(status.keys, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// A key while waiting for one: true when it was taken.
    fn pressed(&mut self, k: &Keystroke, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.changing else {
            return false;
        };
        let key = k.key.as_str();
        // A modifier alone, as it goes down or up.
        if matches!(
            key,
            "shift" | "control" | "alt" | "platform" | "function" | "capslock"
        ) {
            return true;
        }
        let m = &k.modifiers;
        let held = m.control || m.alt || m.platform;
        match key {
            "escape" if !held => self.changing = None,
            "backspace" | "delete" if !held => {
                self.changing = None;
                self.save(id, Some(Vec::new()), cx);
            }
            // This app's own, like a new tab: with Ctrl or Alt.
            _ if logic::is_app(id) => self.pressed_app(id, k, cx),
            _ if held => self.error = Some(logic::held_error(MAC).into()),
            _ => {
                let name = logic::key_name(key, k.key_char.as_deref(), k.modifiers.shift);
                if logic::valid_key(&name) {
                    self.changing = None;
                    self.save(id, Some(vec![name]), cx);
                } else {
                    let shown = k.key_char.clone().unwrap_or_else(|| k.key.clone());
                    self.error = Some(format!(
                        "{shown} can't be a shortcut. Pick a letter, or a key like / or ]."
                    ));
                }
            }
        }
        cx.notify();
        true
    }

    /// A key for one of this app's own actions, which needs Ctrl or Alt,
    /// or on a Mac Cmd too. Off a Mac, Super is the desktop's.
    fn pressed_app(&mut self, id: &'static str, k: &Keystroke, cx: &mut Context<Self>) {
        let m = &k.modifiers;
        let held = m.control || m.alt || (MAC && m.platform);
        if !held || (!MAC && m.platform) {
            self.error = Some(logic::app_hold_error(MAC).into());
            return;
        }
        let name = logic::app_key_name(&k.key, m.platform, m.control, m.alt, m.shift);
        let shown = key_caps(&name, MAC).join(" ");
        if let Some(fixed) = logic::fixed_owner(&name, MAC) {
            self.error = Some(format!(
                "{shown} is taken: “{}”. Pick another key.",
                fixed.what
            ));
        } else if logic::valid_app_key(&name, MAC) {
            self.changing = None;
            self.save(id, Some(vec![name]), cx);
        } else {
            self.error = Some(logic::app_bad_key(&shown, MAC));
        }
    }

    /// Saves one action's keys, or resets it with `None`.
    fn save(&mut self, id: &'static str, keys: Option<Vec<String>>, cx: &mut Context<Self>) {
        self.error = None;
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move { api::settings::set_keys(&server, id, keys) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(status) => apply(status.keys, cx),
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn change(&mut self, id: Option<&'static str>, cx: &mut Context<Self>) {
        self.error = None;
        self.changing = id;
        cx.notify();
    }

    fn row(
        &self,
        id: &'static str,
        now: &Current,
        workspace: bool,
        pal: Palette,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let set = now.keys.of(id);
        let shared = logic::shares(&now.keys, id);
        let waiting = self.changing == Some(id);
        let keys = if waiting {
            div()
                .text_color(pal.accent)
                .font_weight(FontWeight::SEMIBOLD)
                .child("Press a key…")
        } else if set.is_empty() {
            div().child("Off")
        } else {
            div().flex().flex_wrap().items_center().gap_1().children(
                set.iter().enumerate().flat_map(|(i, k)| {
                    let or = (i > 0).then(|| div().child("or").into_any_element());
                    or.into_iter()
                        .chain([caps(&key_caps(k, MAC), pal, mono.clone()).into_any_element()])
                }),
            )
        };
        let clash = (!shared.is_empty()).then(|| {
            let names: Vec<String> = shared
                .iter()
                .map(|o| format!("“{}”", what(o, workspace)))
                .collect();
            div()
                .mt(px(2.0))
                .text_size(px(13.0))
                .text_color(pal.removed)
                .child(format!(
                    "Shares a key with {}. The one higher up wins.",
                    names.join(", ")
                ))
        });
        let actions = div()
            .flex()
            .flex_none()
            .gap(px(6.0))
            .map(|el| {
                if waiting {
                    el.child(
                        look::button(format!("cancel:{id}"), "Cancel", Look::Small, true, pal)
                            .on_click(cx.listener(|this, _, _, cx| this.change(None, cx))),
                    )
                } else {
                    el.child(
                        look::button(format!("change:{id}"), "Change", Look::Small, true, pal)
                            .on_click(cx.listener(move |this, _, _, cx| this.change(Some(id), cx))),
                    )
                }
            })
            .when(now.mine.contains_key(id) && !waiting, |el| {
                el.child(
                    look::button(format!("reset:{id}"), "Reset", Look::Small, true, pal)
                        .on_click(cx.listener(move |this, _, _, cx| this.save(id, None, cx))),
                )
            });
        line(pal)
            .child(keys_cell(pal).child(keys))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(what(id, workspace))
                    .children(clash),
            )
            .child(actions)
    }
}

/// What the action does. On a canvas of several repos, O adds one.
fn what(id: &str, workspace: bool) -> &'static str {
    if id == "open-repo" && workspace {
        return "Add a repo to this canvas, or open one in a new tab";
    }
    logic::what(id)
}

/// A table row, as `.shortcuts td`.
fn line(pal: Palette) -> Div {
    div()
        .flex()
        .items_start()
        .gap_4()
        .px_4()
        .py(px(6.0))
        .border_t_1()
        .border_color(pal.border)
}

/// The keys' cell, as `.shortcut-keys`.
fn keys_cell(pal: Palette) -> Div {
    div()
        .w(px(200.0))
        .flex_none()
        .whitespace_nowrap()
        .text_color(pal.muted)
}

/// Keys as caps, joined by `+`, as `Caps`.
fn caps(keys: &[impl AsRef<str>], pal: Palette, mono: SharedString) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .children(keys.iter().enumerate().flat_map(|(i, k)| {
            let plus = (i > 0).then(|| div().child("+").into_any_element());
            plus.into_iter()
                .chain([kbd(k.as_ref(), pal, mono.clone()).into_any_element()])
        }))
}

/// One key, as `kbd`.
fn kbd(key: &str, pal: Palette, mono: SharedString) -> Div {
    div()
        .flex_none()
        .min_w(px(19.0))
        .px(px(6.0))
        .flex()
        .justify_center()
        .rounded(px(4.0))
        .border_1()
        .border_b_2()
        .border_color(pal.border)
        .bg(pal.surface_2)
        .text_color(pal.text)
        .font_family(mono)
        .text_size(px(12.0))
        .child(key.to_string())
}

impl Render for ShortcutsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let now = current(cx);
        let workspace = self
            .slot
            .model()
            .is_some_and(|m| m.read(cx).repos.len() > 1);
        let ids: Vec<&'static str> = now.keys.keys.iter().map(|(id, _)| *id).collect();
        let first_app = ids.iter().position(|id| logic::is_app(id));
        let rows: Vec<Div> = ids
            .into_iter()
            .enumerate()
            .flat_map(|(i, id)| {
                // This app's own come under a heading of their own.
                let heading = (Some(i) == first_app).then(|| {
                    div()
                        .px_4()
                        .pt_4()
                        .pb_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Tabs and files")
                });
                let row = spot(
                    self.row(id, &now, workspace, pal, mono.clone(), cx),
                    format!("shortcut:{id}"),
                );
                heading.into_iter().chain([row])
            })
            .collect();
        let fixed = logic::fixed_rows(MAC).into_iter().map(|(keys, what)| {
            line(pal)
                .child(keys_cell(pal).child(caps(&keys, pal, mono.clone())))
                .child(div().flex_1().min_w_0().child(what))
        });
        let this = cx.entity().downgrade();
        let hint = |text: &'static str| div().mx_4().mt_2().child(look::hint(text, pal));
        div()
            .id("shortcuts-panel")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .pb_4()
            .text_size(px(14.0))
            .children(rows)
            .children(fixed)
            .when(self.changing.is_some(), |el| {
                el.child(hint(
                    "Press the new key. Esc keeps the old one, Backspace turns it off.",
                ))
            })
            .children(
                self.error
                    .clone()
                    .map(|e| div().mx_4().mt_2().child(look::error(e, pal))),
            )
            .children(look::problems(&now.keys.problems, pal).map(|p| div().mx_4().mt_2().child(p)))
            .child(hint(logic::typing_hint(MAC)))
            .children(self.file.clone().map(|path| {
                div().mx_4().child(look::file_line(
                    &self.slot,
                    &path,
                    ConfigFile::Settings,
                    "Saved in",
                    self.open_error.clone(),
                    move |e, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.open_error = e;
                            cx.notify();
                        });
                    },
                    pal,
                    mono.clone(),
                ))
            }))
    }
}
