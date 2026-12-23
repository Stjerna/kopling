//! The range drawer: a panel on the left, over the canvas, with the
//! branch graph and the repo's worktrees.
//!
//! The graph draws only the rows that show, so a long history stays
//! fast.
//!
//! - [`graph`]: drawing the commits tab.
//! - [`pick`]: clicks, keys and drags that pick a range.
//! - [`search`]: the search box.
//! - [`worktrees`]: the worktrees tab.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::keys::{Move, Step, step};
use super::lanes::{
    CommitIndex, GraphRow, History, RefKind, RefLabel, ShownLabel, WORKTREE, Worktree, ago,
    filter_worktrees, layout_lanes, nodes, open_branches, short_path, shown_labels,
};
use crate::api;
use crate::api::view::SavedView;
use crate::graph::DiffRange;
use crate::repo::model::Model;
use crate::right_click;
use crate::saved_view::{self, Saved};
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::{button, close_button, spot};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};

mod graph;
mod pick;
mod search;
#[cfg(all(test, feature = "shot"))]
mod tests;
mod worktrees;

/// Where the drawer starts: below the top bar, so the range stays there
/// to close it.
pub const TOP: f32 = 55.0;
/// Commits loaded at first, and per "Load more".
const PAGE: usize = 200;
/// How long typing pauses before a search runs.
const SEARCH_WAIT: Duration = Duration::from_millis(200);
/// A lane's width, and a row's height.
const LANE: f32 = 14.0;
const ROW: f32 = 32.0;
/// The drawer's width: its default and limits.
const WIDTH: f32 = 820.0;
const MIN_WIDTH: f32 = 360.0;
const MAX_WIDTH: f32 = 1600.0;
/// Open branches listed before "Show all".
const OPEN_BRANCHES: usize = 5;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Commits,
    /// The repo's open pull requests: `github::review::pulls`.
    Pulls,
    Worktrees,
}

/// What the pointer is over, to preview what a click would pick.
#[derive(Clone, Copy, PartialEq)]
enum Hover {
    /// A row, by its place in the graph.
    Row(usize),
    /// A branch or tag label, by its place in the history's refs.
    Label(usize),
}

/// A history, laid out in lanes.
struct Graph {
    history: History,
    rows: Vec<GraphRow>,
    /// How many lanes, for the lanes' width.
    width: usize,
}

impl Graph {
    fn new(history: History) -> Self {
        let (rows, width) = layout_lanes(&nodes(&history));
        Graph {
            history,
            rows,
            width,
        }
    }

    /// The lane color of each commit, by its id.
    fn lane_of(&self, id: &str) -> Option<usize> {
        self.rows.iter().find(|r| r.id == id).map(|r| r.color)
    }
}

/// What the repo is now, for the drawer.
#[derive(Clone, Default)]
struct Repo {
    range: Option<DiffRange>,
    branch: Option<String>,
    base: Option<String>,
    dirty: bool,
    /// The remote's page on the web.
    remote: Option<String>,
}

pub struct Drawer {
    model: WeakEntity<Model>,
    server: Server,
    repo: String,
    /// Gets the focus back when the drawer closes.
    back: Option<FocusHandle>,
    page: Page,
    limit: usize,
    remotes: bool,
    /// The names of branches merged into the default base show.
    show_merged: bool,
    /// Every open branch shows, not just the newest.
    all_branches: bool,
    graph: Option<Arc<Graph>>,
    error: Option<String>,
    hover: Option<Hover>,
    /// The commit a plain click picked, which a shift-click spans from.
    anchor: Option<String>,
    /// The commit a shift-click marked as the start of a range, while the
    /// drawer stays open for the other end.
    pending: Option<String>,
    scroll: UniformListScrollHandle,
    loading: Option<Task<()>>,
    worktrees: Option<Result<Vec<Worktree>, String>>,
    filter: Option<Entity<InputState>>,
    /// The worktree clicked, to open.
    picked: Option<String>,
    /// The Pull requests tab, once picked.
    pulls: Option<Entity<crate::github::review::pulls::PullsTab>>,
    /// A drag of the right edge: where it started, and the width then.
    resize: Option<(Pixels, f32)>,
    /// The graph the model showed when the history was read: a new one
    /// may mean new commits.
    seen: Option<usize>,
    /// The commit search above the list, once drawn.
    search: Option<Entity<InputState>>,
    /// The words searched for: the box's once typing paused. Empty when
    /// the graph shows.
    asked: String,
    /// The matches, without the uncommitted row.
    found: Option<Arc<Graph>>,
    found_limit: usize,
    /// Why the search failed, kept apart so the graph shows again after.
    search_error: Option<String>,
    found_scroll: UniformListScrollHandle,
    /// Waits for typing to pause.
    wait: Option<Task<()>>,
    /// The search that runs: dropped, a stale one never lands.
    searching: Option<Task<()>>,
    /// The loaded commits and the matches, for what a pick spans.
    merged: Option<Arc<History>>,
    /// The row the keys are on, among those that show.
    cursor: Option<usize>,
    /// The keys were put on a row since the drawer opened.
    placed: bool,
    /// The list has the focus, so the keys leave the search box.
    list_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// Which graph the model shows, to tell when it loads a new one.
pub fn graph_key(model: &Model) -> Option<usize> {
    let repo = model.repo_at(model.range.repo);
    repo.graph.as_ref().map(|g| Arc::as_ptr(g) as usize)
}

impl Drawer {
    /// `seen` is the model's [`graph_key`] now.
    pub fn new(
        model: WeakEntity<Model>,
        server: Server,
        repo: String,
        back: Option<FocusHandle>,
        seen: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        if let Some(m) = model.upgrade() {
            subscriptions.push(cx.observe(&m, |this, m, cx| this.sync(m, cx)));
        }
        let remotes = saved_view::saved(cx).remote_branches.unwrap_or(true);
        let show_merged = saved_view::saved(cx).merged_branches.unwrap_or(false);
        let mut this = Drawer {
            model,
            server,
            repo,
            back,
            page: Page::Commits,
            limit: PAGE,
            remotes,
            show_merged,
            all_branches: false,
            graph: None,
            error: None,
            hover: None,
            anchor: None,
            pending: None,
            scroll: UniformListScrollHandle::new(),
            loading: None,
            worktrees: None,
            filter: None,
            picked: None,
            pulls: None,
            resize: None,
            seen,
            search: None,
            asked: String::new(),
            found: None,
            found_limit: PAGE,
            search_error: None,
            found_scroll: UniformListScrollHandle::new(),
            wait: None,
            searching: None,
            merged: None,
            cursor: None,
            placed: false,
            list_focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this.load(cx);
        this
    }

    /// The commit marked as the start of a range, if any.
    pub fn pending(&self) -> Option<&str> {
        self.pending.as_deref()
    }

    /// Drops the start mark. False when there was none.
    pub fn drop_pending(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.pending.take().is_some();
        cx.notify();
        had
    }

    /// Which graph the model shows, to tell when it loads a new one.
    fn graph_key(&self, cx: &App) -> Option<usize> {
        graph_key(self.model.upgrade()?.read(cx))
    }

    /// The model changed. A new graph may come with new commits: read
    /// the history again. Else draw again, for the range and its dot.
    fn sync(&mut self, _: Entity<Model>, cx: &mut Context<Self>) {
        let key = self.graph_key(cx);
        if key != self.seen {
            self.seen = key;
            self.load(cx);
            self.run_search(cx);
            if self.worktrees.is_some() {
                self.load_worktrees(cx);
            }
        }
        cx.notify();
    }

    fn repo_now(&self, cx: &App) -> Repo {
        let Some(m) = self.model.upgrade() else {
            return Repo::default();
        };
        let m = m.read(cx);
        let info = m.repo_at(m.range.repo).info.as_ref();
        Repo {
            range: m.shown_range().cloned(),
            branch: info.and_then(|i| i.branch.clone()),
            base: info.and_then(|i| i.default_base.clone()),
            dirty: info.is_some_and(|i| i.dirty),
            remote: info
                .and_then(|i| i.remote.as_ref())
                .and_then(|r| r.web_url.clone()),
        }
    }

    /// Reads the history, in the background.
    fn load(&mut self, cx: &mut Context<Self>) {
        let (server, repo) = (self.server.clone(), self.repo.clone());
        let (limit, remotes) = (self.limit, self.remotes);
        let work = cx.background_spawn(async move {
            api::history::history(&server, &repo, limit, remotes).map(|h| Arc::new(Graph::new(h)))
        });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                match result {
                    Ok(graph) => {
                        this.graph = Some(graph);
                        this.error = None;
                        this.remerge();
                        this.place_keys(cx);
                    }
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        }));
    }

    fn load_worktrees(&mut self, cx: &mut Context<Self>) {
        let (server, repo) = (self.server.clone(), self.repo.clone());
        let work = cx.background_spawn(async move { api::history::worktrees(&server, &repo) });
        cx.spawn(async move |this, cx| {
            let result = work.await.map_err(|e| format!("{e:#}"));
            let _ = this.update(cx, |this, cx| {
                this.worktrees = Some(result);
                cx.notify();
            });
        })
        .detach();
    }

    fn show_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        // A start mark lasts while the drawer is open on the commits.
        self.pending = None;
        self.hover = None;
        if page == Page::Pulls {
            self.show_pulls(window, cx);
        }
        if page == Page::Worktrees {
            if self.worktrees.is_none() {
                self.load_worktrees(cx);
            }
            if self.filter.is_none() {
                let input =
                    cx.new(|cx| InputState::new(window, cx).placeholder("Filter worktrees"));
                let sub = cx.subscribe(&input, |this: &mut Self, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        this.picked = None;
                        cx.notify();
                    }
                });
                self._subscriptions.push(sub);
                self.filter = Some(input);
            }
            // Ready to type in, as a letter there is not a shortcut.
            if let Some(filter) = &self.filter {
                filter.update(cx, |f, cx| f.focus(window, cx));
            }
        }
        cx.notify();
    }

    fn set_remotes(&mut self, on: bool, cx: &mut Context<Self>) {
        self.remotes = on;
        cx.default_global::<Saved>().0.remote_branches = Some(on);
        let change = SavedView {
            remote_branches: Some(on),
            ..SavedView::default()
        };
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = api::view::save(&server, &change, &[]) {
                kopling_log::warn!("couldn't save the view: {e:#}");
            }
        })
        .detach();
        self.load(cx);
        self.run_search(cx);
        cx.notify();
    }

    fn set_merged(&mut self, on: bool, cx: &mut Context<Self>) {
        self.show_merged = on;
        cx.default_global::<Saved>().0.merged_branches = Some(on);
        let change = SavedView {
            merged_branches: Some(on),
            ..SavedView::default()
        };
        let server = self.server.clone();
        cx.background_spawn(async move {
            if let Err(e) = api::view::save(&server, &change, &[]) {
                kopling_log::warn!("couldn't save the view: {e:#}");
            }
        })
        .detach();
        cx.notify();
    }

    /// Closes the drawer, and gives the focus back.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = &self.back {
            window.focus(back, cx);
        }
        if let Some(m) = self.model.upgrade() {
            m.update(cx, |m, cx| m.close_range(cx));
        }
    }

    /// Whether a search shows, in place of the graph.
    fn is_searching(&self) -> bool {
        !self.asked.is_empty()
    }

    /// The rows that show: the matches while searching, else the graph.
    fn shown(&self) -> Option<Arc<Graph>> {
        if self.is_searching() {
            self.found.clone()
        } else {
            self.graph.clone()
        }
    }

    /// The commits a pick looks in: the loaded ones, and the matches. A
    /// match far back may miss the commits that link it to the rest: a
    /// span to it then compares the two ends directly.
    fn remerge(&mut self) {
        let Some(graph) = self.graph.as_ref().or(self.found.as_ref()) else {
            self.merged = None;
            return;
        };
        let mut history = graph.history.clone();
        if let (Some(_), Some(found)) = (&self.graph, &self.found) {
            let loaded: HashSet<String> = history.commits.iter().map(|c| c.id.clone()).collect();
            let extra = found
                .history
                .commits
                .iter()
                .filter(|c| !loaded.contains(&c.id))
                .cloned()
                .collect::<Vec<_>>();
            history.commits.extend(extra);
        }
        self.merged = Some(Arc::new(history));
    }
}

impl Render for Drawer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let wide = window.viewport_size().width.as_f32();
        let width = saved_view::width("drawer", cx)
            .unwrap_or(WIDTH)
            .min(MAX_WIDTH.min(wide))
            .max(MIN_WIDTH.min(wide));
        let repo = self.repo_now(cx);
        let edge = div()
            .id("drawer-edge")
            .absolute()
            .right(px(-3.0))
            .top_0()
            .bottom_0()
            .w(px(6.0))
            .cursor_col_resize()
            .hover(|el| el.bg(pal.accent.opacity(0.6)))
            .when(self.resize.is_some(), |el| el.bg(pal.accent.opacity(0.6)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    // A double-click puts it back to its first width.
                    if e.click_count == 2 {
                        this.resize = None;
                        saved_view::reset_width(&this.server, "drawer", cx);
                        cx.notify();
                        return;
                    }
                    this.resize = Some((e.position.x, width));
                    cx.notify();
                }),
            )
            .tooltip(crate::widgets::note(
                "Drag to resize. Double-click to reset.",
                "",
            ));
        let body = match self.page {
            Page::Commits => self.commits(&repo, pal, window, cx).into_any_element(),
            Page::Worktrees => self.worktrees(pal, window, cx).into_any_element(),
            Page::Pulls => match &self.pulls {
                Some(pulls) => div()
                    .flex_1()
                    .min_h_0()
                    .child(pulls.clone())
                    .into_any_element(),
                None => div().into_any_element(),
            },
        };
        let drawer =
            div()
                .id("range-drawer")
                .relative()
                .flex()
                .flex_col()
                .w(px(width))
                .h_full()
                .border_r_1()
                .border_color(pal.border)
                .bg(pal.surface)
                .text_color(pal.text)
                .text_size(px(14.0))
                .shadow_lg()
                // A click inside isn't a click on the backdrop.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(self.header(&repo, pal, cx))
                .child(self.tabs(pal, cx))
                .child(body)
                .children(self.model.upgrade().and_then(|m| {
                    crate::git::menu(&m, pal, cx.theme().mono_font_family.clone(), cx)
                }))
                .child(edge);
        div()
            .id("drawer-backdrop")
            .size_full()
            .bg(black().opacity(0.25))
            // The wheel and the mouse stop here: the canvas under it stays put.
            .occlude()
            // Only closes: the canvas under it doesn't get the click.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close(window, cx)
                }),
            )
            .on_mouse_move(cx.listener(Self::on_drag))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            // Pressing or letting go of Shift changes what a click picks.
            .on_modifiers_changed(cx.listener(|this, _, _, cx| {
                if matches!(this.hover, Some(Hover::Row(_))) {
                    cx.notify();
                }
            }))
            .child(drawer)
    }
}

impl Drawer {
    fn header(&self, repo: &Repo, pal: Palette, cx: &mut Context<Self>) -> Div {
        let close = cx.entity().downgrade();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .pl_4()
            .pr_3()
            .pt(px(10.0))
            .pb_1()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .child("Pick changes")
                    .children(
                        self.model
                            .upgrade()
                            .and_then(|m| crate::repos::strip::drawer_repo(&m, pal, cx)),
                    ),
            )
            .children(repo.remote.clone().map(|url| {
                let shown = url
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .to_string();
                div()
                    .id("remote-link")
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.0))
                    .text_color(pal.accent)
                    .cursor_pointer()
                    .hover(|el| el.underline())
                    .child(format!("{shown} ↗"))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }))
            .children(
                self.model
                    .upgrade()
                    .map(|m| crate::git::button(&m, pal, cx)),
            )
            .child(
                close_button(
                    "close-range",
                    pal,
                    Box::new(move |window, cx| {
                        let _ = close.update(cx, |d, cx| d.close(window, cx));
                    }),
                )
                .tooltip(|window, cx| {
                    let key = crate::shortcuts::label(cx, "pick-changes");
                    let note = if key.is_empty() {
                        "Close (Esc)".to_string()
                    } else {
                        format!("Close (Esc or {key})")
                    };
                    gpui_kit::component::tooltip::Tooltip::new(note).build(window, cx)
                }),
            )
    }

    fn tabs(&self, pal: Palette, cx: &mut Context<Self>) -> Div {
        let tab = |name: &'static str, label: &'static str, page: Page, cx: &mut Context<Self>| {
            let on = self.page == page;
            spot(
                div()
                    .id(name)
                    .px(px(10.0))
                    .py(px(4.0))
                    .text_size(px(13.0))
                    .border_b_2()
                    .border_color(if on { pal.accent } else { transparent_black() })
                    .text_color(if on { pal.text } else { pal.muted })
                    .when(on, |el| el.font_weight(FontWeight::SEMIBOLD))
                    .cursor_pointer()
                    .hover(|el| el.text_color(pal.text))
                    .child(label)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.show_page(page, window, cx)),
                    ),
                name,
            )
        };
        let remotes = self.remotes;
        let merged = self.show_merged;
        let check = |name: &'static str, label: &'static str, on: bool| {
            spot(
                div()
                    .id(name)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(14.0))
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(if on { pal.accent } else { pal.muted })
                            .when(on, |el| el.bg(pal.accent))
                            .text_size(px(10.0))
                            .text_color(pal.surface)
                            .when(on, |el| el.child("✓")),
                    )
                    .child(label),
                name,
            )
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .px_4()
            .pt_1()
            .pb_2()
            .child(tab("commits", "Commits", Page::Commits, cx))
            .when_some(self.pulls_host(cx), |el, (host, _)| {
                el.child(tab("pull-requests", host.requests(), Page::Pulls, cx))
            })
            .child(tab("worktrees", "Worktrees", Page::Worktrees, cx))
            .when(self.page == Page::Commits, |el| {
                el.child(
                    check("remote-branches", "Remote branches", remotes)
                        .ml_auto()
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_remotes(!remotes, cx)),
                        ),
                )
                .child(
                    check("merged-branches", "Merged branches", merged)
                        .ml_3()
                        .tooltip(crate::widgets::note(
                            "Names of branches whose work is all in the default branch",
                            "",
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_merged(!merged, cx))),
                )
            })
    }

    /// The code host whose change requests the drawer's tab shows, and
    /// who is logged in there: its CLI is logged in to the repo's server.
    fn pulls_host(&self, cx: &App) -> Option<(crate::hosts::HostKind, String)> {
        let remote = self.repo_now(cx).remote;
        crate::github::review::pulls::available(remote.as_deref(), cx)
    }

    /// Makes the Pull requests tab, which lists them at once. A pick
    /// shows its range and closes the drawer.
    fn show_pulls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pulls) = &self.pulls {
            pulls.update(cx, |p, cx| p.focus(window, cx));
            return;
        }
        let range = self.repo_now(cx).range;
        let current = range.as_ref().and_then(DiffRange::change_number);
        let Some((host, viewer)) = self.pulls_host(cx) else {
            return;
        };
        let viewer = Some(viewer);
        let drawer = cx.entity().downgrade();
        let on_pick: crate::github::review::pulls::OnPick =
            std::rc::Rc::new(move |range, window, cx| {
                let _ = drawer.update(cx, |d, cx| d.pick(range, false, window, cx));
            });
        let (server, repo) = (self.server.clone(), self.repo.clone());
        let pulls = cx.new(|cx| {
            crate::github::review::pulls::PullsTab::new(
                server, repo, host, current, viewer, on_pick, window, cx,
            )
        });
        pulls.update(cx, |p, cx| p.focus(window, cx));
        self.pulls = Some(pulls);
    }

    fn note(text: impl Into<SharedString>, pal: Palette) -> Div {
        div().px_4().py_2().text_color(pal.muted).child(text.into())
    }
}
