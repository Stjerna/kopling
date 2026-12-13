//! The Settings dialog: sections on the left, the picked one on the right.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{Host, SECTIONS, Section, Slot, slot};
use crate::api;
use crate::keys;
use crate::repo::model::Dialog;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::{dialog as frame, spot};

/// The dialog's size, as `.shortcuts.settings-dialog`: at most this,
/// and 32 (wide) or 48 (high) less than the window.
const WIDTH: f32 = 860.0;
const HEIGHT: f32 = 720.0;
/// The list of sections, as `.settings-body`'s first column.
const NAV: f32 = 210.0;
/// The dialog's header, above the body.
const HEADER: f32 = 50.0;

pub struct SettingsDialog {
    slot: Slot,
    section: Section,
    /// The build's optional modules, like `github`. Sections that need
    /// one wait for them.
    features: Vec<String>,
    /// Each section's view, made when it was first picked.
    views: HashMap<Section, AnyView>,
    pub(super) focus: FocusHandle,
    _model: Subscription,
}

impl SettingsDialog {
    pub fn new(
        server: Server,
        host: Host,
        first: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let work = cx.background_spawn({
            let server = server.clone();
            async move { api::settings::features(&server) }
        });
        cx.spawn(async move |this, cx| {
            if let Ok(features) = work.await {
                let _ = this.update(cx, |this, cx| {
                    this.features = features;
                    cx.notify();
                });
            }
        })
        .detach();
        // Esc or a click outside closes the dialog in the model: then
        // this view, and its sections with their unsaved changes, go.
        let model = match &host {
            Host::Tab(model) => model.upgrade(),
            Host::Window(_) => None,
        };
        let observe = match model {
            Some(m) => cx.observe(&m, |_, m, cx| {
                if m.read(cx).dialog != Some(Dialog::Settings)
                    && m.read(cx).settings.dialog.is_some()
                {
                    m.update(cx, |m, cx| m.close_settings(cx));
                }
            }),
            None => Subscription::new(|| {}),
        };
        let mut this = SettingsDialog {
            slot: Slot {
                server,
                host,
                dialog: cx.entity().downgrade(),
            },
            section: first,
            features: Vec::new(),
            views: HashMap::new(),
            focus: cx.focus_handle(),
            _model: observe,
        };
        this.pick(first, window, cx);
        this
    }

    /// Shows `section`, made the first time.
    pub fn pick(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.section = section;
        if !self.views.contains_key(&section)
            && let Some(make) = slot(section)
        {
            let view = make(&self.slot, window, cx);
            self.views.insert(section, view);
        }
        cx.notify();
    }

    /// Takes the focus, so a key typed in the dialog does nothing on
    /// the canvas behind it.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// The sections listed: filled by a package, and in this build.
    fn listed(&self) -> Vec<(Section, &'static str, &'static str)> {
        SECTIONS
            .iter()
            .filter(|(s, _, _, feature)| {
                slot(*s).is_some()
                    && (feature.is_none_or(|f| self.features.iter().any(|g| g == f))
                        || *s == self.section)
            })
            .map(|(s, name, hint, _)| (*s, *name, *hint))
            .collect()
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let screen = window.viewport_size();
        let width = WIDTH.min(screen.width.as_f32() - 32.0);
        let height = HEIGHT.min(screen.height.as_f32() - 48.0) - HEADER;
        let nav = self.listed().into_iter().map(|(s, name, hint)| {
            let on = s == self.section;
            spot(
                div()
                    .id(SharedString::from(format!("section:{}", s.id())))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .text_color(if on { pal.text } else { pal.muted })
                    .when(on, |el| {
                        el.bg(pal.surface_2).font_weight(FontWeight::SEMIBOLD)
                    })
                    .cursor_pointer()
                    .hover(|el| el.bg(pal.surface_2).text_color(pal.text))
                    .tooltip(super::look::tip(hint))
                    .child(name)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick(s, window, cx);
                        this.focus(window, cx);
                    })),
                format!("section:{}", s.id()),
            )
        });
        let slot = self.slot.clone();
        let close = Box::new(move |_: &mut Window, cx: &mut App| slot.close(cx));
        let body = div()
            .id("settings-body")
            .flex()
            .h(px(height))
            .border_t_1()
            .border_color(pal.border)
            .child(
                div()
                    .id("settings-nav")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(NAV))
                    .gap(px(2.0))
                    .p_2()
                    .border_r_1()
                    .border_color(pal.border)
                    .overflow_y_scroll()
                    .children(nav),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .pt_3()
                    .child(
                        div()
                            .mx_4()
                            .mb_2()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::BOLD)
                            .child(self.section.name()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .children(self.views.get(&self.section).cloned()),
                    ),
            );
        frame("Settings", width, pal, close, body)
            .track_focus(&self.focus)
            .key_context(keys::DIALOG)
    }
}
