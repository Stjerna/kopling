//! Find-a-file's view: a field, and under it the files that match, with
//! the matched letters marked and the folder beside the name.
//!
//! Keys, in the field: ↓ and ↑ (or Ctrl+N and Ctrl+P) move, Enter goes
//! to the file, Esc closes.

use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kopling_canvas::View;

use super::items::{self, Item};
use crate::fuzzy::{Found, spans};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;

/// A row is this tall, so the list can draw only the rows that show.
const ROW: f32 = 32.0;
/// The box is this wide, or the window less 32 pixels.
const WIDTH: f32 = 560.0;
/// The list grows to this tall, or 60% of the window, then scrolls.
const LIST_MAX: f32 = 420.0;

pub struct FileSearch {
    model: Entity<Model>,
    /// The view the items come from. A new one lists again.
    view: Option<Arc<View>>,
    items: Vec<Item>,
    query: Entity<InputState>,
    found: Vec<Found<Item>>,
    /// The row the arrows are on.
    at: usize,
    /// Gets the focus back when it closes.
    back: Option<FocusHandle>,
    list: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl FileSearch {
    pub fn new(
        model: Entity<Model>,
        back: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = model.read(cx).on_canvas().cloned();
        let (order, reviewed) = (&model.read(cx).reading.order, model.read(cx).reviewed_set());
        let items = view
            .as_deref()
            .map(|v| items::items(v, order, reviewed))
            .unwrap_or_default();
        let placeholder = items::placeholder(items.len());
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        query.update(cx, |q, cx| q.focus(window, cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &query,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => {
                        this.at = 0;
                        this.refresh(cx);
                    }
                    InputEvent::PressEnter { .. } => this.enter(window, cx),
                    _ => {}
                },
            ),
            // The canvas changed, like a reload: list what it shows now.
            cx.observe_in(&model, window, |this, model, window, cx| {
                let view = model.read(cx).on_canvas().cloned();
                let same = match (&this.view, &view) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                };
                if same {
                    return;
                }
                let m = model.read(cx);
                this.items = view
                    .as_deref()
                    .map(|v| items::items(v, &m.reading.order, m.reviewed_set()))
                    .unwrap_or_default();
                this.view = view;
                let text = items::placeholder(this.items.len());
                this.query
                    .update(cx, |q, cx| q.set_placeholder(text, window, cx));
                this.refresh(cx);
            }),
        ];
        let found = items::found(&items, "");
        FileSearch {
            model,
            view,
            items,
            query,
            found,
            at: 0,
            back,
            list: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().to_string();
        self.found = items::found(&self.items, &query);
        self.at = self.at.min(self.found.len().saturating_sub(1));
        self.list.scroll_to_item(self.at, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Moves the row the arrows are on.
    fn arrow(&mut self, down: bool, cx: &mut Context<Self>) {
        self.at = items::step(self.at, down, self.found.len());
        self.list.scroll_to_item(self.at, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(found) = self.found.get(self.at) {
            let path = found.item.path.clone();
            self.pick(path, window, cx);
        }
    }

    /// Goes to the file at `path`, and closes.
    fn pick(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.give_back_focus(window, cx);
        self.model.update(cx, |m, cx| m.go_to_file(path, cx));
    }

    /// Closes, and gives the focus back.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.give_back_focus(window, cx);
        self.model.update(cx, |m, cx| m.close_find(cx));
    }

    fn give_back_focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(back) = &self.back {
            window.focus(back, cx);
        }
    }

    /// The rows in `range`, for the list that draws only what shows.
    fn rows(
        &mut self,
        range: std::ops::Range<usize>,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mono = cx.theme().mono_font_family.clone();
        range
            .filter_map(|i| {
                let found = self.found.get(i)?;
                Some(row(i, found, i == self.at, pal, mono.clone(), cx))
            })
            .collect()
    }
}

/// One file in the list: its status dot, its name, its folder, and a tag
/// for a file outside the diff or reviewed.
fn row(
    i: usize,
    found: &Found<Item>,
    at: bool,
    pal: Palette,
    mono: SharedString,
    cx: &mut Context<FileSearch>,
) -> AnyElement {
    let item = &found.item;
    let path = item.path.as_str();
    let cut = items::name_from(path);
    // The hits count chars; the name starts this many chars in.
    let cut_chars = path[..cut].chars().count();
    let name_hits: Vec<usize> = found
        .hits
        .iter()
        .filter_map(|h| h.checked_sub(cut_chars))
        .collect();
    let dot = match &item.status {
        Some(status) => div().bg(pal.status(status)),
        None => div().border_1().border_dashed().border_color(pal.muted),
    };
    let tag = |text: &'static str| {
        div()
            .flex_none()
            .text_size(px(12.0))
            .text_color(pal.muted)
            .child(text)
    };
    let tags: Vec<Div> = [
        (item.status.is_none(), "outside the diff"),
        (item.reviewed, "reviewed"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, text)| tag(text))
    .collect();
    let picked = item.path.clone();
    let el = div()
        .id(("find-row", i))
        .w_full()
        .h(px(ROW))
        .flex()
        .items_center()
        .gap_2()
        .px(px(10.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .when(at, |el| el.bg(pal.surface_2))
        .on_mouse_move(cx.listener(move |this, _, _, cx| {
            if this.at != i {
                this.at = i;
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, window, cx| this.pick(picked.clone(), window, cx)))
        .child(dot.flex_none().size(px(8.0)).rounded_full())
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .child(marked(&path[cut..], &name_hits, pal)),
        )
        .when(cut > 0, |el| {
            let dir = &path[..cut - 1];
            el.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(pal.muted)
                    .font_family(mono)
                    .text_size(px(12.0))
                    .child(marked(dir, &found.hits, pal)),
            )
        })
        .when(!tags.is_empty(), |el| {
            el.child(div().flex_1()).children(tags)
        });
    spot(el, format!("find-row:{i}")).into_any_element()
}

impl Render for FileSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let size = window.viewport_size();
        let (wide, high) = (size.width.as_f32(), size.height.as_f32());
        let n = self.found.len();
        let list_max = LIST_MAX.min(high * 0.6);
        // The list's padding is in the box around it.
        let height = (n as f32 * ROW).min(list_max - 8.0);
        let list = if n == 0 {
            div()
                .px_4()
                .py_3()
                .text_color(pal.muted)
                .child("No file matches.")
                .into_any_element()
        } else {
            div()
                .p_1()
                .child(
                    uniform_list(
                        "find-rows",
                        n,
                        cx.processor(move |this, range, _, cx| this.rows(range, pal, cx)),
                    )
                    .track_scroll(&self.list)
                    .h(px(height)),
                )
                .into_any_element()
        };
        let field = div()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(pal.border)
            .child(Input::new(&self.query).appearance(false));
        let card = div()
            .id("find-file")
            .w(px(WIDTH.min(wide - 32.0)))
            .rounded(px(10.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface)
            .text_color(pal.text)
            .text_size(px(14.0))
            .shadow_lg()
            .overflow_hidden()
            // A click inside isn't a click on the backdrop.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(field)
            .child(list);
        div()
            .id("find-backdrop")
            .key_context("FileSearch")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(high * 0.12))
            .bg(black().opacity(0.25))
            // The wheel and the mouse stop here: the canvas under it stays put.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    // Only closes: the canvas under it doesn't get the click.
                    cx.stop_propagation();
                    this.close(window, cx)
                }),
            )
            // The arrows move through the rows, not the cursor in the
            // field: taken before the field sees them.
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.arrow(true, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.arrow(false, cx);
                cx.stop_propagation();
            }))
            // Ctrl+N and Ctrl+P move too.
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                let k = &e.keystroke;
                let ctrl_only = k.modifiers.control
                    && !k.modifiers.shift
                    && !k.modifiers.alt
                    && !k.modifiers.platform;
                if ctrl_only && (k.key == "n" || k.key == "p") {
                    this.arrow(k.key == "n", cx);
                    cx.stop_propagation();
                }
            }))
            .child(card)
    }
}

/// `text` with the letters at `hits` in the accent color.
fn marked(text: &str, hits: &[usize], pal: Palette) -> StyledText {
    let lit = HighlightStyle {
        color: Some(pal.accent),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let spans = spans(text, hits)
        .into_iter()
        .map(|r| (r, lit))
        .collect::<Vec<_>>();
    StyledText::new(text.to_string()).with_highlights(spans)
}
