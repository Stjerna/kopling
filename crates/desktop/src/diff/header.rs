//! The panel's header: the file's name, its counts, and its buttons.

use super::*;

impl DiffPanel {
    pub(super) fn header(
        &self,
        file: &FileNode,
        pal: Palette,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let path = file.path();
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let from = file.renamed_from().map(|old| {
            let (old_folder, old_name) = old.rsplit_once('/').unwrap_or(("", old));
            let shown = if old_folder == folder { old_name } else { old };
            format!("from {shown}")
        });
        let contract = file.contract.as_ref().map(|c| {
            let mut line = "OpenAPI contract".to_string();
            if let Some(title) = &c.title {
                line.push_str(&format!(": {title}"));
            }
            if let Some(version) = &c.version {
                line.push_str(&format!(", version {version}"));
            }
            line
        });
        let outside = self.outside.file.as_ref().map(|o| o.sub().to_string());
        let no_grammar =
            file.language.is_none() && !file.binary && file.contract.is_none() && outside.is_none();
        let open_editor = self
            .editor_line()
            .map(|line| crate::editor::open_button(&self.model, path, line, pal, cx));
        let sub = |text: String| {
            div()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .truncate()
                .child(text)
        };
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap_3()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(pal.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_family(mono.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text)
                            .truncate()
                            .child(name.to_string()),
                    )
                    .when(!folder.is_empty(), |el| {
                        el.child(
                            div()
                                .font_family(mono)
                                .text_size(px(12.0))
                                .text_color(pal.muted)
                                .truncate()
                                .child(format!("{folder}/")),
                        )
                    })
                    .children(from.map(sub))
                    .children(contract.map(sub))
                    .children(
                        outside.clone().map(|text| {
                            div().text_size(px(13.0)).text_color(pal.muted).child(text)
                        }),
                    )
                    .when(no_grammar, |el| {
                        el.child(sub("No grammar for this file type".into()))
                    }),
            )
            .children(self.jumps.back.as_ref().map(|back| {
                spot(
                    div()
                        .id("back")
                        .flex_none()
                        .px_2()
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(pal.border)
                        .text_size(px(12.0))
                        .cursor_pointer()
                        .hover(|el| el.bg(pal.surface_2))
                        .child(format!("← Back to {}", file_name(&back.path)))
                        .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
                    "back",
                )
            }))
            // An outside file has nothing to discard.
            .when(outside.is_none(), |el| {
                el.children(crate::git::discard_button(
                    &self.model,
                    file,
                    &self.range,
                    pal,
                ))
            })
            .children(open_editor)
            .child(spot(
                div()
                    .id("close-panel")
                    .flex_none()
                    .px_1()
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .hover(|el| el.text_color(pal.text))
                    .child("✕")
                    .tooltip(crate::widgets::note("Close (Esc)", ""))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.model.update(cx, |m, cx| m.select(None, cx))
                    })),
                "close-panel",
            ))
    }
}
