//! One repo's section, the Ask… button that writes a summary, and the
//! GitHub pull request's card.

use super::*;

impl SummaryPanel {
    /// One repo's section: its name and Ask… with several repos, then
    /// its summary, faded while a new one is written, or lines that
    /// stand in for it, or what to do when it has none.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn section(
        &self,
        part: &Part,
        several: bool,
        can_ask: bool,
        pal: Palette,
        k: &Known,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let busy = self.model.read(cx).summary_writing(&part.repo);
        let suffix = name_suffix(&part.key);
        let mono = cx.theme().mono_font_family.clone();
        let head = several.then(|| {
            div()
                .mx_4()
                .mb_1()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x(px(8.0))
                .gap_y(px(4.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .child(part.key.clone()),
                )
                .when(can_ask, |el| {
                    el.child(self.ask(
                        &part.repo,
                        true,
                        part.view.is_some(),
                        &suffix,
                        pal,
                        window,
                        cx,
                    ))
                })
        });
        let pull = self
            .model
            .read(cx)
            .pull_request_info(&part.repo)
            .cloned()
            .map(|info| {
                self.pull_request(&part.repo, &info, &suffix, pal, mono.clone(), window, cx)
            });
        // With a PR above it, kopling's summary gets a name, so the two
        // don't read as one.
        let label = pull.is_some().then(|| {
            div()
                .px_4()
                .pb_1()
                .text_size(px(12.0))
                .text_color(pal.muted)
                .child("kopling summary")
        });
        let content = match &part.view {
            None if busy => skeleton(&suffix, pal),
            Some(view) => self
                .summary(part, view, pal, k, window, cx)
                .when(busy, |el| el.opacity(0.45)),
            None => div()
                .px_4()
                .py_1()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child(text::draw::flowing(
                    "summary-empty",
                    &text::markdown(writing::EMPTY),
                    &window.text_style().font(),
                    &text::draw::Look {
                        // A hint: muted.
                        pal: crate::theme::Palette {
                            text: pal.muted,
                            ..pal
                        },
                        mono,
                        size: px(13.0),
                        on_link: None,
                    },
                )),
        };
        div()
            .children(head)
            .children(pull)
            .children(label)
            .child(content)
    }

    /// Ask for a summary of `repo`: the summary's agent writes it, with
    /// a moving bar and a clock meanwhile, and Stop waiting. `compact` is
    /// the small button beside a repo's name, with several repos; `again`
    /// says the repo has a summary already.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask(
        &self,
        repo: &str,
        compact: bool,
        again: bool,
        suffix: &str,
        pal: Palette,
        window: &mut Window,
        cx: &App,
    ) -> Div {
        use crate::agents::For;
        use crate::agents::data::Status;
        let m = self.model.read(cx);
        let ask = m.summary.asks.get(repo).cloned().unwrap_or_default();
        let send = m.summary_send(repo).cloned();
        let to = m.agents.connection(repo, For::Summary).map(|c| c.label());
        let held = m.agents.held(repo, For::Summary);
        let root = div().text_size(px(14.0)).when(compact, |el| el.flex_none());
        if let Some(d) = send.as_ref().filter(|d| d.waiting()) {
            let started = *self
                .talk_since
                .borrow_mut()
                .entry(d.id)
                .or_insert_with(std::time::Instant::now);
            window.request_animation_frame();
            let model = self.model.clone();
            let id = d.id;
            return root
                .w_full()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(6.0))
                .child(crate::progress::card(
                    SharedString::from(format!("summary-progress{suffix}")),
                    writing::writing(d),
                    started,
                    pal,
                ))
                .child(
                    small_button(format!("summary-stop{suffix}"), "Stop waiting", pal)
                        .on_click(move |_, _, cx| model.update(cx, |m, cx| m.stop_waiting(id, cx))),
                );
        }
        let error = ask.error.clone().or_else(|| {
            send.as_ref()
                .filter(|d| d.status == Status::NoAnswer)
                .map(|d| format!("No summary: {}", d.why.clone().unwrap_or_default()))
        });
        let error = error.map(|e| {
            div()
                .mt(px(6.0))
                .text_size(px(13.0))
                .text_color(pal.removed)
                .child(e)
        });
        let ready = !ask.sending && held.is_none();
        let label = if ask.sending {
            "Asking…"
        } else {
            writing::label(compact, again)
        };
        let label = crate::widgets::steady(label, &[writing::label(compact, again)]);
        let note = held.unwrap_or_else(|| writing::title(to.as_deref()));
        let model = self.model.clone();
        let asked = repo.to_string();
        root.when(error.is_some(), |el| el.w_full())
            .flex()
            .flex_col()
            .items_start()
            .child(
                small_button(format!("ask-summary{suffix}"), label, pal)
                    .when(!compact, |el| el.w_full().justify_center())
                    // With no summary yet, asking is what to do: the
                    // main button.
                    .when(!compact && !again, |el| {
                        el.bg(pal.accent)
                            .border_color(pal.accent)
                            .text_color(pal.surface)
                    })
                    .tooltip(crate::widgets::note(&note, ""))
                    .when(!ready, |el| el.opacity(0.5))
                    .when(ready, |el| {
                        el.on_click(move |_, window, cx| {
                            let repo = asked.clone();
                            model.update(cx, |m, cx| m.ask_summary(repo, window, cx))
                        })
                    }),
            )
            .children(error)
    }

    /// A pull request's title, author and description, above its repo's
    /// summary. The author wrote it on GitHub, so it sits apart from
    /// kopling's summary, in a card of its own. Folded to its title until
    /// its top row is clicked.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pull_request(
        &self,
        repo: &str,
        info: &ReviewInfo,
        suffix: &str,
        pal: Palette,
        mono: SharedString,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.pr_open.contains(repo);
        let host = crate::gitlab::kind_of_url(&info.url, cx);
        let base = window.text_style().font();
        let url = info.url.clone();
        let link = spot(
            div()
                .id(SharedString::from(format!("pr-description-link{suffix}")))
                .ml_auto()
                .text_color(pal.accent)
                .cursor_pointer()
                .hover(|el| el.underline())
                .child(format!("On {}", host.name()))
                .on_click(move |_, _, cx| {
                    // Not a click on the row too, which folds the card.
                    cx.stop_propagation();
                    cx.open_url(&url);
                }),
            format!("pr-description-link{suffix}"),
        );
        let mut meta = vec![
            div().w(px(10.0)).child(if open { "▾" } else { "▸" }),
            div().font_weight(FontWeight::SEMIBOLD).child(host.name()),
            div().child(host.mark(info.number)),
        ];
        if !info.author.is_empty() {
            meta.push(div().child(format!("by {}", info.author)));
        }
        let toggle = {
            let repo = repo.to_string();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.pr_open.remove(&repo) {
                    this.pr_open.insert(repo.clone());
                }
                cx.notify();
            })
        };
        let top = spot(
            div()
                .id(SharedString::from(format!("pr-card-fold{suffix}")))
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(8.0))
                .px_3()
                .pt_2()
                .pb_1()
                .text_size(px(12.0))
                .text_color(pal.muted)
                .cursor_pointer()
                .children(meta)
                .child(link)
                .on_click(toggle),
            format!("pr-card-fold{suffix}"),
        );
        let title = div()
            .px_3()
            .pb_2()
            .text_size(px(14.0))
            .font_weight(FontWeight::BOLD)
            .child(text::draw::flowing(
                SharedString::from(format!("pr-description-title{suffix}")),
                &text::markdown(&info.title),
                &base,
                &text::draw::Look {
                    pal,
                    mono: mono.clone(),
                    size: px(14.0),
                    on_link: None,
                },
            ));
        let body = open.then(|| {
            let inner = if info.body.is_empty() {
                div()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child("No description.")
            } else {
                div().text_size(px(14.0)).child(text::draw::flowing(
                    SharedString::from(format!("pr-description{suffix}")),
                    &text::markdown(&info.body),
                    &base,
                    &text::draw::Look {
                        pal,
                        mono,
                        size: px(14.0),
                        on_link: None,
                    },
                ))
            };
            div()
                .px_3()
                .pt_2()
                .pb_2()
                .border_t_1()
                .border_color(pal.border)
                .child(inner)
        });
        div()
            .mx_4()
            .mb_3()
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .child(top)
            .child(title)
            .children(body)
    }
}
