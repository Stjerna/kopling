//! One summary: its text, its flags, and the files it never names.

use super::*;

impl SummaryPanel {
    /// One summary: its text, its flags, the files it never names.
    pub(super) fn summary(
        &self,
        part: &Part,
        view: &View,
        pal: Palette,
        k: &Known,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mono: SharedString = cx.theme().mono_font_family.clone();
        let flags = data::sorted(&view.flags);
        let own_steps: Vec<&TabStep> = k.steps.iter().filter(|s| s.key == view.key).collect();
        // With steps, the files no step names; else the server's list of
        // files the summary never names.
        let unnamed_paths: Vec<String> = if own_steps.is_empty() {
            view.not_mentioned.clone()
        } else {
            steps::not_in_steps(&k.steps, &view.key, &k.order)
        };
        let among: Vec<&str> = flags
            .iter()
            .map(|f| f.path.as_str())
            .chain(unnamed_paths.iter().map(String::as_str))
            .chain(
                own_steps
                    .iter()
                    .flat_map(|s| s.paths.iter().map(String::as_str)),
            )
            .collect();
        let hints = folder_hints(&among);
        let label = |path: &str, line: Option<u32>| {
            div()
                .flex()
                .min_w_0()
                .font_family(mono.clone())
                .text_size(px(13.0))
                .children(
                    hints
                        .get(path)
                        .filter(|h| !h.is_empty())
                        .map(|h| div().text_color(pal.muted).child(h.clone())),
                )
                .child(div().truncate().child(file_name(path).to_string()))
                .children(line.map(|l| div().text_color(pal.muted).child(format!(":{l}"))))
                .into_any_element()
        };
        let heading = |title: &'static str| {
            div()
                .flex()
                .items_baseline()
                .px_4()
                .pt_4()
                .pb_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::BOLD)
                .child(title)
        };
        let list: Rc<Checklist> = self.model.read(cx).summary.checklist.clone();
        let summary_key = checklist::summary_key(&part.repo, &view.created_at);
        let suffix = name_suffix(&part.key);
        let reason_font = window.text_style().font();
        let look = text::draw::Look {
            pal,
            mono: mono.clone(),
            size: px(14.0),
            on_link: None,
        };
        let flag_rows: Vec<AnyElement> = flags
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let lines = f.line.map(|l| Lines { start: l, end: l });
                let file = self.file_button(
                    format!("flag{suffix}:{i}"),
                    &f.path,
                    label(&f.path, f.line),
                    lines,
                    pal,
                    k,
                    cx,
                );
                let must = f.level == Level::Must;
                let done = list.has(&summary_key, &checklist::flag_key(f, &view.key));
                let (model, view_rc, flag) = (self.model.clone(), view.clone(), (*f).clone());
                // The whole row ticks it. The file link still opens the
                // file.
                spot(
                    div()
                        .id(SharedString::from(format!("check{suffix}:{i}")))
                        .flex()
                        .items_start()
                        .gap_2()
                        .mx(px(-6.0))
                        .px(px(6.0))
                        .py(px(4.0))
                        .when(i > 0, |el| el.mt(px(2.0)))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(|el| el.bg(pal.surface_2))
                        .tooltip(crate::widgets::note(checklist::box_title(done), ""))
                        .on_click(move |_, window, cx| {
                            // A drag that selected the reason ticks nothing.
                            if select::dragged(window, cx) {
                                return;
                            }
                            model.update(cx, |m, cx| m.tick_flag(&view_rc, &flag, !done, cx))
                        })
                        .child(check_box(done, pal))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(done, |el| el.opacity(0.5))
                                .child(
                                    div().flex().items_baseline().gap_2().child(file).child(
                                        div()
                                            .flex_none()
                                            .text_size(px(12.0))
                                            .when(must, |el| {
                                                el.font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(pal.text)
                                            })
                                            .when(!must, |el| el.text_color(pal.muted))
                                            .child(f.level.label()),
                                    ),
                                )
                                .child(
                                    div().mt(px(2.0)).text_size(px(14.0)).child(
                                        text::draw::flowing_struck(
                                            ("flag-reason", i),
                                            &text::comment_text(&f.reason),
                                            &reason_font,
                                            &look,
                                            done,
                                        )
                                        .order(select::order(Place::Summary, (1 << 20) + i as u64)),
                                    ),
                                ),
                        ),
                    format!("check{suffix}:{i}"),
                )
                .into_any_element()
            })
            .collect();
        let step_rows: Vec<AnyElement> = own_steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                let chips: Vec<AnyElement> = step
                    .files
                    .iter()
                    .enumerate()
                    .map(|(j, (path, lines))| {
                        let lines = lines.map(|l| Lines {
                            start: l.start,
                            end: l.end,
                        });
                        self.file_button(
                            format!("step-file{suffix}:{i}:{j}"),
                            path,
                            label(path, lines.map(|l| l.start)),
                            lines,
                            pal,
                            k,
                            cx,
                        )
                    })
                    .collect();
                let placed = k.placed.get(&step.id);
                let number_of = k.steps.iter().position(|s| s.id == step.id).unwrap_or(i) + 1;
                let notes: Vec<AnyElement> = step
                    .notes
                    .iter()
                    .enumerate()
                    .map(|(j, n)| {
                        let line = placed.and_then(|p| p.get(j).copied().flatten());
                        self.note_row(
                            format!("step-note{suffix}:{i}:{j}"),
                            format!("{number_of}.{}", j + 1),
                            n,
                            line,
                            pal,
                            cx,
                        )
                    })
                    .collect();
                let done = list.has(&summary_key, &step.tick_key());
                let on = k.picked.as_deref() == Some(step.id.as_str());
                let changed: Vec<String> = step
                    .paths
                    .iter()
                    .filter(|p| k.files.contains(*p))
                    .cloned()
                    .collect();
                let seen = steps::reviewed_count(&changed, &k.reviewed);
                let all_seen = !changed.is_empty() && seen == changed.len();
                let number = k.steps.iter().position(|s| s.id == step.id).unwrap_or(i) + 1;
                let (tick_model, tick_step) = (self.model.clone(), (*step).clone());
                let (pick_model, pick_id) = (self.model.clone(), step.id.clone());
                let tick = spot(
                    div()
                        .id(SharedString::from(format!("step-check{suffix}:{i}")))
                        .flex_none()
                        .cursor_pointer()
                        .tooltip(crate::widgets::note(checklist::box_title(done), ""))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            tick_model.update(cx, |m, cx| m.tick_step(&tick_step, !done, cx))
                        })
                        .child(check_box(done, pal)),
                    format!("step-check{suffix}:{i}"),
                );
                let progress = if all_seen && !done {
                    div().text_color(pal.accent).child("All files reviewed")
                } else {
                    div()
                        .text_color(pal.muted)
                        .child(format!("{seen}/{}", changed.len()))
                };
                let key_note = if number <= 9 {
                    format!(" ({number})")
                } else {
                    String::new()
                };
                let note = if on {
                    "Show the whole change again (0)".to_string()
                } else {
                    format!("Show only this step's files{key_note}")
                };
                spot(
                    div()
                        .id(SharedString::from(format!("step{suffix}:{i}")))
                        .flex()
                        .items_start()
                        .gap_2()
                        .mx(px(-6.0))
                        .px(px(6.0))
                        .py(px(6.0))
                        .when(i > 0, |el| el.mt(px(2.0)))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if on {
                            pal.accent
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .when(on, |el| el.bg(pal.accent.opacity(0.08)))
                        .when(on, |el| {
                            let row = self.picked_row.clone();
                            el.relative().child(
                                canvas(move |bounds, _, _| row.set(Some(bounds)), |_, _, _, _| {})
                                    .absolute()
                                    .size_full(),
                            )
                        })
                        .cursor_pointer()
                        .hover(|el| el.bg(pal.surface_2))
                        .tooltip(crate::widgets::note(&note, ""))
                        .on_click(move |_, window, cx| {
                            if select::dragged(window, cx) {
                                return;
                            }
                            pick_model.update(cx, |m, cx| {
                                m.pick_step(if on { None } else { Some(&pick_id) }, cx);
                            })
                        })
                        .child(tick)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(done, |el| el.opacity(0.5))
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(pal.muted)
                                                .child(number.to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .when(done, |el| el.line_through())
                                                .child(step.title.clone()),
                                        )
                                        .child(
                                            div().flex_none().text_size(px(12.0)).child(progress),
                                        ),
                                )
                                .when(!step.why.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .mt(px(2.0))
                                            .text_size(px(13.0))
                                            .text_color(pal.muted)
                                            .child(step.why.clone()),
                                    )
                                })
                                .when(!chips.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .mt(px(4.0))
                                            .flex()
                                            .flex_wrap()
                                            .gap_x(px(12.0))
                                            .gap_y(px(2.0))
                                            .children(chips),
                                    )
                                })
                                .when(!notes.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .mt(px(4.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .children(notes),
                                    )
                                }),
                        ),
                    format!("step{suffix}:{i}"),
                )
                .into_any_element()
            })
            .collect();
        let steps_checked = own_steps
            .iter()
            .filter(|s| list.has(&summary_key, &s.tick_key()))
            .count();
        let steps_total = own_steps.len();
        let checked = list.count(&summary_key, &flags, &view.key);
        let total = flags.len();
        let unnamed_heading = if own_steps.is_empty() {
            "Not in the summary"
        } else {
            "Not in any step"
        };
        let unnamed: Vec<AnyElement> = unnamed_paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                self.file_button(
                    format!("unnamed{suffix}:{i}"),
                    path,
                    label(path, None),
                    None,
                    pal,
                    k,
                    cx,
                )
            })
            .collect();
        div()
            .child(self.meta(part, view, pal, cx))
            .when(view.out_of_date, |el| {
                el.child(
                    div()
                        .mx_4()
                        .mt_2()
                        .mb_1()
                        .px(px(10.0))
                        .py(px(6.0))
                        .border_1()
                        .border_dashed()
                        .border_color(pal.border)
                        .rounded(px(6.0))
                        .text_size(px(14.0))
                        .text_color(pal.muted)
                        .child("Out of date"),
                )
            })
            .when(!view.body.is_empty(), |el| {
                el.child(self.body(view, pal, k, window, cx))
            })
            .when(!step_rows.is_empty(), |el| {
                el.child(spot(
                    div()
                        .id(SharedString::from(format!("summary-steps{suffix}")))
                        .child(
                            heading("Steps").child(
                                div()
                                    .ml(px(8.0))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(pal.muted)
                                    .child(checklist::checked_label(steps_checked, steps_total)),
                            ),
                        )
                        .child(div().px_4().children(step_rows)),
                    if suffix.is_empty() {
                        "summary-steps".to_string()
                    } else {
                        format!("summary-steps{suffix}")
                    },
                ))
            })
            .when(!flag_rows.is_empty(), |el| {
                el.child(
                    heading("Flagged").child(
                        div()
                            .ml(px(8.0))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(pal.muted)
                            .child(checklist::checked_label(checked, total)),
                    ),
                )
                .child(div().px_4().children(flag_rows))
            })
            .when(!unnamed.is_empty(), |el| {
                el.child(heading(unnamed_heading)).child(
                    div()
                        .px_4()
                        .flex()
                        .flex_col()
                        .items_start()
                        .children(unnamed),
                )
            })
    }
}
