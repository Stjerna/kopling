//! Settings › Canvas: which way links run, and the zoom to a picked card.

use gpui_kit::*;
use kopling_canvas::Direction;

use super::{Slot, data, look, plain};
use crate::api::view::SavedView;
use crate::theme::Palette;
use crate::widgets::toggles_noted;

pub fn view(slot: &Slot, window: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    let plain = plain::view(&slot, data::CANVAS, window, cx);
    cx.new(|_| CanvasSettings { slot, plain }).into()
}

struct CanvasSettings {
    slot: Slot,
    plain: AnyView,
}

impl Render for CanvasSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const ALL: [Direction; 2] = [Direction::Right, Direction::Down];
        let pal = Palette::of(window);
        let now = crate::saved_view::direction(cx);
        let server = self.slot.server.clone();
        let direction = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_start()
            .gap_3()
            .p_4()
            .child(look::heading("Direction"))
            .child(toggles_noted(
                "settings-direction",
                &["Left to right", "Top to bottom"],
                &[
                    ("A file sits to the left of the files it uses", ""),
                    ("A file sits above the files it uses", ""),
                ],
                ALL.iter().position(|d| *d == now).unwrap_or(0),
                pal,
                move |i, _, cx| {
                    let change = SavedView {
                        direction: Some(ALL[i]),
                        ..SavedView::default()
                    };
                    crate::saved_view::save_flag(&server, change, cx);
                    cx.refresh_windows();
                },
            ))
            .child(look::hint("For Flow and Folders.", pal));
        look::with_plain(direction, self.plain.clone())
    }
}
