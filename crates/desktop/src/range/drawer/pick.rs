//! Picking a range in the drawer: clicks on rows and branch names, the
//! keys, the commit menu, and dragging over rows.

use super::*;
use crate::hosts::HostKind;

impl Drawer {
    /// Shows `next`. `stay` keeps the drawer open, so a shift-click can
    /// still span from it.
    pub(super) fn pick(
        &mut self,
        next: DiffRange,
        stay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hover = None;
        if let Some(m) = self.model.upgrade() {
            m.update(cx, |m, cx| m.pick_range(next, cx));
        }
        if !stay {
            self.close(window, cx);
        }
        cx.notify();
    }

    /// A shift-click spans from the start mark, or else from the commit
    /// clicked before, as long as that is still what's shown.
    pub(super) fn valid_anchor(&self, covered: &HashSet<String>) -> Option<String> {
        self.pending
            .clone()
            .or_else(|| self.anchor.clone().filter(|a| covered.contains(a.as_str())))
    }

    pub(super) fn row_target(
        index: &CommitIndex,
        id: &str,
        shift: bool,
        anchor: Option<&str>,
    ) -> Option<DiffRange> {
        if id == WORKTREE {
            return Some(DiffRange::Uncommitted);
        }
        match (shift, anchor) {
            (true, Some(anchor)) => index.span(anchor, id),
            _ => index.single(id),
        }
    }

    pub(super) fn on_row_click(
        &mut self,
        row: usize,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(graph), Some(history)) = (self.shown(), self.merged.clone()) else {
            return;
        };
        let Some(id) = graph.rows.get(row).map(|r| r.id.clone()) else {
            return;
        };
        self.cursor = Some(row);
        let repo = self.repo_now(cx);
        let index = CommitIndex::new(&history);
        let covered = repo
            .range
            .as_ref()
            .map(|r| index.covered(r, repo.base.as_deref()))
            .unwrap_or_default();
        let anchor = self.valid_anchor(&covered);
        // A shift-click with nothing to span from marks the start, and the
        // drawer stays open for the other end.
        if shift && anchor.is_none() && id != WORKTREE {
            self.pending = Some(id);
            cx.notify();
            return;
        }
        let Some(next) = Self::row_target(&index, &id, shift, anchor.as_deref()) else {
            return;
        };
        self.pending = None;
        if id == WORKTREE {
            self.anchor = None;
        } else if !shift || anchor.is_none() {
            self.anchor = Some(id.clone());
        }
        // A plain click on a commit shows it but leaves the drawer open,
        // so a shift-click can pick the other end of a range.
        self.pick(next, id != WORKTREE && !shift, window, cx);
    }

    pub(super) fn on_label_click(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(graph), Some(history)) = (self.shown(), self.merged.clone()) else {
            return;
        };
        let repo = self.repo_now(cx);
        let index = CommitIndex::new(&history);
        let Some(r) = graph.history.refs.get(i) else {
            return;
        };
        let Some(next) = index.label(r, repo.branch.as_deref(), repo.base.as_deref()) else {
            return;
        };
        self.anchor = None;
        self.pending = None;
        self.pick(next, false, window, cx);
    }

    /// The right-click menu of commit row `row`: show it, or from it up
    /// to HEAD, start a range at it, copy its hash or message, open it
    /// on GitHub.
    pub(super) fn commit_menu(
        &self,
        menu: PopupMenu,
        this: &WeakEntity<Self>,
        row: usize,
        cx: &App,
    ) -> PopupMenu {
        let Some(graph) = self.shown() else {
            return menu;
        };
        let Some(id) = graph.rows.get(row).map(|r| r.id.clone()) else {
            return menu;
        };
        let Some(commit) = graph.history.commits.iter().find(|c| c.id == id).cloned() else {
            return menu;
        };
        let head = graph.history.head.clone();
        let on = |f: fn(&mut Self, &str, &mut Window, &mut Context<Self>), id: &str| {
            let (this, id) = (this.clone(), id.to_string());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                if let Some(d) = this.upgrade() {
                    d.update(cx, |d, cx| f(d, &id, window, cx));
                }
            }
        };
        let show = this.clone();
        let mut menu = menu.item(PopupMenuItem::new("Show this commit").on_click(
            move |_, window, cx| {
                if let Some(d) = show.upgrade() {
                    d.update(cx, |d, cx| d.on_row_click(row, false, window, cx));
                }
            },
        ));
        if head.as_deref().is_some_and(|h| h != id) {
            menu = menu.item(
                PopupMenuItem::new("Show from here to now")
                    .on_click(on(|d, id, window, cx| d.pick_to_head(id, window, cx), &id)),
            );
        }
        let start = self.pending.as_deref() == Some(id.as_str());
        menu = menu
            .item(
                PopupMenuItem::new("Start a range here")
                    .checked(start)
                    .on_click(on(
                        |d, id, _, cx| {
                            d.pending = Some(id.to_string());
                            cx.notify();
                        },
                        &id,
                    )),
            )
            .separator()
            .item(right_click::copy("Copy hash", commit.id.clone()))
            .item(right_click::copy("Copy message", commit.summary.clone()));
        match self.repo_now(cx).remote.and_then(|r| web_host(r, cx)) {
            Some((HostKind::GitHub, remote)) => menu
                .separator()
                .link("Open on GitHub", format!("{remote}/commit/{}", commit.id)),
            Some((HostKind::GitLab, remote)) => menu
                .separator()
                .link("Open on GitLab", format!("{remote}/-/commit/{}", commit.id)),
            None => menu,
        }
    }

    /// Shows the commits from `id` up to HEAD.
    pub(super) fn pick_to_head(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(graph), Some(history)) = (self.shown(), self.merged.clone()) else {
            return;
        };
        let Some(head) = graph.history.head.clone() else {
            return;
        };
        let Some(next) = CommitIndex::new(&history).span(id, &head) else {
            return;
        };
        self.anchor = None;
        self.pending = None;
        self.pick(next, false, window, cx);
    }

    /// Once the graph shows, the keys start on the picked changes, or on
    /// HEAD.
    pub(super) fn place_keys(&mut self, cx: &mut Context<Self>) {
        if self.placed || self.is_searching() {
            return;
        }
        let (Some(graph), Some(history)) = (self.graph.clone(), self.merged.clone()) else {
            return;
        };
        self.placed = true;
        let repo = self.repo_now(cx);
        let index = CommitIndex::new(&history);
        let covered = repo
            .range
            .as_ref()
            .map(|r| index.covered(r, repo.base.as_deref()))
            .unwrap_or_default();
        let head = graph.history.head.as_deref();
        let at = graph
            .rows
            .iter()
            .position(|r| covered.contains(&r.id))
            .or_else(|| graph.rows.iter().position(|r| Some(r.id.as_str()) == head));
        if let Some(i) = at {
            self.cursor = Some(i);
            self.scroll.scroll_to_item(i, ScrollStrategy::Center);
        }
    }

    /// Moves the keys through the rows. From the search box, they go to
    /// the first row.
    pub fn move_keys(&mut self, mv: Move, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.shown() else {
            return;
        };
        if self.search_focused(window, cx) {
            self.cursor = None;
        }
        // The rows that fit, less one, as a page.
        let high = window.viewport_size().height.as_f32() - TOP - 200.0;
        let page = ((high / ROW).floor() as usize).saturating_sub(1);
        let at = self.cursor;
        match step(mv, at, shown.rows.len(), page, shown.history.more) {
            Step::Row(i) => {
                self.cursor = Some(i);
                let scroll = if self.is_searching() {
                    &self.found_scroll
                } else {
                    &self.scroll
                };
                scroll.scroll_to_item(i, ScrollStrategy::Nearest);
                window.focus(&self.list_focus, cx);
            }
            Step::Search => self.focus_search(window, cx),
            Step::More => self.load_more(cx),
            Step::Stay => {}
        }
        cx.notify();
    }

    /// Enter on the list: picks the row the keys are on. False when none
    /// is.
    pub fn pick_cursor(
        &mut self,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(at) = self.cursor else {
            return false;
        };
        self.on_row_click(at, shift, window, cx);
        true
    }

    /// Enter in the search box: picks the first match.
    pub(super) fn pick_first(&mut self, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_searching() && self.found.as_ref().is_some_and(|f| !f.rows.is_empty()) {
            self.on_row_click(0, shift, window, cx);
        }
    }

    pub(super) fn set_hover(&mut self, hover: Option<Hover>, cx: &mut Context<Self>) {
        if self.hover != hover {
            self.hover = hover;
            cx.notify();
        }
    }

    pub(super) fn on_drag(
        &mut self,
        e: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((start, width)) = self.resize else {
            return;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            self.end_drag(cx);
            return;
        }
        let wide = window.viewport_size().width.as_f32();
        let width = (width + (e.position.x - start).as_f32())
            .min(MAX_WIDTH.min(wide))
            .max(MIN_WIDTH.min(wide));
        saved_view::set_width("drawer", width, cx);
        cx.notify();
    }

    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.resize.take().is_some() {
            saved_view::save_width(&self.server, "drawer", cx);
            cx.notify();
        }
    }
}

/// The code host of a remote's page, when kopling knows its links:
/// github.com, or GitLab.
pub(super) fn web_host(remote: String, cx: &App) -> Option<(HostKind, String)> {
    let kind = crate::gitlab::kind_of_url(&remote, cx);
    (kind == HostKind::GitLab || remote.contains("github.com")).then_some((kind, remote))
}
