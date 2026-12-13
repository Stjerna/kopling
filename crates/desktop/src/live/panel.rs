//! The History panel, on **U**: every live update since the range was
//! picked, newest first, with the files each one touched. A click on a
//! file opens it.

use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::news::Event;
use super::{group_label, news};
use crate::comments::time;
use crate::diff::links::{file_name, folder_hints};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::{close_button, spot};

/// How often "2 minutes ago" is said again.
const TICK: Duration = Duration::from_secs(30);

pub struct HistoryPanel {
    model: Entity<Model>,
    _model: Subscription,
    _tick: Task<()>,
}

impl HistoryPanel {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let ok = this.update(cx, |this, cx| {
                    let live = &this.model.read(cx).live;
                    if live.history_open && !live.history.is_empty() {
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    return;
                }
            }
        });
        HistoryPanel {
            model,
            _model: observe,
            _tick: tick,
        }
    }

    /// One update: its time, then its files by group.
    fn event(
        &self,
        e: &Event,
        first: bool,
        row: &mut usize,
        now: i64,
        pal: Palette,
        cx: &App,
    ) -> Div {
        let m = self.model.read(cx);
        let mono = cx.theme().mono_font_family.clone();
        let selected = m.selected.as_deref();
        let groups = e.news.groups().map(|(group, paths)| {
            let among: Vec<&str> = paths.iter().map(String::as_str).collect();
            let hints = folder_hints(&among);
            let files =
                paths.iter().map(|path| {
                    let k = *row;
                    *row += 1;
                    let hint = hints.get(path).cloned().unwrap_or_default();
                    let label = div()
                        .flex()
                        .min_w_0()
                        .truncate()
                        .when(!hint.is_empty(), |el| {
                            el.child(div().flex_none().text_color(pal.muted).child(hint))
                        })
                        .child(file_name(path).to_string());
                    let open = group != news::Group::Removed && m.file(path).is_some();
                    let item = div()
                        .id(("history-file", k))
                        .flex()
                        .min_w_0()
                        .px(px(6.0))
                        .mx(px(-6.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .font_family(mono.clone())
                        .text_size(px(13.0))
                        .child(label);
                    let item = if open {
                        let (model, path) = (self.model.clone(), path.clone());
                        item.text_color(pal.text)
                            .cursor_pointer()
                            .hover(|el| el.bg(pal.surface_2))
                            .when(selected == Some(path.as_str()), |el| el.bg(pal.surface_2))
                            .on_click(move |_, _, cx| {
                                model.update(cx, |m, cx| m.select(Some(path.clone()), cx))
                            })
                    } else {
                        // No longer in the diff: it can't open.
                        item.text_color(pal.muted).line_through()
                    };
                    // Around the row, so the menu doesn't take its code font.
                    let model = self.model.clone();
                    let menu_path = path.clone();
                    let item = div().id(("history-menu", k)).child(item).context_menu(
                        move |menu, _, cx| match open {
                            true => crate::right_click::file_menu(menu, &model, &menu_path, cx),
                            false => menu,
                        },
                    );
                    spot(item, format!("history-row:{k}"))
                });
            div()
                .mt(px(4.0))
                .child(group_label(group, pal))
                .child(div().mt(px(2.0)).flex().flex_col().children(files))
        });
        div()
            .px_4()
            .pt(px(if first { 0.0 } else { 8.0 }))
            .pb(px(10.0))
            .border_b_1()
            .border_color(pal.border)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .mb(px(4.0))
                    .child(div().font_weight(FontWeight::BOLD).child(clock(e.time)))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(pal.muted)
                            .child(time::ago(e.time, now)),
                    ),
            )
            .children(groups)
    }
}

/// The time of day of `seconds` after 1970, here: like 14:03:27.
fn clock(seconds: i64) -> String {
    use chrono::TimeZone as _;
    match chrono::Local.timestamp_opt(seconds, 0) {
        chrono::LocalResult::Single(t) | chrono::LocalResult::Ambiguous(t, _) => {
            t.format("%H:%M:%S").to_string()
        }
        chrono::LocalResult::None => String::new(),
    }
}

impl Render for HistoryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let history = self.model.read(cx).live.history.clone();
        let (clear, close) = (self.model.clone(), self.model.clone());
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .pl_4()
            .pr_3()
            .pt(px(10.0))
            .pb_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .child("History"),
            )
            .when(!history.is_empty(), |el| {
                el.child(spot(
                    div()
                        .id("clear-history")
                        .text_size(px(13.0))
                        .text_color(pal.accent)
                        .cursor_pointer()
                        .hover(|el| el.underline())
                        .child("Clear")
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new("Forget these updates")
                                .build(window, cx)
                        })
                        .on_click(move |_, _, cx| clear.update(cx, |m, cx| m.clear_history(cx))),
                    "clear-history",
                ))
            })
            .child(
                close_button(
                    "close-history",
                    pal,
                    Box::new(move |_, cx| close.update(cx, |m, cx| m.toggle_history(cx))),
                )
                .tooltip(crate::widgets::note("Close", "toggle-history")),
            );
        let body = if history.is_empty() {
            div()
                .px_4()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child("No updates")
        } else {
            let now = time::now();
            let mut row = 0;
            let events: Vec<Div> = history
                .iter()
                .enumerate()
                .map(|(i, e)| self.event(e, i == 0, &mut row, now, pal, cx))
                .collect();
            div().children(events)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.surface)
            .text_color(pal.text)
            .text_size(px(14.0))
            .child(header)
            .child(
                div()
                    .id("history-list")
                    .flex_1()
                    .min_h_0()
                    .pt_2()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
}
