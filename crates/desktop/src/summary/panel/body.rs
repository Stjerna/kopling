//! The summary's text: file links, step notes, who wrote it, and the
//! markdown blocks.

use super::*;

impl SummaryPanel {
    /// A link to a changed file, as a row or inline: accent colored, lit
    /// under the mouse. A file that isn't in the changes is muted text.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn file_button(
        &self,
        name: String,
        path: &str,
        label: AnyElement,
        lines: Option<Lines>,
        pal: Palette,
        k: &Known,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let at = data::canvas_path("", path);
        if !k.files.contains(&at) {
            return div()
                .flex()
                .min_w_0()
                .text_color(pal.muted)
                .child(label)
                .into_any_element();
        }
        let current = k.selected.as_deref() == Some(at.as_str());
        let (open, hover) = (at.clone(), at);
        spot(
            div()
                .id(SharedString::from(name.clone()))
                .flex()
                .min_w_0()
                .px(px(2.0))
                .mx(px(-2.0))
                .rounded(px(4.0))
                .text_color(pal.accent)
                .cursor_pointer()
                .when(current, |el| el.bg(pal.surface_2).underline())
                .hover(|el| el.bg(pal.surface_2).underline())
                .child(label)
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    this.light(inside.then(|| hover.clone()), cx)
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Not a tick too, on a flag's row.
                    cx.stop_propagation();
                    this.open(open.clone(), lines, cx)
                })),
            name,
        )
        .into_any_element()
    }

    /// A step's note, on one line: its number, its file and line, and its
    /// text, cut to fit. A click opens the file at the line. A note whose
    /// line is gone from the diff (`line` is `None`) shows faded, and
    /// says so.
    pub(super) fn note_row(
        &self,
        name: String,
        label: String,
        note: &data::StepNote,
        line: Option<u32>,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let file = file_name(&note.path).to_string();
        let at = match line {
            Some(l) if note.old => format!("{file}:{l} (removed)"),
            Some(l) => format!("{file}:{l}"),
            None => format!("{file}, line gone"),
        };
        let row = div()
            .flex()
            .min_w_0()
            .gap(px(6.0))
            .text_size(px(12.0))
            .child(div().flex_none().text_color(pal.muted).child(label))
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(if line.is_some() {
                        pal.accent
                    } else {
                        pal.muted
                    })
                    .child(at),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(pal.muted)
                    .child(note.text.clone()),
            );
        let Some(l) = line else {
            return row.opacity(0.6).into_any_element();
        };
        let path = data::canvas_path("", &note.path);
        spot(
            row.id(SharedString::from(name.clone()))
                .px(px(2.0))
                .mx(px(-2.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|el| el.bg(pal.surface_2))
                .tooltip(crate::widgets::note(&note.text, ""))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open(path.clone(), Some(Lines { start: l, end: l }), cx)
                })),
            name,
        )
        .into_any_element()
    }

    /// The summary's text: each block its own element, links in it
    /// clickable.
    pub(super) fn body(
        &self,
        view: &View,
        pal: Palette,
        k: &Known,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let base = window.text_style().font();
        let mono: SharedString = cx.theme().mono_font_family.clone();
        let me = cx.entity().downgrade();
        let blocks = text::markdown(&view.body);
        div()
            .px_4()
            .text_size(px(14.0))
            .children(blocks.iter().enumerate().map(|(b, block)| {
                match block {
                    Block::Space => div().h(px(8.0)),
                    Block::Code(lines) | Block::Suggestion(lines) => div()
                        .my(px(6.0))
                        .px(px(8.0))
                        .py(px(6.0))
                        .border_1()
                        .border_color(pal.border)
                        .rounded(px(6.0))
                        .bg(pal.surface_2)
                        .font_family(mono.clone())
                        .text_size(px(12.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child({
                            let text = lines.join("\n");
                            let run = TextRun {
                                len: text.len(),
                                font: Font {
                                    family: mono.clone(),
                                    ..base.clone()
                                },
                                color: pal.text,
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            Selectable::new(("summary-code", b), text, vec![run])
                                .order(select::order(Place::Summary, b as u64))
                        }),
                    Block::Text {
                        spans,
                        heading,
                        marker,
                    } => {
                        let hover = self.hover.filter(|(hb, _)| *hb == b).map(|(_, l)| l);
                        let (words, runs, targets) =
                            rich(spans, *heading, hover, &view.key, &base, &mono, pal, k);
                        let ranges: Vec<Range<usize>> =
                            targets.iter().map(|(r, _)| r.clone()).collect();
                        let clicks = targets.clone();
                        let (click_me, hover_me) = (me.clone(), me.clone());
                        let text = Selectable::new(("summary-text", b), words, runs)
                            .order(select::order(Place::Summary, b as u64))
                            .on_click(ranges, move |i, _, cx| match clicks[i].1.clone() {
                                Target::Web(url) => cx.open_url(&url),
                                Target::File(path, lines) => {
                                    let _ =
                                        click_me.update(cx, |this, cx| this.open(path, lines, cx));
                                }
                            })
                            .on_hover(move |at, _, cx| {
                                let link = at.and_then(|at| {
                                    targets.iter().position(|(r, _)| r.contains(&at))
                                });
                                let path = link.and_then(|l| match &targets[l].1 {
                                    Target::File(path, _) => Some(path.clone()),
                                    Target::Web(_) => None,
                                });
                                let _ = hover_me.update(cx, |this, cx| {
                                    let now = link.map(|l| (b, l));
                                    if this.hover != now
                                        && (now.is_some()
                                            || this.hover.is_some_and(|(hb, _)| hb == b))
                                    {
                                        this.hover = now;
                                        this.light(path, cx);
                                        cx.notify();
                                    }
                                });
                            });
                        div()
                            .flex()
                            .when(*heading, |el| el.mt(px(6.0)))
                            .when_some(marker.clone(), |el, marker| {
                                el.child(
                                    div()
                                        .w(px(20.0))
                                        .flex_none()
                                        .text_color(pal.muted)
                                        .child(marker),
                                )
                            })
                            .child(div().flex_1().min_w_0().child(text))
                    }
                }
            }))
    }

    /// Who wrote it and when, and Remove…, which asks once first.
    pub(super) fn meta(&self, part: &Part, view: &View, pal: Palette, cx: &App) -> Div {
        let mut parts = vec![div().child(view.author.clone())];
        if let Some(at) = time::parse(&view.created_at) {
            parts.push(div().child(time::ago(at, time::now())));
        }
        let suffix = name_suffix(&part.key);
        let removal = self
            .model
            .read(cx)
            .summary
            .removals
            .get(&part.repo)
            .cloned();
        let model = self.model.clone();
        let repo = part.repo.clone();
        let remove = match removal {
            None => spot(
                div()
                    .id(SharedString::from(format!("summary-remove{suffix}")))
                    .ml_auto()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .hover(|el| el.bg(pal.surface_2).text_color(pal.removed))
                    .child("Remove…")
                    .tooltip(crate::widgets::note("Remove this summary", ""))
                    .on_click(move |_, _, cx| {
                        model.update(cx, |m, cx| m.ask_remove_summary(&repo, true, cx))
                    }),
                format!("summary-remove{suffix}"),
            )
            .into_any_element(),
            Some(r) => {
                let (keep_model, keep_repo) = (model.clone(), repo.clone());
                let removing = r.removing;
                div()
                    .w_full()
                    .mt_1()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .border_1()
                    .border_color(pal.border.blend(pal.removed.opacity(0.35)))
                    .rounded(px(6.0))
                    .bg(pal.surface.blend(pal.removed.opacity(0.06)))
                    .text_color(pal.text)
                    .text_size(px(13.0))
                    .child(div().mr_auto().child("Remove this summary?"))
                    .child(
                        small_button(
                            format!("summary-remove-yes{suffix}"),
                            crate::widgets::steady(
                                if removing { "Removing…" } else { "Remove" },
                                &["Removing…", "Remove"],
                            ),
                            pal,
                        )
                        .bg(pal.removed)
                        .border_color(pal.removed)
                        .text_color(pal.surface)
                        .when(removing, |el| el.opacity(0.5))
                        .when(!removing, |el| {
                            el.on_click(move |_, _, cx| {
                                let repo = repo.clone();
                                model.update(cx, |m, cx| m.remove_summary(repo, cx))
                            })
                        }),
                    )
                    .child(
                        small_button(format!("summary-remove-keep{suffix}"), "Keep", pal)
                            .when(removing, |el| el.opacity(0.5))
                            .when(!removing, |el| {
                                el.on_click(move |_, _, cx| {
                                    keep_model.update(cx, |m, cx| {
                                        m.ask_remove_summary(&keep_repo, false, cx)
                                    })
                                })
                            }),
                    )
                    .children(
                        r.error
                            .map(|e| div().w_full().text_color(pal.removed).child(e)),
                    )
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.0))
            .px_4()
            .pb_1()
            .text_size(px(12.0))
            .text_color(pal.muted)
            .children(parts)
            .child(remove)
    }
}

/// A block's spans as one text, and where its links are and go. A link
/// under the mouse (`hover`, by its number) is underlined. A link to a
/// file not in the changes is muted, with a line under it. `key` is the
/// summary's repo's, on a canvas of several.
#[allow(clippy::too_many_arguments)]
pub(super) fn rich(
    spans: &[text::Span],
    heading: bool,
    hover: Option<usize>,
    key: &str,
    base: &Font,
    mono: &SharedString,
    pal: Palette,
    k: &Known,
) -> Rich {
    let weight = |f: &Font, bold: bool| Font {
        weight: if bold || heading {
            FontWeight::SEMIBOLD
        } else {
            f.weight
        },
        ..f.clone()
    };
    let code = Font {
        family: mono.clone(),
        ..base.clone()
    };
    let line = |color: Hsla| UnderlineStyle {
        thickness: px(1.0),
        color: Some(color),
        wavy: false,
    };
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut targets = Vec::new();
    for s in spans {
        if s.text.is_empty() {
            continue;
        }
        let start = text.len();
        text.push_str(&s.text);
        let range = start..text.len();
        let mut run = TextRun {
            len: s.text.len(),
            font: weight(base, s.style == Style::Strong),
            color: pal.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        match s.style {
            Style::Plain | Style::Strong => {}
            Style::Code => {
                run.font = weight(&code, false);
                run.background_color = Some(pal.surface_2);
            }
            Style::Link => {
                let target = s.link.as_deref().unwrap_or_default();
                let goes = match links::file_link(target) {
                    Some(link) => {
                        let at = data::canvas_path(key, &link.path);
                        if k.files.contains(&at) {
                            Some(Target::File(at, link.lines))
                        } else {
                            run.color = pal.muted;
                            run.underline = Some(line(pal.muted));
                            None
                        }
                    }
                    None if links::is_web(target) => Some(Target::Web(target.to_string())),
                    None => None,
                };
                if let Some(goes) = goes {
                    run.color = pal.accent;
                    if hover == Some(targets.len()) {
                        run.underline = Some(line(pal.accent));
                    }
                    targets.push((range, goes));
                }
            }
        }
        runs.push(run);
    }
    if text.is_empty() {
        text.push(' ');
        runs.push(TextRun {
            len: 1,
            font: base.clone(),
            color: pal.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    (text, runs, targets)
}
