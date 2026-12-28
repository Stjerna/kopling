//! Settings › Standard view: the order of the page's files, and which
//! start folded.

use gpui_kit::*;

use super::logic::Order;
use crate::settings::Slot;
use crate::settings::{data, look, plain};
use crate::theme::Palette;
use crate::widgets::toggles_noted;

pub fn view(slot: &Slot, window: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    let plain = plain::view(&slot, data::STANDARD, window, cx);
    cx.new(|_| StandardSettings { slot, plain }).into()
}

pub struct StandardSettings {
    slot: Slot,
    plain: AnyView,
}

impl Render for StandardSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let order = crate::saved_view::file_order(cx);
        let on = match order {
            Order::Folders => 0,
            Order::Reading => 1,
        };
        let server = self.slot.server.clone();
        let me = cx.entity().downgrade();
        let order = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_start()
            .gap_3()
            .p_4()
            .child(look::heading("File order"))
            .child(toggles_noted(
                "file-order",
                &["Folders", "Reading order"],
                &[
                    ("As the file tree lists them", ""),
                    ("Where the change starts first", ""),
                ],
                on,
                pal,
                move |i, _, cx| {
                    let order = if i == 0 {
                        Order::Folders
                    } else {
                        Order::Reading
                    };
                    super::set_file_order(&server, order, cx);
                    let _ = me.update(cx, |_, cx| cx.notify());
                },
            ));
        look::with_plain(order, self.plain.clone())
    }
}
