//! Drawing the lists: pull request rows and their groups, repo rows,
//! and the cards, chips and notes they're made of.

use super::*;

impl Lists {
    /// A pull request's row, as `PullRequestRow`.
    pub(super) fn pr_row(
        &self,
        pr: &PullRequest,
        lit: bool,
        now: i64,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = key(pr);
        let opening = self.opening.as_deref() == Some(key.as_str());
        let queued = self
            .queue
            .iter()
            .any(|q| q.repo == pr.repo && q.number == pr.number);
        let picked_now = self.picks.has(&key);
        let busy = self.opening.is_some();
        let viewer = self
            .hub
            .upgrade()
            .and_then(|h| h.read(cx).viewer_on(&pr.host));
        let marks = logic::review_marks(&pr.reviews, viewer.as_deref());
        let tip = if pr.local.is_some() {
            format!("Show the changes in #{}", pr.number)
        } else {
            format!("Clone {}, then show #{}", pr.repo, pr.number)
        };
        let add_key = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        };
        let tip: SharedString = format!("{tip}\n{add_key}+click to pick several").into();
        let url = pr.url.clone();
        let menu_url = pr.url.clone();
        let menu_head = pr.head.clone();
        let menu_checks = pr.checks;
        let menu_kind = pr.kind;
        let picked = pr.clone();
        let mono = cx.theme().mono_font_family.clone();
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .flex_none()
                    .font_family(mono.clone())
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(pr.kind.mark(pr.number)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(look::rich(&pr.title, pal, cx)),
            )
            .when(pr.draft, |el| el.child(look::pill("Draft", pal)))
            .children(review_marks(&key, &marks, pal))
            .children(look::checks_dot(format!("checks:{key}"), pr.checks, pal))
            .when(opening, |el| {
                el.child(div().flex_none().text_color(pal.muted).child("Fetching…"))
            })
            .when(queued, |el| {
                el.child(div().flex_none().text_color(pal.muted).child("Waiting…"))
            })
            .child(
                div()
                    .id(SharedString::from(format!("web:{key}")))
                    .flex_none()
                    .px_1()
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .hover(|el| el.text_color(pal.accent))
                    .child("↗")
                    .tooltip(|window, cx| Tooltip::new("Open on the website").build(window, cx))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cx.open_url(&url);
                    }),
            );
        let row = div()
            .id(SharedString::from(format!("pr:{key}")))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px_4()
            .py(px(6.0))
            .cursor(if busy {
                CursorStyle::OperationNotAllowed
            } else {
                CursorStyle::PointingHand
            })
            .border_l_2()
            .border_color(transparent_black())
            .when(lit, |el| el.bg(pal.surface_2))
            .hover(move |el| el.bg(pal.surface_2))
            .when(picked_now, |el| {
                el.bg(pal.accent.opacity(0.14)).border_color(pal.accent)
            })
            .child(line)
            .child(
                div()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(logic::pr_meta(pr, now)),
            )
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                let keys = e.modifiers();
                if keys.control || keys.platform || keys.shift {
                    this.pick_pr(&picked, e, cx);
                } else {
                    this.open_pr(&picked, window, cx);
                }
            }));
        spot(
            row.context_menu(move |menu, _, _| {
                look::pr_menu(menu, menu_kind, &menu_url, &menu_head, menu_checks)
            }),
            format!("pr:{key}"),
        )
        .into_any_element()
    }

    /// One group of pull requests: 0 is the ones waiting for your
    /// review, 1 the ones you opened. Each sits in a card of its own.
    pub(super) fn pull_group(
        &self,
        group: usize,
        query: &str,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = div().flex().flex_col();
        let data = match &self.prs {
            Load::Failed(e) => {
                return body
                    .child(div().mx_4().my(px(6.0)).child(look::error(e.clone(), pal)))
                    .into_any_element();
            }
            Load::Loading => {
                return body
                    .child(note("Loading pull requests…", pal))
                    .into_any_element();
            }
            Load::Ready(data) => data,
        };
        let now = time::now();
        let filtered = self.filters.as_ref().is_some_and(|f| f.count() > 0);
        let (list, empty) = if group == 0 {
            (
                &data.review_requested,
                if filtered {
                    "Nothing matches the filters."
                } else {
                    "Nobody is waiting for you."
                },
            )
        } else {
            (&data.authored, "You have no open pull requests.")
        };
        // The arrows count the rows of the groups before this one.
        let first = if group == 0 {
            0
        } else {
            logic::filter_pull_requests(&data.review_requested, query).len()
        };
        let shown = logic::filter_pull_requests(list, query);
        let body = if list.is_empty() {
            body.child(note(empty, pal))
        } else if shown.is_empty() {
            body.child(note("Nothing here matches.", pal))
        } else {
            let rows: Vec<AnyElement> = shown
                .into_iter()
                .enumerate()
                .map(|(k, pr)| self.pr_row(pr, self.lit == Some(first + k), now, pal, cx))
                .collect();
            body.children(rows)
        };
        // Grows to a height, then scrolls on its own.
        let handle = self.pull_lists[group].clone();
        body.id(("gh-pulls", group))
            .max_h(px(PULLS_MAX))
            .overflow_y_scroll()
            .track_scroll(&self.pull_lists[group])
            .on_scroll(move |_, _, cx| {
                if handle.max_offset().y > px(0.0) {
                    cx.stop_propagation();
                }
            })
            .into_any_element()
    }

    /// How many pull requests a group has, for its card's title.
    pub(super) fn group_count(&self, group: usize) -> Option<usize> {
        match &self.prs {
            Load::Ready(data) if group == 0 => Some(data.review_requested.len()),
            Load::Ready(data) => Some(data.authored.len()),
            _ => None,
        }
    }

    /// A repo's row, as `RepoList`'s buttons.
    pub(super) fn repo_row(
        &self,
        i: usize,
        lit: bool,
        repo: &Repo,
        now: i64,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tip: SharedString = match &repo.local {
            Some(local) => format!("Open {local}").into(),
            None => format!("Clone {}, then open it", repo.repo).into(),
        };
        let sub = logic::repo_sub(repo, now);
        let picked = repo.clone();
        let el = div()
            .id(("gh-repo", i))
            .h(px(ROW))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .when(lit, |el| el.bg(pal.surface_2))
            .hover(move |el| el.bg(pal.surface_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(repo.repo.clone()),
                    )
                    .child(if repo.local.is_some() {
                        div()
                            .flex_none()
                            .px(px(6.0))
                            .rounded(px(4.0))
                            .bg(pal.added_bg)
                            .text_color(pal.added)
                            .text_size(px(12.0))
                            .child("on this computer")
                    } else {
                        div()
                            .flex_none()
                            .text_size(px(13.0))
                            .text_color(pal.muted)
                            .child("not cloned")
                    })
                    .when(repo.private, |el| el.child(look::pill("Private", pal)))
                    .when(repo.fork, |el| el.child(look::pill("Fork", pal))),
            )
            .when(!sub.is_empty(), |el| {
                el.child(
                    div()
                        .truncate()
                        .text_size(px(13.0))
                        .text_color(pal.muted)
                        .child(sub),
                )
            })
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| this.open_repo(&picked, window, cx)));
        spot(el, format!("gh-repo:{}", repo.repo)).into_any_element()
    }

    /// The repos, as `RepoList`: a list that draws only what shows.
    pub(super) fn repos(&self, query: &str, pal: Palette, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col();
        let all = match &self.repos {
            Load::Failed(e) => {
                return body.child(div().mx_4().my(px(6.0)).child(look::error(e.clone(), pal)));
            }
            Load::Loading => return body.child(note("Loading repos…", pal)),
            Load::Ready(all) => all,
        };
        if all.is_empty() {
            return body.child(note("No repos yet.", pal));
        }
        let n = logic::filter_repos(all, query).len();
        if n == 0 {
            return body.child(note("Nothing here matches.", pal));
        }
        let query = query.to_string();
        // The lit row among the repos, after the pull requests.
        let lit = self.lit.and_then(|l| l.checked_sub(self.rows(cx).1));
        body.child(
            div().px_2().child(
                uniform_list(
                    "gh-repos",
                    n,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let Load::Ready(all) = &this.repos else {
                            return Vec::new();
                        };
                        let shown: Vec<Repo> = logic::filter_repos(all, &query)
                            .into_iter()
                            .skip(range.start)
                            .take(range.len())
                            .cloned()
                            .collect();
                        let now = time::now();
                        shown
                            .iter()
                            .enumerate()
                            .map(|(k, r)| {
                                let i = range.start + k;
                                this.repo_row(i, lit == Some(i), r, now, pal, cx)
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.repo_list)
                .map(|list| keep_wheel(list, &self.repo_list))
                .h(px((n as f32 * ROW).min(LIST_MAX))),
            ),
        )
    }
}

/// A card with a title, as `.home-card` and its `h2`.
pub(super) fn card(title: &'static str, pal: Palette) -> Div {
    card_box(pal).child(
        div()
            .px_4()
            .pt_3()
            .pb_1()
            .text_size(px(16.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    )
}

/// [`card`] with a count after its title, and `right` at the right.
pub(super) fn card_with(
    title: &'static str,
    count: Option<usize>,
    right: Option<AnyElement>,
    pal: Palette,
) -> Div {
    card_box(pal).child(
        div()
            .px_4()
            .pt_3()
            .pb_1()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .children(count.map(|n| {
                        div()
                            .text_size(px(13.0))
                            .text_color(pal.muted)
                            .child(n.to_string())
                    })),
            )
            .children(right),
    )
}

/// A filter that is on or off, or a login to pick: a round chip, lit
/// when on.
pub(super) fn chip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    spot(
        div()
            .id(id.clone())
            .flex_none()
            .px(px(10.0))
            .py(px(2.0))
            .rounded_full()
            .border_1()
            .text_size(px(13.0))
            .cursor_pointer()
            .when(on, |el| {
                el.border_color(pal.accent)
                    .bg(pal.accent.opacity(0.14))
                    .text_color(pal.text)
            })
            .when(!on, |el| {
                el.border_color(pal.border)
                    .text_color(pal.muted)
                    .hover(|el| el.text_color(pal.text))
            })
            .child(label.into()),
        id,
    )
}

pub(super) fn card_box(pal: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .pb_2()
        .min_w_0()
        .rounded(px(10.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .shadow_md()
}

/// Quiet words in a card, as `.home-note.hint`.
pub(super) fn note(text: &'static str, pal: Palette) -> Div {
    div()
        .mx_4()
        .my(px(6.0))
        .text_size(px(13.0))
        .text_color(pal.muted)
        .child(text)
}

/// Words in a card, as `.home-note`.
pub(super) fn note_plain(text: &'static str, _pal: Palette) -> Div {
    div().mx_4().my(px(6.0)).child(text)
}
