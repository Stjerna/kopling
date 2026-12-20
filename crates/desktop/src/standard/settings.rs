//! Settings › Standard view: the order of the page's files.

use gpui_kit::*;

use super::logic::Order;
use crate::settings::Slot;
use crate::settings::look;
use crate::theme::Palette;
use crate::widgets::toggles_noted;

pub fn view(slot: &Slot, _: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    cx.new(|_| StandardSettings { slot }).into()
}

pub struct StandardSettings {
    slot: Slot,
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
        div()
            .flex()
            .flex_col()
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
                    let order = if i == 0 { Order::Folders } else { Order::Reading };
                    super::set_file_order(&server, order, cx);
                    let _ = me.update(cx, |_, cx| cx.notify());
                },
            ))
            .child(look::hint(
                "Folders: the files go folder by folder, as the tree lists them. Reading order: the file where the change starts comes first, then the files it uses.",
                pal,
            ))
    }
}
