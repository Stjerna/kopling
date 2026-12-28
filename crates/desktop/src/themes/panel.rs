//! The Theme section of Settings: pick a theme, change its colors, save
//! it as a theme file. Changes show at once and are kept only on
//! **Save**. Each theme keeps its own changed colors. Closing without
//! saving puts the saved theme back.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::logic::{self, Choice, Theme};
use crate::api;
use crate::settings::Slot;
use crate::settings::look::{self, Look};
use crate::theme::Palette;
use crate::widgets::spot;

pub fn view(slot: &Slot, window: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    cx.new(|cx| ThemePanel::new(slot, window, cx)).into()
}

/// One color's row: a picker, and a field for any CSS color.
struct Row {
    id: &'static str,
    name: &'static str,
    field: Entity<InputState>,
    picker: Entity<ColorPickerState>,
}

pub struct ThemePanel {
    slot: Slot,
    /// Color rows, by group.
    groups: Vec<(&'static str, Vec<Row>)>,
    new_name: Entity<InputState>,
    /// "Add your own theme files" is open.
    help_open: bool,
    saving: bool,
    error: Option<String>,
    /// The theme the rows show, to fill them again when it changes.
    shown: Option<(String, Choice)>,
    _subs: Vec<Subscription>,
}

/// The theme the panel is about: the one that shows now.
fn active(cx: &App) -> Theme {
    super::active(cx, super::system_dark(cx))
}

fn choice(cx: &App) -> Choice {
    super::current(cx).choice()
}

/// `#rrggbb` of a color the picker gives.
fn hex(color: Hsla) -> String {
    let c = Rgba::from(color);
    logic::Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: 1.0,
    }
    .to_hex()
}

fn hsla(c: logic::Rgba) -> Hsla {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
    .into()
}

impl ThemePanel {
    fn new(slot: Slot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subs = Vec::new();
        let groups = logic::COLOR_GROUPS
            .iter()
            .map(|(group, colors)| {
                let rows = colors
                    .iter()
                    .map(|(id, name)| {
                        let id: &'static str = id;
                        let field = cx.new(|cx| InputState::new(window, cx));
                        let picker = cx.new(|cx| ColorPickerState::new(window, cx));
                        subs.push(cx.subscribe(&field, move |this, f, e: &InputEvent, cx| {
                            if let InputEvent::Change = e {
                                let v = f.read(cx).value().trim().to_string();
                                if v.is_empty() {
                                    this.set_color(id, None, cx);
                                } else if logic::is_color(&v) {
                                    this.set_color(id, Some(v), cx);
                                }
                                cx.notify();
                            }
                        }));
                        subs.push(cx.subscribe_in(
                            &picker,
                            window,
                            move |this, _, e: &ColorPickerEvent, window, cx| {
                                if let ColorPickerEvent::Change(Some(c)) = e {
                                    this.set_color(id, Some(hex(*c)), cx);
                                    this.sync(window, cx);
                                }
                            },
                        ));
                        Row {
                            id,
                            name,
                            field,
                            picker,
                        }
                    })
                    .collect();
                (*group, rows)
            })
            .collect();
        let new_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Name, like My dark theme"));
        subs.push(cx.observe(&new_name, |_, _, cx| cx.notify()));
        // Closing without saving puts the saved theme back.
        subs.push(cx.on_release(|_, cx| super::preview(None, cx)));
        // A theme loaded from the server, or picked: the rows follow.
        subs.push(
            cx.observe_global_in::<super::Current>(window, |this, window, cx| {
                this.sync(window, cx)
            }),
        );
        let mut this = ThemePanel {
            slot,
            groups,
            new_name,
            help_open: false,
            saving: false,
            error: None,
            shown: None,
            _subs: subs,
        };
        this.sync(window, cx);
        this
    }

    /// Fills the rows from the theme that shows: each field has the
    /// changed color, or shows the theme's own as its placeholder. A field
    /// being typed in keeps its text.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (theme, choice) = (active(cx), choice(cx));
        let now = Some((theme.id.clone(), choice.clone()));
        if self.shown == now {
            return;
        }
        self.shown = now;
        let custom = choice.custom.get(&theme.id);
        let colors = logic::resolve(&theme, custom);
        for (_, rows) in &self.groups {
            for row in rows {
                let changed = custom
                    .and_then(|c| c.get(row.id))
                    .cloned()
                    .unwrap_or_default();
                let color = colors.get(row.id).copied().unwrap_or(logic::Rgba::hex(0));
                let typing = row.field.read(cx).focus_handle(cx).is_focused(window);
                row.field.update(cx, |f, cx| {
                    f.set_placeholder(color.to_hex(), window, cx);
                    if !typing {
                        f.set_value(changed, window, cx);
                    }
                });
                row.picker
                    .update(cx, |p, cx| p.set_value(hsla(color), window, cx));
            }
        }
        cx.notify();
    }

    /// Shows `choice` before it is saved.
    fn update(&mut self, next: Choice, cx: &mut Context<Self>) {
        self.error = None;
        super::preview(Some(next), cx);
    }

    fn set_color(&mut self, id: &str, value: Option<String>, cx: &mut Context<Self>) {
        let theme = active(cx);
        let next = logic::set_color(&choice(cx), &theme.id, id, value);
        if next != choice(cx) {
            self.update(next, cx);
        }
    }

    fn pick(&mut self, id: String, cx: &mut Context<Self>) {
        let next = Choice {
            chosen: id,
            ..choice(cx)
        };
        self.update(next, cx);
    }

    /// Saves the choice and the changed colors, and closes Settings.
    fn save(&mut self, cx: &mut Context<Self>) {
        let server = self.slot.server.clone();
        let picked = choice(cx);
        self.saving = true;
        let work = cx.background_spawn(async move { api::theme::choose(&server, &picked) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(themes) => {
                        super::saved(themes, cx);
                        super::preview(None, cx);
                        this.slot.close(cx);
                    }
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Saves the theme that shows as a new file, and picks it.
    fn save_as_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_name.read(cx).value().trim().to_string();
        if name.is_empty() || self.saving {
            return;
        }
        let theme = active(cx);
        let unsaved = choice(cx);
        let colors = logic::file_colors(&theme, unsaved.custom.get(&theme.id));
        let server = self.slot.server.clone();
        let base = theme.base;
        self.saving = true;
        let work =
            cx.background_spawn(async move { api::theme::save_as(&server, &name, base, &colors) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(themes) => {
                        let next = logic::after_save_as(&unsaved, &theme.id, &themes.choice);
                        super::saved(themes, cx);
                        super::preview(Some(next), cx);
                        this.new_name
                            .update(cx, |f, cx| f.set_value("", window, cx));
                    }
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A theme to pick, as `.editor-option` with a radio.
    fn option(
        &self,
        id: String,
        name: String,
        note: Option<String>,
        on: bool,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let spot_name = format!("theme:{}", if id.is_empty() { "system" } else { &id });
        spot(
            div()
                .id(SharedString::from(spot_name.clone()))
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
                .children(note.map(|n| look::hint(n, pal)))
                .on_click(cx.listener(move |this, _, _, cx| this.pick(id.clone(), cx))),
            spot_name,
        )
    }

    fn color_row(
        &self,
        row: &Row,
        changed: bool,
        pal: Palette,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let typed = row.field.read(cx).value().to_string();
        let bad = !typed.trim().is_empty() && !logic::is_color(&typed);
        let id = row.id;
        div()
            .flex()
            .items_center()
            .gap_2()
            .py(px(2.0))
            .child(
                div()
                    .flex_none()
                    .w(px(28.0))
                    .child(ColorPicker::new(&row.picker).small()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(changed, |el| el.font_weight(FontWeight::SEMIBOLD))
                    .child(row.name),
            )
            .child(spot(
                look::field(pal, mono)
                    .bg(pal.bg)
                    .w(px(130.0))
                    .when(bad, |el| el.border_color(pal.removed))
                    .child(Input::new(&row.field).appearance(false)),
                format!("color:{id}"),
            ))
            .child(spot(
                div()
                    .id(SharedString::from(format!("color-reset:{id}")))
                    .flex_none()
                    .w(px(28.0))
                    .text_center()
                    .rounded(px(6.0))
                    .text_color(if changed { pal.muted } else { pal.border })
                    .when(changed, |el| {
                        el.cursor_pointer()
                            .hover(|el| el.bg(pal.surface_2).text_color(pal.text))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_color(id, None, cx);
                                this.sync(window, cx);
                            }))
                    })
                    .tooltip(look::tip("Back to the theme's color"))
                    .child("↺"),
                format!("color-reset:{id}"),
            ))
    }
}

/// A radio button, on or off.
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
            el.child(div().size(px(6.0)).rounded_full().bg(pal.accent))
        })
}

impl Render for ThemePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let cur = super::current(cx);
        let all = cur.all();
        let themes = cur.themes.clone();
        let picked = cur.choice();
        let theme = active(cx);
        let changed = logic::changed(&picked, &theme.id);
        let custom = picked.custom.get(&theme.id).cloned().unwrap_or_default();

        let mut options = vec![
            self.option(
                logic::SYSTEM.into(),
                "Match the system".into(),
                Some(
                    if super::system_dark(cx) {
                        "dark now"
                    } else {
                        "light now"
                    }
                    .into(),
                ),
                picked.chosen == logic::SYSTEM,
                pal,
                cx,
            )
            .into_any_element(),
        ];
        for t in all.iter().filter(|t| !t.file) {
            let on = picked.chosen == t.id;
            options.push(
                self.option(t.id.clone(), t.name.clone(), None, on, pal, cx)
                    .into_any_element(),
            );
        }
        let files: Vec<&Theme> = all.iter().filter(|t| t.file).collect();
        if !files.is_empty() {
            options.push(
                look::hint("Your theme files", pal)
                    .px_2()
                    .mt_2()
                    .into_any_element(),
            );
        }
        for t in files {
            let on = picked.chosen == t.id;
            let note = Some(t.base.name().to_string());
            options.push(
                self.option(t.id.clone(), t.name.clone(), note, on, pal, cx)
                    .into_any_element(),
            );
        }

        let groups: Vec<Div> = self
            .groups
            .iter()
            .map(|(name, rows)| {
                div()
                    .flex()
                    .flex_col()
                    .pt_1()
                    .border_t_1()
                    .border_color(pal.border)
                    .child(look::hint(*name, pal).text_size(px(12.0)))
                    .children(rows.iter().map(|row| {
                        self.color_row(row, custom.contains_key(row.id), pal, mono.clone(), cx)
                    }))
            })
            .collect();

        let colors = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(look::heading(format!("Colors of {}", theme.name)))
                    .when(changed > 0, |el| {
                        let id = theme.id.clone();
                        el.child(
                            look::button(
                                "theme-reset",
                                format!("Reset {changed} changed"),
                                Look::Small,
                                true,
                                pal,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.update(logic::reset(&choice(cx), &id), cx);
                                    this.sync(window, cx);
                                },
                            )),
                        )
                    }),
            )
            .children(groups);

        let name_ready = !self.new_name.read(cx).value().trim().is_empty() && !self.saving;
        let folder = themes.as_ref().and_then(|t| t.folder.clone());
        let help =
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(spot(
                    div()
                        .id("theme-help")
                        .text_size(px(13.0))
                        .text_color(pal.muted)
                        .cursor_pointer()
                        .child(if self.help_open {
                            "▾ Add your own theme files"
                        } else {
                            "▸ Add your own theme files"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.help_open = !this.help_open;
                            cx.notify();
                        })),
                    "theme-help",
                ))
                .when(self.help_open, |el| {
                    el.child(look::hint(
                    format!(
                        "Put a .json file in {}. Leave out any color to keep the one from base, \
                         light or dark. Color names are the ones above, like bg or hl-keyword.",
                        folder.unwrap_or_else(|| "the themes folder".into())
                    ),
                    pal,
                ))
                .child(
                    div()
                        .p_2()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(pal.border)
                        .bg(pal.surface_2)
                        .font_family(mono.clone())
                        .text_size(px(12.0))
                        .children(logic::EXAMPLE.lines().map(|l| {
                            div().whitespace_nowrap().child(l.replace(' ', "\u{a0}"))
                        })),
                )
                .child(
                    div().flex().child(
                        look::button("theme-look", "Look for new files", Look::Small, true, pal)
                            .on_click(cx.listener(|this, _, _, cx| {
                                super::load(&this.slot.server, cx);
                            })),
                    ),
                )
                });

        let footer = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(pal.border)
            .bg(pal.surface)
            .child(look::heading("Save as a theme file"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        look::field(pal, mono.clone())
                            .flex_1()
                            .bg(pal.bg)
                            .child(Input::new(&self.new_name).appearance(false)),
                    )
                    .child(
                        look::button(
                            "theme-save-file",
                            "Save as file",
                            Look::Plain,
                            name_ready,
                            pal,
                        )
                        .when(name_ready, |el| {
                            el.on_click(
                                cx.listener(|this, _, window, cx| this.save_as_file(window, cx)),
                            )
                        }),
                    ),
            )
            .child(help)
            .children(
                themes
                    .as_ref()
                    .and_then(|t| look::problems(&t.problems, pal)),
            )
            .children(self.error.clone().map(|e| look::error(e, pal)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        look::button("theme-cancel", "Cancel", Look::Plain, true, pal)
                            .on_click(cx.listener(|this, _, _, cx| this.slot.close(cx))),
                    )
                    .child(
                        look::button(
                            "theme-save",
                            crate::widgets::steady(
                                if self.saving { "Saving…" } else { "Save" },
                                &["Saving…", "Save"],
                            ),
                            Look::Primary,
                            !self.saving,
                            pal,
                        )
                        .when(!self.saving, |el| {
                            el.on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                        }),
                    ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("theme-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_4()
                    .pt_1()
                    .pb_3()
                    .child(div().flex().flex_col().gap(px(2.0)).children(options))
                    .child(colors),
            )
            .child(footer)
    }
}
