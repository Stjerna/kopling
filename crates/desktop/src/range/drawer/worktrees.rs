//! The drawer's worktrees tab: the list, opening one, adding one, and
//! its menu.

use super::*;

impl Drawer {
    /// Opens a worktree in a tab of its own, or the tab that has it.
    /// Opens a worktree in place of this tab's repo, or with `new_tab` in
    /// a tab of its own. A tab that has it already comes to the front.
    pub(super) fn open_worktree(
        &mut self,
        path: String,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(window, cx);
        if let Some(app) = crate::app::Kopling::of(window, cx) {
            app.update(cx, |app, cx| match new_tab {
                true => app.open(vec![path], window, cx),
                false => app.open_here(vec![path], window, cx),
            });
        }
    }

    /// Shows a worktree next to the repos on this canvas.
    pub(super) fn add_worktree(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(window, cx);
        let path = std::fs::canonicalize(&path)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(path);
        if let Some(m) = self.model.upgrade() {
            m.update(cx, |m, cx| m.add_repos(vec![path], cx));
        }
    }

    pub(super) fn worktrees(
        &mut self,
        pal: Palette,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let filter_text = self
            .filter
            .as_ref()
            .map(|f| f.read(cx).value().to_string())
            .unwrap_or_default();
        let field = self.filter.as_ref().map(|f| {
            div()
                .px_4()
                .pt_1()
                .pb_2()
                .child(Input::new(f).text_size(px(13.0)))
        });
        let body = match &self.worktrees {
            None => Self::note("Loading worktrees…", pal).into_any_element(),
            Some(Err(e)) => Self::note(e.clone(), pal).into_any_element(),
            Some(Ok(list)) => self.worktree_list(list.clone(), &filter_text, pal, cx),
        };
        let picked = self.picked.clone();
        // A canvas with several repos adds to itself: Open here would
        // throw the set away.
        let several = self.model.upgrade().is_some_and(|m| m.read(cx).several());
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(pal.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .children(picked.clone()),
            )
            .when_some(picked, |el, path| {
                let (here, add) = (path.clone(), path.clone());
                let add = button("add-here", "Add to this canvas", pal).on_click(cx.listener(
                    move |this, _, window, cx| this.add_worktree(add.clone(), window, cx),
                ));
                let primary = |el: Stateful<Div>| {
                    el.border_color(pal.accent)
                        .bg(pal.accent)
                        .text_color(white())
                };
                el.child(
                    button("open-new-tab", "Open in new tab", pal).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.open_worktree(path.clone(), true, window, cx)
                        },
                    )),
                )
                .map(|el| match several {
                    true => el.child(primary(add)),
                    false => el.child(add).child(primary(
                        button("open-here", "Open here", pal).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_worktree(here.clone(), false, window, cx)
                            },
                        )),
                    )),
                })
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(field)
            .child(div().flex_1().min_h_0().relative().child(body))
            .child(footer)
    }

    pub(super) fn worktree_list(
        &self,
        list: Vec<Worktree>,
        filter: &str,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let main = list.first().map(|w| w.path.clone()).unwrap_or_default();
        let shown: Vec<Worktree> = filter_worktrees(&list, filter)
            .into_iter()
            .cloned()
            .collect();
        let mut notes = Vec::new();
        if list.len() == 1 {
            notes.push("No other worktrees");
        }
        if shown.is_empty() {
            notes.push("No worktree matches.");
        }
        let mono = cx.theme().mono_font_family.clone();
        let picked = self.picked.clone();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let shown = Rc::new(shown);
        let rows = shown.clone();
        let this = cx.entity().downgrade();
        let list = uniform_list(
            "worktree-rows",
            shown.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let wt = &rows[i];
                        let path = wt.path.clone();
                        let on = picked.as_deref() == Some(wt.path.as_str());
                        let hint = |text: String| {
                            div()
                                .flex_none()
                                .text_size(px(13.0))
                                .text_color(pal.muted)
                                .child(text)
                        };
                        spot(
                            div()
                                .id(("worktree", i))
                                .h(px(52.0))
                                .px_2()
                                .py(px(2.0))
                                .child(
                                    div()
                                        .id(("worktree-row", i))
                                        .size_full()
                                        .flex()
                                        .flex_col()
                                        .justify_center()
                                        .px(px(10.0))
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(if on {
                                            pal.accent
                                        } else {
                                            transparent_black()
                                        })
                                        .when(on, |el| el.bg(pal.surface_2))
                                        .hover(|el| el.bg(pal.surface_2))
                                        .when(wt.missing, |el| el.opacity(0.5))
                                        .when(!wt.missing, |el| {
                                            el.cursor_pointer().on_click(cx.listener(
                                                move |this, e: &ClickEvent, window, cx| {
                                                    if e.click_count() >= 2 {
                                                        this.open_worktree(
                                                            path.clone(),
                                                            false,
                                                            window,
                                                            cx,
                                                        );
                                                    } else {
                                                        this.picked = Some(path.clone());
                                                        cx.notify();
                                                    }
                                                },
                                            ))
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .flex_none()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(wt.branch.clone().unwrap_or_else(
                                                            || {
                                                                format!(
                                                                    "Detached at {}",
                                                                    wt.head
                                                                        .as_deref()
                                                                        .unwrap_or("nothing")
                                                                )
                                                            },
                                                        )),
                                                )
                                                .when(wt.dirty, |el| {
                                                    el.child(
                                                        div()
                                                            .flex_none()
                                                            .size(px(7.0))
                                                            .rounded_full()
                                                            .bg(pal.modified),
                                                    )
                                                })
                                                .when(wt.current, |el| {
                                                    el.child(
                                                        div()
                                                            .flex_none()
                                                            .px(px(6.0))
                                                            .rounded(px(4.0))
                                                            .bg(pal.added_bg)
                                                            .text_color(pal.added)
                                                            .text_size(px(12.0))
                                                            .child("open now"),
                                                    )
                                                })
                                                .when(wt.path == main, |el| {
                                                    el.child(hint("main checkout".into()))
                                                })
                                                .when(wt.missing, |el| {
                                                    el.child(hint("folder gone".into()))
                                                })
                                                .when_some(wt.time, |el, t| {
                                                    el.child(hint(format!(
                                                        "last commit {}",
                                                        ago(t, now)
                                                    )))
                                                }),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .font_family(mono.clone())
                                                .text_size(px(12.0))
                                                .text_color(pal.muted)
                                                .child(short_path(&wt.path, &main).to_string()),
                                        ),
                                )
                                .context_menu({
                                    let this = this.clone();
                                    let (path, missing) = (wt.path.clone(), wt.missing);
                                    move |menu, _, cx| match missing {
                                        true => menu,
                                        false => worktree_menu(menu, &this, &path, cx),
                                    }
                                }),
                            format!("worktree:{i}"),
                        )
                        .into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .size_full();
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(notes.into_iter().map(|n| Self::note(n, pal)))
            .child(div().flex_1().min_h_0().child(list))
            .into_any_element()
    }
}

/// The right-click menu of a worktree: open it here, in a new tab, or
/// next to this canvas's repos, or copy its path.
pub(super) fn worktree_menu(
    menu: PopupMenu,
    this: &WeakEntity<Drawer>,
    path: &str,
    cx: &App,
) -> PopupMenu {
    let several = this
        .upgrade()
        .and_then(|d| d.read(cx).model.upgrade())
        .is_some_and(|m| m.read(cx).several());
    let item = |label: &'static str,
                f: fn(&mut Drawer, String, &mut Window, &mut Context<Drawer>)| {
        let (this, path) = (this.clone(), path.to_string());
        PopupMenuItem::new(label).on_click(move |_, window, cx| {
            if let Some(d) = this.upgrade() {
                d.update(cx, |d, cx| f(d, path.clone(), window, cx));
            }
        })
    };
    let menu = match several {
        true => menu,
        false => menu.item(item("Open here", |d, p, w, cx| {
            d.open_worktree(p, false, w, cx)
        })),
    };
    menu.item(item("Open in new tab", |d, p, w, cx| {
        d.open_worktree(p, true, w, cx)
    }))
    .item(item("Add to this canvas", |d, p, w, cx| {
        d.add_worktree(p, w, cx)
    }))
    .separator()
    .item(right_click::copy("Copy path", path))
}
