//! The What's new section: every release's changes, from the changelog.
//! Drawn by `whats_new::changelog`.

use gpui_kit::*;

use super::Slot;
use super::look;
use crate::api;
use crate::theme::Palette;
use crate::whats_new::data::Section;

pub fn view(slot: &Slot, _: &mut Window, cx: &mut App) -> AnyView {
    let server = slot.server.clone();
    cx.new(|cx| {
        let work = cx.background_spawn(async move { api::whats_new::get(&server, true) });
        cx.spawn(async move |this: WeakEntity<WhatsNew>, cx| {
            let read = work.await.map_err(|e| format!("{e:#}"));
            let _ = this.update(cx, |this, cx| {
                this.read = Some(read);
                cx.notify();
            });
        })
        .detach();
        WhatsNew { read: None }
    })
    .into()
}

pub struct WhatsNew {
    read: Option<Result<Vec<Section>, String>>,
}

impl Render for WhatsNew {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let body = match &self.read {
            None => look::hint("Loading…", pal).px_4().into_any_element(),
            Some(Err(e)) => look::error(format!("Could not load the changelog: {e}"), pal)
                .px_4()
                .into_any_element(),
            Some(Ok(all)) => crate::whats_new::changelog(all, pal, window, cx).into_any_element(),
        };
        div()
            .id("whats-new-section")
            .size_full()
            .overflow_y_scroll()
            .pb_4()
            .child(body)
    }
}
