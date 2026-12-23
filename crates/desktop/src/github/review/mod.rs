//! A pull request on the canvas: the Review button in the top bar,
//! **R** with no file open, line comments on GitHub with their
//! reactions and resolved threads, and live mode downloading the pull
//! request again when new commits come.
//!
//! - [`logic`]: what it says and picks (no GPUI).
//! - [`dialog`]: the review dialog: Comment, Request changes, Approve.
//! - [`pulls`]: the range drawer's Pull requests tab.
//! - Here: the tab's part (`Model::github_review`), the loads and their
//!   timers, the button, and what the diff panel and the Comments panel
//!   ask of it.
//!
//! A pull request can be reviewed when its range was opened from a list
//! (`refs/kopling/pr/N`) and `gh` is logged in to its repo's host. Every
//! call goes through the server, which runs `gh`.

pub mod dialog;
pub mod logic;
pub mod pulls;
#[cfg(all(test, feature = "shot"))]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::ReviewInfo;
use super::logic::PR_REFRESH_SECS;
use super::look;
use crate::api;
use crate::comments::data::{Comment, ReactionKind, Thread};
use crate::comments::place::{PanelThread, threads};
use crate::graph::DiffRange;
use crate::hosts::HostKind;
use crate::repo::model::{Dialog, Model};
use crate::theme::Palette;
use crate::widgets::spot;
use dialog::ReviewDialog;
use logic::{RepoOn, Target};

/// How many repo colors there are: `Palette::repos`.
const REPO_COLORS: usize = 6;

/// The tab's pull requests, in `Model::github_review`.
#[derive(Default)]
pub struct State {
    /// The pull requests on the canvas that can be reviewed.
    pub targets: Rc<Vec<Target>>,
    /// Their reviews and titles, by [`Target::key`].
    pub infos: HashMap<String, ReviewInfo>,
    /// Their line comments, oldest first, by [`Target::key`]: as the
    /// last load brought them, with what was posted here since.
    pub comments: HashMap<String, Vec<Comment>>,
    /// Comments posted from here, by [`Target::key`].
    posted: HashMap<String, Vec<Comment>>,
    /// Counts up each time `comments` changes.
    pub version: usize,
    /// How many threads they make, and how many are open, for the
    /// Comments button.
    pub counts: (usize, usize),
    /// The list to pick a pull request shows: several are on the canvas.
    pub picking: bool,
    /// When a click outside closed the list: the same click on the
    /// button must not open it again.
    closed_at: Option<Instant>,
    /// The review dialog, while it shows.
    pub dialog: Option<Entity<ReviewDialog>>,
    /// The targets' keys, to tell when they change.
    key: String,
    /// Hears a new login, which may make a pull request reviewable.
    hub: Option<Subscription>,
    /// Watches GitLab's logins too, for merge requests.
    gitlab_hub: Option<Subscription>,
    /// Asks GitHub again now and then, while the targets stay.
    _ticks: Option<Task<()>>,
}

impl Model {
    /// Works out which pull requests can be reviewed, after a load or a
    /// login. New ones load their reviews and comments at once.
    pub fn sync_review(&mut self, cx: &mut Context<Self>) {
        let Some(hub) = crate::github::hub(cx) else {
            return;
        };
        if self.github_review.hub.is_none() {
            self.github_review.hub = Some(cx.observe(&hub, |m, _, cx| m.sync_review(cx)));
        }
        let gitlab = crate::gitlab::hub(cx);
        if self.github_review.gitlab_hub.is_none()
            && let Some(gitlab) = &gitlab
        {
            self.github_review.gitlab_hub = Some(cx.observe(gitlab, |m, _, cx| m.sync_review(cx)));
        }
        let status = hub.read(cx).status.clone();
        let gitlab_status = gitlab.and_then(|g| g.read(cx).status.clone());
        let repos: Vec<RepoOn> = self
            .repos
            .iter()
            .map(|r| RepoOn {
                repo: &r.path,
                name: &r.name,
                range: r.range.as_ref(),
                web_url: r
                    .info
                    .as_ref()
                    .and_then(|i| i.remote.as_ref())
                    .and_then(|r| r.web_url.as_deref()),
            })
            .collect();
        let colors = REPO_COLORS;
        let targets = logic::targets(
            &repos,
            |kind, host| match kind {
                HostKind::GitHub => Some(status.as_ref()?.account_on(host)?.login.clone()),
                HostKind::GitLab => Some(gitlab_status.as_ref()?.account_on(host)?.login.clone()),
            },
            colors,
        );
        let key: Vec<String> = targets.iter().map(Target::key).collect();
        let key = key.join("\n");
        if key == self.github_review.key && *self.github_review.targets == targets {
            return;
        }
        let r = &mut self.github_review;
        if key != r.key {
            r.infos.clear();
            r.comments.clear();
            r.posted.clear();
            r.picking = false;
            r.version += 1;
            r.counts = (0, 0);
        }
        r.key = key;
        r.targets = Rc::new(targets);
        r._ticks = None;
        if !r.targets.is_empty() {
            self.load_reviews(cx);
            self.load_github_comments(cx);
            self.github_review._ticks = Some(ticks(cx));
        }
        cx.notify();
    }

    /// The pull request repo `repo` shows, if it can be reviewed.
    pub fn review_target(&self, repo: &str) -> Option<&Target> {
        self.github_review.targets.iter().find(|t| t.repo == repo)
    }

    /// What GitHub last said of the pull request repo `repo` shows: its
    /// title, reviews and description. `None` until it answers, and in a
    /// build without GitHub.
    pub fn pull_request_info(&self, repo: &str) -> Option<&ReviewInfo> {
        let target = self.review_target(repo)?;
        self.github_review.infos.get(&target.key())
    }

    /// Asks GitHub for each pull request's reviews and title.
    pub fn load_reviews(&mut self, cx: &mut Context<Self>) {
        for t in self.github_review.targets.iter().cloned() {
            let server = self.server.clone();
            let (repo, number) = (t.repo.clone(), t.number);
            let work =
                cx.background_spawn(async move { api::host::review_info(&server, &repo, number) });
            cx.spawn(async move |this, cx| {
                // An error, like being offline, keeps what shows.
                let Ok(info) = work.await else { return };
                let _ = this.update(cx, |m, cx| {
                    if m.github_review.targets.contains(&t) {
                        m.github_review.infos.insert(t.key(), info);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Reads each pull request's line comments again. Ones posted here
    /// while it loads stay.
    pub fn load_github_comments(&mut self, cx: &mut Context<Self>) {
        for t in self.github_review.targets.iter().cloned() {
            let key = t.key();
            let before = self.github_review.posted.get(&key).map_or(0, Vec::len);
            let server = self.server.clone();
            let (repo, host, number) = (t.repo.clone(), t.host, t.number);
            let work = cx
                .background_spawn(async move { api::host::comments(&server, &repo, host, number) });
            cx.spawn(async move |this, cx| {
                let Ok(loaded) = work.await else { return };
                let _ = this.update(cx, |m, cx| {
                    let r = &mut m.github_review;
                    if !r.targets.contains(&t) {
                        return;
                    }
                    let since = r
                        .posted
                        .get(&key)
                        .map_or(&[][..], |p| &p[before.min(p.len())..]);
                    let all = logic::merge(loaded, since);
                    if r.comments.get(&key) != Some(&all) {
                        r.comments.insert(key, all);
                        m.comments_changed(cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Downloads each pull request again when new commits were pushed.
    /// New commits on top reach the canvas through live mode, as the ref
    /// moved; a rebase moves where the range starts, so it changes.
    fn refresh_pull_requests(&mut self, cx: &mut Context<Self>) {
        for t in self.github_review.targets.iter().cloned() {
            let server = self.server.clone();
            let (repo, number) = (t.repo.clone(), t.number);
            let work =
                cx.background_spawn(async move { api::host::refresh(&server, &repo, number) });
            cx.spawn(async move |this, cx| {
                let Ok(next) = work.await else { return };
                let _ = this.update(cx, |m, cx| {
                    // New commits came: the reviews may be outdated now.
                    if next.is_some() {
                        m.load_reviews(cx);
                    }
                    let Some(now) = m.repos.get(t.index).and_then(|r| r.range.clone()) else {
                        return;
                    };
                    if now.change_number() != Some(t.number) {
                        return;
                    }
                    if let Some(moved) = super::logic::range_after_refresh(&now, next.as_ref()) {
                        m.pick_range_of(t.index, moved, cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Shows `range` for repo `index`. The others keep theirs.
    fn pick_range_of(&mut self, index: usize, range: DiffRange, cx: &mut Context<Self>) {
        if index >= self.repos.len() {
            return;
        }
        self.keep_ranges();
        self.repos[index].asked = Some(range);
        self.steps.reset();
        self.reload(cx);
    }

    /// **R** with no file open, or the button: opens the review, or the
    /// list to pick one when several pull requests are on the canvas.
    /// False when none can be reviewed.
    pub fn review_pull_request(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.github_review.targets.len() {
            0 => false,
            1 => {
                self.open_review(0, window, cx);
                true
            }
            _ => {
                self.github_review.picking = true;
                cx.notify();
                true
            }
        }
    }

    /// Opens the review dialog of target `i`.
    pub fn open_review(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.github_review.targets.get(i).cloned() else {
            return;
        };
        self.github_review.picking = false;
        let model = cx.entity().downgrade();
        let server = self.server.clone();
        self.github_review.dialog =
            Some(cx.new(|cx| ReviewDialog::new(model, server, target, window, cx)));
        self.open_dialog(Dialog::Review, cx);
    }

    /// A review was sent: the dialog closes, the note says so, and the
    /// reviews load again.
    pub fn review_sent(&mut self, message: String, cx: &mut Context<Self>) {
        if self.dialog == Some(Dialog::Review) {
            self.close_top(cx);
        }
        self.github_review.dialog = None;
        self.git_done(message, false, false, cx);
        self.load_reviews(cx);
    }

    /// Closes the list of pull requests to review.
    pub fn close_review_picker(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.github_review.picking) {
            self.github_review.closed_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// The button opens the list, or closes it. A press that just closed
    /// it, from outside the list, leaves it closed.
    fn toggle_review_picker(&mut self, cx: &mut Context<Self>) {
        let r = &mut self.github_review;
        let just = r
            .closed_at
            .take()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(100));
        if !just {
            r.picking = !r.picking;
            cx.notify();
        }
    }

    /// The GitHub threads on `path` (relative to `repo`), with their
    /// paths as the canvas has them: `key` in front.
    pub fn github_threads(&self, repo: &str, path: &str, key: &str) -> Vec<Thread> {
        let Some(t) = self.review_target(repo) else {
            return Vec::new();
        };
        let Some(comments) = self.github_review.comments.get(&t.key()) else {
            return Vec::new();
        };
        let on: Vec<Comment> = comments
            .iter()
            .filter(|c| c.path == path)
            .map(|c| Comment {
                path: crate::repos::workspace::prefixed(key, &c.path),
                ..c.clone()
            })
            .collect();
        threads(&on)
            .into_iter()
            .map(|t| Thread {
                comments: t.into_iter().cloned().collect(),
            })
            .collect()
    }

    /// The comments changed: count their threads again, and tell.
    fn comments_changed(&mut self, cx: &mut Context<Self>) {
        let threads = self.github_panel_threads();
        let open = crate::comments::place::open_count(&threads);
        let r = &mut self.github_review;
        r.counts = (threads.len(), open);
        r.version += 1;
        cx.notify();
    }

    /// Every pull request's threads, for the Comments panel.
    pub fn github_panel_threads(&self) -> Vec<PanelThread> {
        let r = &self.github_review;
        logic::panel_threads(r.targets.iter().filter_map(|t| {
            let comments = r.comments.get(&t.key())?;
            Some((t, comments.as_slice()))
        }))
    }

    /// Shows a comment just posted on repo `repo`'s pull request, before
    /// the next load brings it.
    pub fn posted_on_github(&mut self, repo: &str, comment: Comment, cx: &mut Context<Self>) {
        let Some(key) = self.review_target(repo).map(Target::key) else {
            return;
        };
        let r = &mut self.github_review;
        r.posted
            .entry(key.clone())
            .or_default()
            .push(comment.clone());
        logic::add(r.comments.entry(key).or_default(), comment);
        self.comments_changed(cx);
    }

    /// Shows the user's reaction to comment `id`, or that it was taken
    /// back.
    pub fn reacted_on_github(
        &mut self,
        repo: &str,
        id: u64,
        kind: ReactionKind,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.review_target(repo).map(Target::key) else {
            return;
        };
        let r = &mut self.github_review;
        let Some(c) = r
            .comments
            .get_mut(&key)
            .and_then(|list| list.iter_mut().find(|c| c.id == id))
        else {
            return;
        };
        if let Some(next) = logic::with_reaction(c, kind, on) {
            *c = next;
            self.comments_changed(cx);
        }
    }

    /// Shows the thread that starts with comment `root` resolved, or open
    /// again.
    pub fn resolved_on_github(&mut self, repo: &str, root: u64, on: bool, cx: &mut Context<Self>) {
        let Some(key) = self.review_target(repo).map(Target::key) else {
            return;
        };
        let r = &mut self.github_review;
        let Some(c) = r
            .comments
            .get_mut(&key)
            .and_then(|list| list.iter_mut().find(|c| c.id == root))
        else {
            return;
        };
        if c.resolved != on {
            c.resolved = on;
            self.comments_changed(cx);
        }
    }
}

/// Asks GitHub again now and then: the comments, and whether new commits
/// came, as often as live mode checks; the reviews every
/// two minutes, unless the review dialog shows. The task stops with the
/// tab, or when the pull requests change.
fn ticks(cx: &mut Context<Model>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        let mut n: u64 = 0;
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(PR_REFRESH_SECS))
                .await;
            n += 1;
            let alive = this.update(cx, |m, cx| {
                m.load_github_comments(cx);
                m.refresh_pull_requests(cx);
                let every = logic::REVIEWS_REFRESH_SECS / PR_REFRESH_SECS;
                if n.is_multiple_of(every.max(1)) && m.dialog != Some(Dialog::Review) {
                    m.load_reviews(cx);
                }
            });
            if alive.is_err() {
                return;
            }
        }
    })
}

/// The review dialog, in its frame: one arm in `Tab::dialog`.
pub fn dialog_of(
    model: &Entity<Model>,
    pal: Palette,
    close: crate::widgets::OnClick,
    cx: &App,
) -> Option<AnyElement> {
    let d = model.read(cx).github_review.dialog.clone()?;
    let title = d.read(cx).title();
    Some(crate::widgets::dialog(title, 560.0, pal, close, d).into_any_element())
}

/// A repo's name in a pill, with its color's dot, as `.review-repo` on a
/// canvas of several repos.
fn repo_label(t: &Target, pal: Palette, small: bool) -> Div {
    let color = t.color.map(|c| pal.repos[c % pal.repos.len()]);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .px(px(if small { 6.0 } else { 8.0 }))
        .rounded_full()
        .border_1()
        .border_color(color.unwrap_or(pal.border))
        .text_size(px(if small { 12.0 } else { 13.0 }))
        .text_color(pal.text)
        .children(color.map(|c| div().size(px(8.0)).rounded_full().bg(c)))
        .child(t.name.clone())
}

/// A pull request's review marks, and its state when it isn't open with
/// nothing new, as `PullRequestMarks`.
fn marks(t: &Target, info: &ReviewInfo, pal: Palette) -> Div {
    let key = t.key();
    let viewer = (!info.viewer.is_empty()).then_some(info.viewer.as_str());
    let marks = super::logic::review_marks(&info.reviews, viewer);
    div()
        .flex()
        .flex_none()
        .gap(px(4.0))
        .children(super::lists::review_marks(&key, &marks, pal))
        .children(logic::state_mark(info).map(|(text, note)| {
            let el = div()
                .id(SharedString::from(format!("state:{key}")))
                .flex_none()
                .px(px(6.0))
                .rounded(px(10.0))
                .text_size(px(11.0))
                .bg(pal.surface_2)
                .text_color(pal.muted)
                .child(text);
            match note {
                Some(note) => el
                    .tooltip(move |window, cx| Tooltip::new(note).build(window, cx))
                    .into_any_element(),
                None => el.into_any_element(),
            }
        }))
}

/// The Review button in the top bar. With one pull request on the canvas
/// it opens the review; with several it lists them, to pick one. `None`
/// when none can be reviewed.
pub fn button(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let r = &m.github_review;
    let targets = r.targets.clone();
    let first = targets.first()?;
    let request = first.host.request();
    let several = targets.len() > 1;
    let look = |el: Stateful<Div>| {
        el.flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(3.0))
            .rounded_full()
            .border_1()
            .border_color(pal.border)
            .text_size(px(13.0))
            .text_color(pal.muted)
            .cursor_pointer()
            .hover(|el| el.text_color(pal.text))
    };
    let icon = || {
        svg()
            .path(crate::icons::PULL_REQUEST)
            .size(px(15.0))
            .flex_none()
            .text_color(pal.muted)
    };
    let open = model.clone();
    let button = if several {
        let count = targets.len();
        look(div().id("review"))
            .when(r.picking, |el| {
                el.bg(pal.accent.opacity(0.14)).text_color(pal.text)
            })
            .child(icon())
            .child(
                div()
                    .min_w(px(18.0))
                    .px(px(5.0))
                    .rounded_full()
                    .bg(pal.surface_2)
                    .text_size(px(11.0))
                    .flex()
                    .justify_center()
                    .child(count.to_string()),
            )
            .tooltip(move |window, cx| {
                let hint = crate::shortcuts::hint(cx, "review");
                Tooltip::new(format!("Pick a {request} to review{hint}")).build(window, cx)
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                open.update(cx, |m, cx| m.toggle_review_picker(cx))
            })
    } else {
        let title: SharedString = match first.host {
            HostKind::GitHub => format!(
                "Approve {} {}, ask for changes, or comment",
                first.name,
                first.host.mark(first.number)
            ),
            HostKind::GitLab => format!(
                "Approve {} {}, or comment",
                first.name,
                first.host.mark(first.number)
            ),
        }
        .into();
        look(div().id("review"))
            .when(first.color.is_some(), |el| {
                el.child(repo_label(first, pal, true))
            })
            .child(icon())
            .child(first.host.mark(first.number))
            .children(r.infos.get(&first.key()).map(|i| marks(first, i, pal)))
            .tooltip(move |window, cx| {
                let hint = crate::shortcuts::hint(cx, "review");
                Tooltip::new(format!("{title}{hint}")).build(window, cx)
            })
            .on_click(move |_, window, cx| {
                open.update(cx, |m, cx| m.open_review(0, window, cx));
            })
    };
    let picker = (several && r.picking).then(|| picker(model, &targets, &r.infos, pal));
    Some(
        div()
            .relative()
            .flex_none()
            .child(spot(button, "review"))
            .children(picker)
            .into_any_element(),
    )
}

/// The list to pick a pull request from, under the button. A click
/// anywhere else closes it.
fn picker(
    model: &Entity<Model>,
    targets: &[Target],
    infos: &HashMap<String, ReviewInfo>,
    pal: Palette,
) -> impl IntoElement {
    let close = model.clone();
    let rows = targets.iter().enumerate().map(|(i, t)| {
        let info = infos.get(&t.key());
        let model = model.clone();
        let row = div()
            .id(("review-pick", i))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|el| el.bg(pal.surface_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(repo_label(t, pal, false))
                    .child(
                        div()
                            .flex_none()
                            .text_color(pal.muted)
                            .child(t.host.mark(t.number)),
                    )
                    .children(info.map(|i| marks(t, i, pal))),
            )
            .child(
                div()
                    .text_color(pal.muted)
                    .child(info.map_or_else(|| "…".to_string(), |i| i.title.clone())),
            )
            .on_click(move |_, window, cx| {
                model.update(cx, |m, cx| m.open_review(i, window, cx));
            });
        let menu = match info {
            Some(info) => {
                let url = info.url.clone();
                let head = info.head.clone();
                let checks = info.checks;
                let host = t.host;
                row.context_menu(move |menu, _, _| look::pr_menu(menu, host, &url, &head, checks))
            }
            None => row.context_menu(move |menu, _, _| menu.label("Loading…")),
        };
        spot(menu, format!("review-pick:{i}"))
    });
    deferred(
        anchored().snap_to_window().child(
            div()
                .id("review-picker")
                .mt(px(32.0))
                .min_w(px(280.0))
                .max_w(px(420.0))
                .p_1()
                .rounded(px(8.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.surface)
                .text_color(pal.text)
                .text_size(px(13.0))
                .shadow_lg()
                .on_mouse_down_out(move |_, _, cx| {
                    close.update(cx, |m, cx| m.close_review_picker(cx))
                })
                .child(
                    div()
                        .px(px(10.0))
                        .pt(px(6.0))
                        .pb(px(4.0))
                        .text_color(pal.muted)
                        .child(format!(
                            "Which {}?",
                            targets.first().map_or("one", |t| t.host.request())
                        )),
                )
                .children(rows),
        ),
    )
    .with_priority(1)
}

/// Esc closes the list of pull requests first.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>, cx: &App) -> E {
    if !model.read(cx).github_review.picking {
        return el;
    }
    let model = model.clone();
    el.capture_action(move |_: &crate::keys::Close, _, cx| {
        cx.stop_propagation();
        model.update(cx, |m, cx| m.close_review_picker(cx));
    })
}
