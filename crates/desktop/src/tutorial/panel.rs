//! Settings › Tutorial: opens the tour, or the first-run setup again.

use gpui_kit::*;

use super::StartTour;
use crate::onboarding::RunSetup;
use crate::settings::Slot;
use crate::settings::look::{self, Look};
use crate::theme::Palette;

pub fn view(slot: &Slot, _: &mut Window, cx: &mut App) -> AnyView {
    let slot = slot.clone();
    cx.new(|_| TutorialSection { slot }).into()
}

pub struct TutorialSection {
    slot: Slot,
}

impl Render for TutorialSection {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let slot = self.slot.clone();
        let open = look::button("open-tutorial", "Open the tutorial", Look::Plain, true, pal)
            .on_click(move |_, window, cx| {
                // Settings closes; the tour opens in a new tab.
                window.dispatch_action(Box::new(StartTour(1)), cx);
                slot.close(cx);
            });
        let slot = self.slot.clone();
        let setup = look::button("run-setup", "Run setup again", Look::Plain, true, pal).on_click(
            move |_, window, cx| {
                window.dispatch_action(Box::new(RunSetup), cx);
                slot.close(cx);
            },
        );
        div()
            .px_4()
            .flex()
            .flex_col()
            .items_start()
            .gap_3()
            .text_size(px(14.0))
            .child(
                "A guided tour of kopling on a demo project. It opens in a new tab, so your canvas stays as it is.",
            )
            .child(open)
            .child(div().pt_2().child(look::heading("Setup")))
            .child("The steps from the first time you opened kopling: theme, editor, accounts and agents.")
            .child(setup)
    }
}
