//! Drawing the commits tab: the branch graph's rows, their lanes and
//! labels, and the open branches above them.

use super::*;

/// The branch graph's lane colors, `--lane-0` to `--lane-7`: the theme's.
pub(super) fn lane_color(i: usize, pal: &Palette) -> Hsla {
    pal.lanes[i % pal.lanes.len()]
}

pub(super) fn lane_x(i: usize) -> f32 {
    LANE / 2.0 + i as f32 * LANE + 4.0
}

pub(super) fn lane_y(y: u8) -> f32 {
    y as f32 * ROW / 2.0
}

impl Drawer {
    pub(super) fn commits(
        &mut self,
        repo: &Repo,
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let search = self.search_box(window, cx);
        let field = div()
            .id("commit-search")
            .flex_none()
            .px_4()
            .pb_2()
            .border_b_1()
            .border_color(pal.border)
            .child(Input::new(&search).text_size(px(13.0)))
            .tooltip(crate::widgets::note(
                "Words in the message, the author, the start of the hash, or a branch name",
                "",
            ));
        let body = match (&self.error, self.is_searching(), &self.graph, &self.found) {
            (None, true, ..) if self.search_error.is_some() => {
                Self::note(self.search_error.clone().unwrap_or_default(), pal).into_any_element()
            }
            (Some(e), ..) => Self::note(e.clone(), pal).into_any_element(),
            (None, false, None, _) => Self::note("Loading…", pal).into_any_element(),
            (None, false, Some(graph), _) => {
                self.graph_list(graph.clone(), false, repo, pal, window, cx)
            }
            (None, true, _, None) => Self::note("Searching…", pal).into_any_element(),
            (None, true, _, Some(found)) if found.rows.is_empty() => {
                Self::note("No commit matches.", pal).into_any_element()
            }
            (None, true, _, Some(found)) => {
                let n = found.rows.len();
                let count = if found.history.more {
                    format!("More than {n} commits match.")
                } else if n == 1 {
                    "1 commit matches.".to_string()
                } else {
                    format!("{n} commits match.")
                };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(Self::note(count, pal).flex_none().pt_0())
                    .child(div().flex_1().min_h_0().child(self.graph_list(
                        found.clone(),
                        true,
                        repo,
                        pal,
                        window,
                        cx,
                    )))
                    .into_any_element()
            }
        };
        let branches = (!self.is_searching())
            .then(|| self.open_branches(repo, pal, cx))
            .flatten();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(branches)
            .child(field)
            .child(div().flex_1().min_h_0().relative().pt(px(6.0)).child(body))
    }

    /// Local branches with work the default base doesn't have, newest
    /// first. A click picks a branch's work, as its name in the graph
    /// does. `None` when there are none.
    pub(super) fn open_branches(
        &self,
        repo: &Repo,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let graph = self.graph.clone()?;
        let refs = &graph.history.refs;
        let open = open_branches(refs);
        if open.is_empty() {
            return None;
        }
        let mono = cx.theme().mono_font_family.clone();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let base = repo
            .base
            .clone()
            .unwrap_or_else(|| "the default branch".into());
        let total = open.len();
        let shown = if self.all_branches {
            total
        } else {
            total.min(OPEN_BRANCHES)
        };
        let rows = open.into_iter().take(shown).map(|i| {
            let r = &refs[i];
            let ahead = r.ahead.unwrap_or(0);
            let behind = r.behind.unwrap_or(0);
            let current = repo.branch.as_deref() == Some(r.name.as_str());
            let dot = graph
                .lane_of(&r.target)
                .map(|c| lane_color(c, &pal))
                .unwrap_or(pal.muted);
            let tip = crate::range::lanes::ahead_behind_tip(&r.name, ahead, behind, &base);
            let row = spot(
                div()
                    .id(("open-branch", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .hover(|el| el.bg(pal.surface_2))
                    .child(div().flex_none().size(px(8.0)).rounded_full().bg(dot))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(px(12.0))
                            .when(current, |el| el.font_weight(FontWeight::SEMIBOLD))
                            .child(r.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.added)
                            .child(format!("↑{ahead}")),
                    )
                    .when(behind > 0, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.removed)
                                .child(format!("↓{behind}")),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .ml_auto()
                            .text_size(px(12.0))
                            .text_color(pal.muted)
                            .child(ago(r.time, now)),
                    )
                    .tooltip(crate::widgets::note(tip, ""))
                    .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                        this.set_hover(Some(Hover::Label(i)), cx)
                    }))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.on_label_click(i, window, cx)),
                    ),
                format!("open-branch:{}", r.name),
            );
            // Around the row, so the menu keeps its own text size.
            div()
                .id(("open-branch-menu", i))
                .child(row)
                .context_menu(label_menu(cx.entity().downgrade(), i))
        });
        let all = self.all_branches;
        Some(
            div()
                .id("open-branches")
                .flex_none()
                .flex()
                .flex_col()
                .px_4()
                .pb_2()
                .on_hover(cx.listener(|this, on: &bool, _, cx| {
                    if !on {
                        this.set_hover(None, cx);
                    }
                }))
                .child(
                    div()
                        .pb_1()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.muted)
                        .child("Open branches"),
                )
                .children(rows)
                .when(total > OPEN_BRANCHES, |el| {
                    el.child(
                        div()
                            .id("show-all-branches")
                            .pl_2()
                            .pt(px(2.0))
                            .text_size(px(12.0))
                            .text_color(pal.accent)
                            .cursor_pointer()
                            .hover(|el| el.underline())
                            .child(if all {
                                "Show fewer".to_string()
                            } else {
                                format!("Show all {total}")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.all_branches = !all;
                                cx.notify();
                            })),
                    )
                }),
        )
    }

    /// The rows of `graph`: the branch graph, or with `flat` the
    /// matches of a search, without lanes.
    pub(super) fn graph_list(
        &self,
        graph: Arc<Graph>,
        flat: bool,
        repo: &Repo,
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let history = self
            .merged
            .clone()
            .unwrap_or_else(|| Arc::new(graph.history.clone()));
        let index = CommitIndex::new(&history);
        let base = repo.base.as_deref();
        let covered = repo
            .range
            .as_ref()
            .map(|r| index.covered(r, base))
            .unwrap_or_default();
        let anchor = self.valid_anchor(&covered);
        let shift = window.modifiers().shift;
        // What a click would pick now: lit instead of what shows.
        let hover_target = self.hover.map(|h| match h {
            Hover::Row(i) => graph
                .rows
                .get(i)
                .and_then(|r| Self::row_target(&index, &r.id, shift, anchor.as_deref())),
            Hover::Label(i) => graph
                .history
                .refs
                .get(i)
                .and_then(|r| index.label(r, repo.branch.as_deref(), base)),
        });
        let shown = match &hover_target {
            Some(Some(target)) => index.covered(target, base),
            _ => covered,
        };
        // A row the pointer is on that a click can't show.
        let blocked = match (self.hover, &hover_target) {
            (Some(Hover::Row(i)), Some(None)) => {
                // A shift-click that would only mark the start is never
                // blocked.
                let marks = shift && anchor.is_none() && graph.rows[i].id != WORKTREE;
                (!marks).then_some(i)
            }
            _ => None,
        };
        let look = Rc::new(RowLook {
            pal,
            mono: cx.theme().mono_font_family.clone(),
            now: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            shown,
            pending: self.pending.clone(),
            blocked,
            branch: repo.branch.clone(),
            dirty: repo.dirty,
            // Outlined while the keys are in the list.
            cursor: self.cursor.filter(|_| !self.search_focused(window, cx)),
            flat,
            labels: shown_labels(
                &graph.history.refs,
                repo.branch.as_deref(),
                self.show_merged,
            ),
        });
        let more = graph.history.more;
        let count = graph.rows.len() + usize::from(more);
        let scroll = if flat {
            &self.found_scroll
        } else {
            &self.scroll
        };
        let list = uniform_list(
            if flat { "found-rows" } else { "graph-rows" },
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|i| match graph.rows.get(i) {
                        Some(row) => this.row(&graph, i, row, &look, cx),
                        None => this.load_more_row(look.pal, cx),
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(scroll)
        .size_full();
        div()
            .id("graph-list")
            .track_focus(&self.list_focus)
            .size_full()
            .relative()
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !on {
                    this.set_hover(None, cx);
                }
            }))
            .child(list)
            .child(Scrollbar::vertical(scroll))
            .into_any_element()
    }

    pub(super) fn load_more_row(&self, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .h(px(ROW))
            .flex()
            .items_center()
            .px_4()
            .child(
                button("load-more", format!("Load {PAGE} more"), pal)
                    .on_click(cx.listener(|this, _, _, cx| this.load_more(cx))),
            )
            .into_any_element()
    }

    pub(super) fn row(
        &self,
        graph: &Graph,
        i: usize,
        row: &GraphRow,
        look: &RowLook,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = look.pal;
        let worktree = row.id == WORKTREE;
        let head = graph.history.head.as_deref() == Some(row.id.as_str());
        let lit = look.shown.contains(&row.id);
        let start = look.pending.as_deref() == Some(row.id.as_str());
        let blocked = look.blocked == Some(i);
        let keys = look.cursor == Some(i);
        let lanes = (!look.flat).then(|| lanes(row.clone(), graph.width, worktree, head, pal));
        // A branch's name takes the color of its lane.
        let lane = (!look.flat).then(|| lane_color(row.color, &pal));
        let labels = look
            .labels
            .get(&row.id)
            .into_iter()
            .flatten()
            .map(|l| {
                let label = &graph.history.refs[l.index];
                self.label(label, l, lane, look, cx)
            })
            .collect::<Vec<_>>();
        let text =
            if worktree {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .italic()
                    .child("Uncommitted changes")
                    .when(!look.dirty, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .italic()
                                .text_size(px(13.0))
                                .text_color(pal.muted)
                                .child(" · none right now"),
                        )
                        .flex()
                    })
            } else {
                // The rows are the commits, under the one for uncommitted
                // changes.
                let first = usize::from(graph.history.head.is_some());
                let commit = i
                    .checked_sub(first)
                    .and_then(|c| graph.history.commits.get(c));
                match commit {
                    Some(c) => {
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().truncate().child(
                                if c.summary.is_empty() {
                                    "(no message)".to_string()
                                } else {
                                    c.summary.clone()
                                },
                            ))
                            .child(
                                div()
                                    .flex_none()
                                    .ml_3()
                                    .font_family(look.mono.clone())
                                    .text_size(px(12.0))
                                    .text_color(pal.muted)
                                    .child(c.short.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.0))
                                    .text_color(pal.muted)
                                    .child(format!("{} · {}", c.author, ago(c.time, look.now))),
                            )
                    }
                    None => div().flex_1(),
                }
            };
        spot(
            div()
                .id(("graph-row", i))
                .h(px(ROW))
                .w_full()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap_2()
                .pl_2()
                .pr_4()
                .whitespace_nowrap()
                .cursor_pointer()
                .when(lit || start, |el| {
                    el.bg(pal.accent.opacity(if start { 0.24 } else { 0.14 }))
                        .border_l(px(3.0))
                        .border_color(pal.accent)
                        // The 3px edge takes from the padding.
                        .pl(px(if look.flat { 13.0 } else { 5.0 }))
                })
                .when(!lit && !start, |el| el.hover(|el| el.bg(pal.surface_2)))
                .when(blocked, |el| el.opacity(0.6).cursor_not_allowed())
                .when(look.flat && !(lit || start), |el| el.pl_4())
                .when(keys, |el| el.border_1().border_color(pal.accent))
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                    this.set_hover(Some(Hover::Row(i)), cx)
                }))
                .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                    this.on_row_click(i, e.modifiers().shift, window, cx)
                }))
                .children(lanes)
                .children(labels)
                .child(text)
                .context_menu({
                    // The uncommitted row has none: an empty menu doesn't open.
                    let this = cx.entity().downgrade();
                    move |menu, _, cx| match this.upgrade() {
                        Some(d) if !worktree => d.read(cx).commit_menu(menu, &this, i, cx),
                        _ => menu,
                    }
                }),
            format!("commit:{i}"),
        )
        .into_any_element()
    }

    /// A branch or tag on its commit. A branch takes its lane's color,
    /// when the lanes show. One that a remote branch is the same as
    /// says so after its name.
    pub(super) fn label(
        &self,
        r: &RefLabel,
        shown: &ShownLabel,
        lane: Option<Hsla>,
        look: &RowLook,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = look.pal;
        let i = shown.index;
        let current = look.branch.as_deref() == Some(r.name.as_str());
        let text = match r.kind {
            RefKind::Tag => format!("🏷 {}", r.name),
            _ => r.name.clone(),
        };
        let lane = lane.filter(|_| r.kind != RefKind::Tag);
        let remote = shown
            .synced
            .as_ref()
            .map(|up| up.split('/').next().unwrap_or(up).to_string());
        let mut el = div()
            .id(("ref", i))
            .flex_none()
            .flex()
            .px(px(7.0))
            .py(px(1.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_color(pal.text)
            .text_size(px(12.0))
            .font_family(look.mono.clone())
            .cursor_pointer()
            .when(r.kind == RefKind::Remote, |el| {
                el.text_color(pal.muted).border_dashed()
            })
            .when(r.kind == RefKind::Tag, |el| el.bg(transparent_black()));
        el = match lane {
            Some(lane) => el
                .border_color(lane)
                .map(|el| match r.kind {
                    RefKind::Remote => el.bg(transparent_black()),
                    _ => el.bg(lane.opacity(if current { 0.32 } else { 0.14 })),
                })
                .when(current, |el| {
                    el.border_2()
                        .px(px(6.0))
                        .py_0()
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .hover(move |el| el.bg(lane.opacity(0.4))),
            None => el
                .when(current, |el| {
                    el.border_color(pal.accent)
                        .text_color(pal.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .hover(|el| el.border_color(pal.accent)),
        };
        let tip = shown
            .synced
            .as_ref()
            .map(|up| format!("{}: same as {up}", r.name));
        let chip = spot(
            el.child(text)
                .children(remote.map(|name| {
                    div()
                        .text_color(pal.muted)
                        .font_weight(FontWeight::NORMAL)
                        .child(format!(" · {name}"))
                }))
                .when_some(tip, |el, tip| el.tooltip(crate::widgets::note(tip, "")))
                .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                    cx.stop_propagation();
                    this.set_hover(Some(Hover::Label(i)), cx)
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.on_label_click(i, window, cx)
                })),
            format!("ref:{}", r.name),
        );
        // Around the label, so the menu doesn't take its code font.
        div()
            .id(("ref-menu", i))
            .flex_none()
            .child(chip)
            .context_menu(label_menu(cx.entity().downgrade(), i))
            .into_any_element()
    }
}

/// What every row needs to draw itself.
pub(super) struct RowLook {
    pal: Palette,
    mono: SharedString,
    now: i64,
    /// The rows to light: the range, or what a click would pick.
    shown: HashSet<String>,
    pending: Option<String>,
    /// The row the pointer is on, if a click there can't show anything.
    blocked: Option<usize>,
    branch: Option<String>,
    dirty: bool,
    /// The row the keys are on, outlined.
    cursor: Option<usize>,
    /// The matches of a search: no lanes.
    flat: bool,
    /// The branch and tag names to draw, by commit.
    labels: HashMap<String, Vec<ShownLabel>>,
}

/// The lines and the dot of one row, painted.
pub(super) fn lanes(
    row: GraphRow,
    width: usize,
    hollow: bool,
    head: bool,
    pal: Palette,
) -> impl IntoElement {
    let wide = lane_x(width.max(1) - 1) + LANE / 2.0 + 4.0;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| point(bounds.left() + px(x), bounds.top() + px(y));
            for l in &row.lines {
                let (x1, y1, x2, y2) = (lane_x(l.from), lane_y(l.y1), lane_x(l.to), lane_y(l.y2));
                let mut path = PathBuilder::stroke(px(2.0));
                path.move_to(at(x1, y1));
                if x1 == x2 {
                    path.line_to(at(x2, y2));
                } else {
                    let mid = (y1 + y2) / 2.0;
                    path.cubic_bezier_to(at(x2, y2), at(x1, mid), at(x2, mid));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, lane_color(l.color, &pal));
                }
            }
            let r = if head { 5.5 } else { 4.0 };
            // The dot's stroke, 2 wide, is half outside it.
            let outer = r + 1.0;
            let center = at(lane_x(row.col), ROW / 2.0);
            let dot = Bounds::new(
                point(center.x - px(outer), center.y - px(outer)),
                size(px(outer * 2.0), px(outer * 2.0)),
            );
            let color = lane_color(row.color, &pal);
            let quad = if hollow {
                PaintQuad {
                    bounds: dot,
                    corner_radii: px(outer).into(),
                    background: pal.surface.into(),
                    border_widths: px(2.0).into(),
                    border_color: color,
                    border_style: BorderStyle::Dashed,
                }
            } else {
                fill(dot, color)
                    .corner_radii(px(outer))
                    .border_widths(px(2.0))
                    .border_color(pal.surface)
            };
            window.paint_quad(quad);
        },
    )
    .flex_none()
    .w(px(wide))
    .h(px(ROW))
}

/// The right-click menu of branch or tag label `i`, by its place in the
/// history's refs: show its changes, copy its name, open it on GitHub.
pub(super) fn label_menu(
    this: WeakEntity<Drawer>,
    i: usize,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |menu, _, cx| {
        let Some(d) = this.upgrade() else {
            return menu;
        };
        let drawer = d.read(cx);
        let Some(r) = drawer.shown().and_then(|g| g.history.refs.get(i).cloned()) else {
            return menu;
        };
        let show = this.clone();
        let menu = menu
            .item(
                PopupMenuItem::new("Show its changes").on_click(move |_, window, cx| {
                    if let Some(d) = show.upgrade() {
                        d.update(cx, |d, cx| d.on_label_click(i, window, cx));
                    }
                }),
            )
            .separator()
            .item(right_click::copy("Copy name", r.name.clone()));
        let Some((host, remote)) = drawer
            .repo_now(cx)
            .remote
            .and_then(|r| super::pick::web_host(r, cx))
        else {
            return menu;
        };
        let (tag, tree) = match host {
            crate::hosts::HostKind::GitHub => ("releases/tag", "tree"),
            crate::hosts::HostKind::GitLab => ("-/tags", "-/tree"),
        };
        let page = match r.kind {
            RefKind::Tag => Some(format!("{tag}/{}", r.name)),
            RefKind::Branch => Some(format!("{tree}/{}", r.name)),
            RefKind::Remote => r.name.split_once('/').map(|(_, b)| format!("{tree}/{b}")),
        };
        match page {
            Some(page) => menu.link(
                format!("Open on {}", host.name()),
                format!("{remote}/{page}"),
            ),
            None => menu,
        }
    }
}
