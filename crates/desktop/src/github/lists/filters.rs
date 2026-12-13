//! The filters: the panel, the author menu, and the Filters and Refresh
//! buttons.

use super::*;

impl Lists {
    /// Saves `filters`, then loads the pull requests they show. They show
    /// at once; if the server refuses them, the old ones come back.
    pub(super) fn set_filters(&mut self, filters: PullRequestFilters, cx: &mut Context<Self>) {
        let old = self.filters.replace(filters.clone());
        self.filter_error = None;
        self.prs_error = None;
        self.prs = Load::Loading;
        cx.notify();
        let server = self.server.clone();
        let saved = cx.background_spawn(async move { api::github::set_filters(&server, &filters) });
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            let _ = this.update(cx, |this, cx| {
                match saved {
                    Ok(f) => this.filters = Some(f),
                    Err(e) => {
                        this.filters = old;
                        this.filter_error = Some(format!("{e:#}"));
                    }
                }
                this.load_pulls(cx);
            });
        })
        .detach();
    }

    /// Changes the filters with `change`, when they have loaded.
    pub(super) fn change_filters(
        &mut self,
        change: impl FnOnce(&mut PullRequestFilters),
        cx: &mut Context<Self>,
    ) {
        let Some(mut filters) = self.filters.clone() else {
            return;
        };
        change(&mut filters);
        if Some(&filters) != self.filters.as_ref() {
            self.set_filters(filters, cx);
        }
    }

    /// Shows only `login`'s pull requests, or hides them; again takes
    /// that back.
    pub(super) fn pick_author(&mut self, login: String, hide: bool, cx: &mut Context<Self>) {
        self.change_filters(
            move |f| {
                let was = if hide { &f.hide_authors } else { &f.authors }
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(&login));
                f.authors.retain(|a| !a.eq_ignore_ascii_case(&login));
                f.hide_authors.retain(|a| !a.eq_ignore_ascii_case(&login));
                if !was {
                    if hide {
                        f.hide_authors.push(login);
                    } else {
                        f.authors.push(login);
                    }
                }
            },
            cx,
        );
    }

    /// The Authors button, and its menu while open: everyone with pull
    /// requests waiting, most first, each to show only or hide.
    pub(super) fn authors_menu(
        &self,
        filters: &PullRequestFilters,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.authors_open;
        let button = spot(
            div()
                .id("pr-authors")
                .flex()
                .items_center()
                .gap_1()
                .px(px(10.0))
                .py(px(2.0))
                .rounded_full()
                .border_1()
                .border_color(if open { pal.accent } else { pal.border })
                .text_size(px(13.0))
                .text_color(pal.muted)
                .cursor_pointer()
                .hover(|el| el.text_color(pal.text))
                .child("Authors")
                .child(div().text_size(px(10.0)).child("▼"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.authors_open = !this.authors_open;
                    cx.notify();
                })),
            "pr-authors",
        );
        let menu = open.then(|| {
            let rows = logic::author_rows(&self.authors, filters);
            let body = if rows.is_empty() {
                vec![note("Nobody is waiting for you.", pal).into_any_element()]
            } else {
                rows.into_iter()
                    .map(|row| self.author_row(row, pal, cx).into_any_element())
                    .collect()
            };
            div()
                .absolute()
                .top(px(30.0))
                .left_0()
                .w(px(340.0))
                .p_1()
                .rounded(px(8.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.surface)
                .shadow_lg()
                .text_size(px(14.0))
                .text_color(pal.text)
                .occlude()
                .child(
                    div()
                        .id("pr-authors-list")
                        .flex()
                        .flex_col()
                        .max_h(px(320.0))
                        .overflow_y_scroll()
                        .children(body),
                )
        });
        crate::widgets::with_popover(button, menu, {
            let me = cx.entity().downgrade();
            move |cx| {
                let _ = me.update(cx, |this, cx| {
                    this.authors_open = false;
                    cx.notify();
                });
            }
        })
    }

    /// One author in the menu: the login, how many wait, Show and Hide.
    pub(super) fn author_row(
        &self,
        row: logic::AuthorRow,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let pick = |hide: bool, label: &'static str, on: bool, login: String| {
            let id = format!("pr-author-{}:{login}", if hide { "hide" } else { "only" });
            chip(id, label, on, pal).on_click(
                cx.listener(move |this, _, _, cx| this.pick_author(login.clone(), hide, cx)),
            )
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(px(6.0))
            .hover(|el| el.bg(pal.surface_2))
            .child(div().flex_1().min_w_0().truncate().child(row.login.clone()))
            .when(row.count > 0, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(12.0))
                        .text_color(pal.muted)
                        .child(row.count.to_string()),
                )
            })
            .child(pick(false, "Show", row.only, row.login.clone()))
            .child(pick(true, "Hide", row.hidden, row.login))
    }

    /// The filters, under the pull requests' title, while open.
    pub(super) fn filter_panel(&self, pal: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.filters_open {
            return None;
        }
        let Some(filters) = self.filters.clone() else {
            return Some(
                div()
                    .mx_4()
                    .my(px(6.0))
                    .child(match &self.filter_error {
                        Some(e) => look::error(e.clone(), pal).into_any_element(),
                        None => note("Loading filters…", pal).into_any_element(),
                    })
                    .into_any_element(),
            );
        };
        let switches = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                chip(
                    "pr-filter-direct",
                    "Only asked of me",
                    filters.direct_only,
                    pal,
                )
                .tooltip(|window, cx| Tooltip::new("Not through a team I'm on").build(window, cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_filters(|f| f.direct_only = !f.direct_only, cx)
                })),
            )
            .child(
                chip("pr-filter-drafts", "Hide drafts", filters.hide_drafts, pal).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.change_filters(|f| f.hide_drafts = !f.hide_drafts, cx)
                    }),
                ),
            );
        let picked = filters
            .authors
            .iter()
            .map(|a| (a.clone(), false))
            .chain(filters.hide_authors.iter().map(|a| (a.clone(), true)));
        let authors = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(picked.map(|(login, hide)| {
                let label = if hide {
                    format!("Hide {login}")
                } else {
                    format!("Show {login}")
                };
                let id = SharedString::from(format!("pr-filter-author:{}:{login}", u8::from(hide)));
                chip(id, format!("{label}  ×"), true, pal)
                    .tooltip(|window, cx| Tooltip::new("Remove").build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let login = login.clone();
                        this.change_filters(
                            move |f| {
                                let list = if hide {
                                    &mut f.hide_authors
                                } else {
                                    &mut f.authors
                                };
                                list.retain(|a| *a != login);
                            },
                            cx,
                        )
                    }))
            }));
        let authors_menu = self.authors_menu(&filters, pal, cx);
        Some(
            div()
                .mx_4()
                .mt_1()
                .mb_2()
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.bg)
                .child(switches.child(authors_menu))
                .when(
                    filters.authors.len() + filters.hide_authors.len() > 0,
                    |el| el.child(authors),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(pal.muted)
                                .child("Also used for notifications."),
                        )
                        .when(filters.count() > 0, |el| {
                            el.child(spot(
                                div()
                                    .id("pr-filters-clear")
                                    .flex_none()
                                    .text_size(px(12.0))
                                    .text_color(pal.accent)
                                    .cursor_pointer()
                                    .hover(|el| el.underline())
                                    .child("Clear all")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.change_filters(
                                            |f| *f = PullRequestFilters::default(),
                                            cx,
                                        )
                                    })),
                                "pr-filters-clear",
                            ))
                        }),
                )
                .children(self.filter_error.clone().map(|e| look::error(e, pal)))
                .into_any_element(),
        )
    }

    /// The Filters button by the pull requests' title, with how many are
    /// on.
    pub(super) fn filters_button(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = self.filters.as_ref().map_or(0, PullRequestFilters::count);
        let open = self.filters_open;
        spot(
            div()
                .id("pr-filters")
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .text_size(px(13.0))
                .cursor_pointer()
                .text_color(if on > 0 || open { pal.text } else { pal.muted })
                .when(open, |el| el.bg(pal.surface_2))
                .hover(move |el| el.bg(pal.surface_2).text_color(pal.text))
                .child(
                    svg()
                        .path(crate::icons::FILTER)
                        .size(px(14.0))
                        .text_color(if on > 0 { pal.accent } else { pal.muted }),
                )
                .when(on > 0, |el| el.child(on.to_string()))
                .tooltip(|window, cx| Tooltip::new("Filters").build(window, cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.filters_open = !this.filters_open;
                    cx.notify();
                })),
            "pr-filters",
        )
        .into_any_element()
    }

    /// The refresh button by the pull requests' title: loads them again.
    /// It turns while they load.
    pub(super) fn refresh_button(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.prs_busy;
        let icon = svg()
            .path(crate::icons::REFRESH)
            .size(px(14.0))
            .text_color(pal.muted);
        let icon = if busy {
            icon.with_animation(
                "pr-refresh-turn",
                Animation::new(Duration::from_millis(900)).repeat(),
                |el, t| el.with_transformation(Transformation::rotate(percentage(t))),
            )
            .into_any_element()
        } else {
            icon.into_any_element()
        };
        spot(
            div()
                .id("pr-refresh")
                .flex()
                .flex_none()
                .items_center()
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .when(!busy, |el| {
                    el.cursor_pointer().hover(move |el| el.bg(pal.surface_2))
                })
                .child(icon)
                .tooltip(move |window, cx| {
                    Tooltip::new(if busy {
                        "Loading…"
                    } else {
                        "Load pull requests again"
                    })
                    .build(window, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.prs_busy {
                        this.load_pulls(cx);
                    }
                })),
            "pr-refresh",
        )
        .into_any_element()
    }
}
