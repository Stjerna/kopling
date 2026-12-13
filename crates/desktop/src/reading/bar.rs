//! The bar over an open file: **Reviewed**, its place in the reading
//! order, and **← Prev** and **Next →**. A view of its own, in the file
//! panel, that draws again only when what it says changes.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::logic::Nav;
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;

/// The bar's height. It is a cached view, so its box holds the place.
const HEIGHT: f32 = 42.0;

/// The bar in its box, for the file panel, when the open file is in the
/// reading order.
pub fn slot(bar: &Entity<ReadingBar>, cx: &App) -> Option<Div> {
    bar.read(cx).nav.as_ref()?;
    let view = AnyView::from(bar.clone()).cached(StyleRefinement::default().size_full());
    Some(div().flex_none().w_full().h(px(HEIGHT)).child(view))
}

pub struct ReadingBar {
    model: Entity<Model>,
    nav: Option<Nav>,
    _model: Subscription,
}

impl ReadingBar {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&model, |this: &mut Self, model, cx| {
            let nav = nav_of(model.read(cx));
            if nav != this.nav {
                this.nav = nav;
                cx.notify();
            }
        });
        let nav = nav_of(model.read(cx));
        ReadingBar {
            model,
            nav,
            _model: observe,
        }
    }
}

/// What the bar says for the open file, if it is in the reading order.
fn nav_of(m: &Model) -> Option<Nav> {
    let path = m.selected.as_deref()?;
    let part = m
        .picked_step()
        .map(|p| (p.title.as_str(), p.paths.as_slice()));
    Nav::of(path, &m.reading.order, &m.walk(), part, m.reviewed_set())
}

/// A small button.
fn small(name: &'static str, label: &'static str, on: bool, pal: Palette) -> Stateful<Div> {
    spot(
        div()
            .id(name)
            .flex_none()
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_size(px(13.0))
            .text_color(pal.text)
            .when(!on, |el| el.opacity(0.5))
            .when(on, |el| {
                el.cursor_pointer().hover(|el| el.border_color(pal.accent))
            })
            .child(label),
        name,
    )
}

impl Render for ReadingBar {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let Some(nav) = self.nav.clone() else {
            return div();
        };
        let model = self.model.clone();
        let reviewed = nav.reviewed;
        let tick = spot(
            div()
                .id("reviewed")
                .flex()
                .items_center()
                .gap(px(6.0))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(16.0))
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(if reviewed { pal.added } else { pal.muted })
                        .when(reviewed, |el| el.bg(pal.added).child("✓"))
                        .text_size(px(11.0))
                        .text_color(pal.surface),
                )
                .child("Reviewed")
                .tooltip(|window, cx| {
                    let note = match crate::shortcuts::label(cx, "review") {
                        k if k.is_empty() => "Mark the open file reviewed, or not".to_string(),
                        k => format!("Toggle with {k}"),
                    };
                    gpui_kit::component::tooltip::Tooltip::new(note).build(window, cx)
                })
                .on_click(move |_, _, cx| {
                    model.update(cx, |m, cx| {
                        if let Some(path) = m.selected.clone() {
                            m.review_file(&path, !reviewed, cx);
                        }
                    })
                }),
            "reviewed",
        );
        let go = |to: Option<String>, name, label, words, action| {
            let model = self.model.clone();
            let on = to.is_some();
            let el = small(name, label, on, pal).tooltip(crate::widgets::note(words, action));
            el.when_some(to, |el, to| {
                el.on_click(move |_, _, cx| {
                    model.update(cx, |m, cx| m.select(Some(to.clone()), cx))
                })
            })
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .size_full()
            .gap_3()
            .px_4()
            .border_b_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_size(px(14.0))
            .text_color(pal.text)
            .child(tick)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(pal.muted)
                    .children(nav.label()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(go(
                        nav.prev.clone(),
                        "prev-file",
                        "← Prev",
                        "Previous file",
                        "previous-file",
                    ))
                    .child(go(
                        nav.next.clone(),
                        "next-file",
                        "Next →",
                        "Next file",
                        "next-file",
                    )),
            )
    }
}
