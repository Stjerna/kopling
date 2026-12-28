//! What was sent: the prompt an agent got, word for word, with Copy. A
//! dialog over the tab, opened from a comment sent to an agent.

use std::time::Duration;

use gpui_kit::*;

use crate::repo::model::{Dialog, Model};
use crate::theme::Palette;
use crate::widgets::{OnClick, dialog, spot};

/// The dialog's state, in `Model::comments.sent`.
pub struct Shown {
    /// Where it went, like "Claude Code · Rex".
    pub to: String,
    pub prompt: String,
    /// Copy was just clicked.
    pub copied: bool,
}

impl Model {
    /// Opens What was sent for a comment sent to an agent: `prompt`, as
    /// `to` got it.
    pub fn show_agent_sent(&mut self, to: String, prompt: String, cx: &mut Context<Self>) {
        self.comments.sent = Some(Shown {
            to,
            prompt,
            copied: false,
        });
        self.open_dialog(Dialog::Sent, cx);
    }

    /// Copies the prompt, and says so for a moment.
    fn copy_sent(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.comments.sent else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(s.prompt.clone()));
        s.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |m, cx| {
                if let Some(s) = &mut m.comments.sent
                    && s.copied
                {
                    s.copied = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// The dialog, while it shows.
pub fn dialog_of(
    model: &Entity<Model>,
    pal: Palette,
    on_close: OnClick,
    cx: &App,
) -> Option<AnyElement> {
    let shown = model.read(cx).comments.sent.as_ref()?;
    let mono = gpui_kit::component::ActiveTheme::theme(cx)
        .mono_font_family
        .clone();
    let body = div()
        .id("sent-body")
        .flex()
        .flex_col()
        .gap(px(14.0))
        .px_4()
        .pt_1()
        .overflow_y_scroll();
    let body = body
        .child(
            div().flex().gap_1().child("To").child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(shown.to.clone()),
            ),
        )
        .child(part(model, shown.prompt.clone(), shown.copied, pal, &mono));
    Some(dialog("What was sent", 900.0, pal, on_close, body).into_any_element())
}

/// The prompt, as is, with Copy.
fn part(
    model: &Entity<Model>,
    text: String,
    copied: bool,
    pal: Palette,
    mono: &SharedString,
) -> Div {
    let model = model.clone();
    let count = text.chars().count();
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Prompt"),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .text_color(pal.muted)
                        .child(format!("{} characters", thousands(count))),
                )
                .child(spot(
                    div()
                        .id("copy-sent")
                        .px_2()
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(pal.border)
                        .bg(pal.surface_2)
                        .text_size(px(12.0))
                        .cursor_pointer()
                        .hover(|el| el.border_color(pal.accent))
                        .child(crate::widgets::steady(
                            if copied { "Copied" } else { "Copy" },
                            &["Copied", "Copy"],
                        ))
                        .on_click(move |_, _, cx| model.update(cx, |m, cx| m.copy_sent(cx))),
                    "copy-sent",
                )),
        )
        .child(
            div()
                .id("sent-text")
                .max_h(px(320.0))
                .overflow_y_scroll()
                .px(px(10.0))
                .py_2()
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.surface_2)
                .font_family(mono.clone())
                .text_size(px(12.0))
                .child(text),
        )
}

/// 12,345.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::thousands;

    #[test]
    fn counts_with_commas() {
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(1234), "1,234");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
