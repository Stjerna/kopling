//! Plain settings in settings.json, like the port: General,
//! Notifications, Language servers, the clone folder under Accounts, and
//! your own agent commands under Agents.
//! Each saves on its own, through `/api/settings`; **Reset to default**
//! leaves it out of the file. A change to the file by hand shows at once.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::Value;

use super::data::{self, ConfigFile, Kind, Plain, Status};
use super::look;
use super::{Changed, Slot};
use crate::api;
use crate::theme::Palette;
use crate::widgets::spot;

/// A section of plain settings, for [`super::slot`].
pub fn view(
    slot: &Slot,
    keys: &'static [&'static str],
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let slot = slot.clone();
    cx.new(|cx| PlainPanel::new(slot, keys, window, cx)).into()
}

pub struct PlainPanel {
    slot: Slot,
    keys: &'static [&'static str],
    status: Option<Status>,
    error: Option<String>,
    open_error: Option<String>,
    /// A field per setting that isn't a box.
    fields: HashMap<&'static str, Entity<InputState>>,
    /// Boxes as clicked, before the file is saved.
    checked: HashMap<String, bool>,
    /// Settings just saved: they say "Saved".
    saved: HashSet<String>,
    _subs: Vec<Subscription>,
}

impl PlainPanel {
    fn new(
        slot: Slot,
        keys: &'static [&'static str],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subs =
            vec![cx.observe_global_in::<Changed>(window, |this, window, cx| this.read(window, cx))];
        let mut fields = HashMap::new();
        for key in keys {
            if Plain::is_number(key) || Plain::is_text(key) {
                let placeholder = Plain::placeholder(key);
                let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
                subs.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this, _, e: &InputEvent, window, cx| match e {
                        InputEvent::PressEnter { .. } | InputEvent::Blur => {
                            this.typed(key, window, cx)
                        }
                        InputEvent::Change => {
                            this.saved.remove(*key);
                            cx.notify();
                        }
                        _ => {}
                    },
                ));
                fields.insert(*key, state);
            }
        }
        let mut this = PlainPanel {
            slot,
            keys,
            status: None,
            error: None,
            open_error: None,
            fields,
            checked: HashMap::new(),
            saved: HashSet::new(),
            _subs: subs,
        };
        this.read(window, cx);
        this
    }

    /// Reads the settings again, off the main thread.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server = self.slot.server.clone();
        let work = cx.background_spawn(async move { api::settings::get(&server) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(status) => this.show(status, window, cx),
                Err(e) => {
                    this.error = Some(format!("{e:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Shows what the server holds. A field being typed in keeps its text:
    /// a save that answers late would undo it.
    fn show(&mut self, status: Status, window: &mut Window, cx: &mut Context<Self>) {
        for s in &status.settings {
            if let Some(field) = self.fields.get(s.key.as_str()) {
                let focused = field.read(cx).focus_handle(cx).is_focused(window);
                if !focused {
                    let text = s.text();
                    field.update(cx, |f, cx| f.set_value(text, window, cx));
                }
            }
        }
        self.checked.clear();
        self.status = Some(status);
        cx.notify();
    }

    fn setting(&self, key: &str) -> Option<&Plain> {
        self.status.as_ref()?.settings.iter().find(|s| s.key == key)
    }

    /// The field lost the focus, or Enter: saves what was typed, if it
    /// can be and it changed.
    fn typed(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(setting), Some(field)) = (self.setting(key), self.fields.get(key)) else {
            return;
        };
        let text = field.read(cx).value().to_string();
        if let Some(value) = setting.to_save(&text) {
            self.save(key.to_string(), value, window, cx);
        }
    }

    /// Saves one setting, or resets it with `None`. A failed save says
    /// why, and the field goes back to what is saved.
    fn save(
        &mut self,
        key: String,
        value: Option<Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        self.saved.remove(&key);
        let server = self.slot.server.clone();
        let (k, v) = (key.clone(), value);
        let work = cx.background_spawn(async move { api::settings::set(&server, &k, v) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(status) => {
                        super::apply(&status, cx);
                        this.saved.insert(key.clone());
                        this.status = Some(status);
                    }
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                this.checked.remove(&key);
                this.reset_field(&key, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Puts a field back to what the server holds, on the next draw.
    fn reset_field(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(setting), Some(field)) = (self.setting(key), self.fields.get(key)) else {
            return;
        };
        let text = setting.text();
        if !field.read(cx).focus_handle(cx).is_focused(window) {
            field.update(cx, |f, cx| f.set_value(text, window, cx));
        }
    }

    fn row(&self, s: &Plain, pal: Palette, mono: SharedString, cx: &mut Context<Self>) -> Div {
        let about = data::about(&s.key);
        let key = s.key.clone();
        let kind = s.kind();
        let top = match kind {
            Kind::Check => {
                let on = self.checked.get(&s.key).copied().unwrap_or(s.checked());
                let key = key.clone();
                div().child(spot(
                    div()
                        .id(SharedString::from(format!("setting:{}", s.key)))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::filters::panel::checkbox(on, false, pal))
                        .child(about.name)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.checked.insert(key.clone(), !on);
                            this.save(key.clone(), Some(Value::Bool(!on)), window, cx);
                        })),
                    format!("setting:{}", s.key),
                ))
            }
            Kind::Number | Kind::Text => {
                let field = self.fields.get(s.key.as_str()).cloned();
                let typed = field
                    .as_ref()
                    .map(|f| f.read(cx).value().to_string())
                    .unwrap_or_default();
                // An empty folder is the default, not a mistake.
                let bad = kind == Kind::Number && s.bad(&typed);
                let input = field.map(|f| {
                    look::field(pal, mono.clone())
                        .when(bad, |el| el.border_color(pal.removed))
                        .map(|el| match kind {
                            Kind::Number => el.w(px(90.0)),
                            _ => el.w_full(),
                        })
                        .child(Input::new(&f).appearance(false))
                });
                let label = div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(about.name);
                match kind {
                    Kind::Number => div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(label.flex_1())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .children(input)
                                .children(about.unit.map(|u| look::hint(u, pal))),
                        ),
                    _ => div().flex().flex_col().gap_1().child(label).children(input),
                }
            }
        };
        let reset = key.clone();
        let missing = (s.key == "code_font")
            .then(|| s.text())
            .filter(|f| !f.is_empty() && !crate::code::installed(f, cx))
            .map(|f| look::error(format!("No font called {f} on this computer"), pal));
        // Saved, and Reset to default: a place kept, so nothing moves when
        // one shows. Under the setting, or beside it with no hint.
        let state = div()
            .flex()
            .flex_none()
            .w(px(160.0))
            .min_h(px(18.0))
            .justify_end()
            .gap(px(10.0))
            .text_size(px(13.0))
            .when(self.saved.contains(&s.key), |el| {
                el.child(look::good("Saved", pal))
            })
            .when(s.value.is_some(), |el| {
                let link = look::link(format!("reset:{}", s.key), "Reset to default", pal)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.save(reset.clone(), None, window, cx)
                    }));
                el.child(match s.default_words() {
                    Some(d) => link.tooltip(move |window, cx| {
                        Tooltip::new(format!("Default: {d}")).build(window, cx)
                    }),
                    None => link,
                })
            });
        let hint = s.hint();
        let (top, under) = if hint.is_empty() && kind == Kind::Check {
            let row = div().flex().items_center().justify_between();
            (row.child(top).child(state), None)
        } else {
            let row = div().flex().items_baseline().gap_3();
            let row = row.child(look::hint(hint, pal).flex_1().min_w_0());
            (top, Some(row.child(state)))
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pb_3()
            .border_b_1()
            .border_color(pal.border)
            .child(top)
            .children(missing)
            .children(under)
    }
}

impl Render for PlainPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let shown: Vec<Plain> = self
            .status
            .as_ref()
            .map(|s| data::pick(s, self.keys).into_iter().cloned().collect())
            .unwrap_or_default();
        let rows: Vec<Div> = shown
            .iter()
            .map(|s| self.row(s, pal, mono.clone(), cx))
            .collect();
        let file = self.status.as_ref().and_then(|s| s.file.clone());
        let this = cx.entity().downgrade();
        div()
            .id("plain-panel")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .pt_1()
            .pb_4()
            .when(self.status.is_none() && self.error.is_none(), |el| {
                el.child(look::hint("Loading…", pal))
            })
            .children(rows)
            .children(
                self.status
                    .as_ref()
                    .and_then(|s| look::problems(&s.problems, pal)),
            )
            .children(self.error.clone().map(|e| look::error(e, pal)))
            .children(file.map(|path| {
                look::file_line(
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
                    mono,
                )
            }))
    }
}
