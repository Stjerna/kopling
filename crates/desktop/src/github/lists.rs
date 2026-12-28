//! Your pull requests and repos on GitHub, and merge requests and
//! projects on GitLab, with a filter. On the first page and in the
//! **Open a repo** dialog, left of the repo picker. The two hosts' lists
//! load apart and show together, newest first.
//!
//! A click on a pull request downloads it and opens its repo on it; a
//! repo opens as from the picker. One with no copy here asks to clone it
//! first. Type in the field to filter both lists.
//!
//! Ctrl+click (Cmd+click on a Mac) and Shift+click pick several pull
//! requests, as in the repo picker. **Open in new tabs** then opens each
//! in a tab of its own, one after another. **Open together** puts them on
//! one canvas. A repo shows one range at a time, so a second one from the
//! same repo opens from a worktree of its own.
//!
//! Pull requests waiting for your review and ones you opened are two
//! cards. **Filters** on the review card narrow what GitHub is asked
//! for review requests: only ones asked of you, no drafts, by author.
//! **Clear all** turns them off. The server keeps them, and its
//! notifications use them too.
//!
//! - [`filters`]: the filter panel and its buttons.
//! - [`items`]: drawing the rows.
//! - [`opening`]: picking and opening pull requests.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::{Author, MyPullRequests, PullRequest, PullRequestFilters, Repo};
use super::logic::{self, MarkKind};
use super::{Hub, OnCloned, look, open};
use crate::api;
use crate::comments::time;
use crate::graph::DiffRange;
use crate::home::rows::Picks;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::{keep_wheel, spot};

mod filters;
mod items;
mod opening;

use items::{card, card_with, chip, note, note_plain};

/// A repo row is this tall, so the list draws only the rows that show.
const ROW: f32 = 54.0;
/// The repo list grows to this tall, then scrolls, as `.home-repos`.
const LIST_MAX: f32 = 480.0;
/// Each group of pull requests grows to this tall, then scrolls.
const PULLS_MAX: f32 = 420.0;
/// Lists older than this load again when the picker opens.
const STALE: Duration = Duration::from_secs(60);

/// A list from the server: loading, there, or why not.
enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

pub struct Lists {
    server: Server,
    hub: WeakEntity<Hub>,
    query: Entity<InputState>,
    prs: Load<MyPullRequests>,
    /// Counts each load of the pull requests, so an older answer that
    /// comes in late is dropped.
    prs_asked: u64,
    /// The pull requests are loading again; the old ones still show.
    prs_busy: bool,
    /// Why loading them again failed. The old ones still show.
    prs_error: Option<String>,
    repos: Load<Vec<Repo>>,
    /// What narrows the review requests, once the server said.
    filters: Option<PullRequestFilters>,
    filters_open: bool,
    /// Why the filters couldn't load or save.
    filter_error: Option<String>,
    /// Everyone with pull requests waiting for review, from the last
    /// load, for the Authors menu. Kept while the list loads again.
    authors: Vec<Author>,
    authors_open: bool,
    /// The logins the lists were loaded for, to load again when they
    /// change.
    loaded_for: Option<Vec<String>>,
    loaded_at: Option<Instant>,
    /// The pull request being downloaded, like `me/app#7`.
    opening: Option<String>,
    /// Why one couldn't open.
    open_error: Option<String>,
    /// The pull requests picked to open together, by [`key`].
    picks: Picks,
    /// Picked pull requests still to open.
    queue: VecDeque<PullRequest>,
    /// The queue opens on one canvas, not each in a tab of its own.
    together: bool,
    /// The queued pull requests, by [`key`], that open from a worktree of
    /// their own: on one canvas, the ones after the first of their repo.
    in_worktree: Vec<String>,
    /// What the queue has downloaded so far, to open together when it
    /// is done.
    fetched: Vec<(String, DiffRange)>,
    repo_list: UniformListScrollHandle,
    /// One for each group: waiting for review, then opened by you.
    pull_lists: [ScrollHandle; 2],
    /// The row the arrows are on: the pull requests the filter shows,
    /// then the repos.
    lit: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

/// A row the arrows can light.
enum Row {
    Pull(PullRequest),
    Repo(Repo),
}

impl Lists {
    pub fn new(
        server: Server,
        hub: WeakEntity<Hub>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find a pull request or repo"));
        let mut subscriptions = vec![cx.subscribe_in(
            &query,
            window,
            |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    this.lit = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.enter(window, cx),
                _ => {}
            },
        )];
        if let Some(hub) = hub.upgrade() {
            subscriptions.push(cx.observe(&hub, |this, _, cx| this.hub_changed(cx)));
        }
        if let Some(gitlab) = crate::gitlab::hub(cx) {
            subscriptions.push(cx.observe(&gitlab, |this, _, cx| this.hub_changed(cx)));
        }
        Lists {
            server,
            hub,
            query,
            prs: Load::Loading,
            prs_asked: 0,
            prs_busy: false,
            prs_error: None,
            repos: Load::Loading,
            filters: None,
            filters_open: false,
            filter_error: None,
            authors: Vec::new(),
            authors_open: false,
            loaded_for: None,
            loaded_at: None,
            opening: None,
            open_error: None,
            picks: Picks::default(),
            queue: VecDeque::new(),
            together: false,
            in_worktree: Vec::new(),
            fetched: Vec::new(),
            repo_list: UniformListScrollHandle::new(),
            pull_lists: [ScrollHandle::new(), ScrollHandle::new()],
            lit: None,
            _subscriptions: subscriptions,
        }
    }

    /// The pull requests that show, in order, then the repos.
    fn rows(&self, cx: &App) -> (Vec<Row>, usize) {
        let query = self.query_text(cx);
        let mut rows = Vec::new();
        if let Load::Ready(data) = &self.prs {
            for list in [&data.review_requested, &data.authored] {
                let shown = logic::filter_pull_requests(list, &query);
                rows.extend(shown.into_iter().map(|p| Row::Pull(p.clone())));
            }
        }
        let pulls = rows.len();
        if let Load::Ready(all) = &self.repos {
            let shown = logic::filter_repos(all, &query);
            rows.extend(shown.into_iter().map(|r| Row::Repo(r.clone())));
        }
        (rows, pulls)
    }

    /// Down and Up move through the rows from the filter, as Tab does.
    fn arrow(&mut self, down: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let (rows, pulls) = self.rows(cx);
        let n = rows.len();
        if n == 0 {
            return;
        }
        let at = match (self.lit, down) {
            (None, true) => 0,
            (None, false) => n - 1,
            (Some(i), true) => (i + 1).min(n - 1),
            (Some(i), false) => i.saturating_sub(1),
        };
        self.lit = Some(at);
        if at >= pulls {
            self.repo_list
                .scroll_to_item(at - pulls, ScrollStrategy::Nearest);
        } else if let Some((group, child)) = self.pull_child(at, cx) {
            self.pull_lists[group].scroll_to_item(child);
        }
        cx.notify();
    }

    /// Which group the `at`th pull request is in, and where it sits
    /// among that group's rows.
    fn pull_child(&self, at: usize, cx: &App) -> Option<(usize, usize)> {
        let Load::Ready(data) = &self.prs else {
            return None;
        };
        let query = self.query_text(cx);
        let mut row = 0;
        for (group, list) in [&data.review_requested, &data.authored]
            .into_iter()
            .enumerate()
        {
            let shown = logic::filter_pull_requests(list, &query).len();
            if at < row + shown {
                return Some((group, at - row));
            }
            row += shown;
        }
        None
    }

    /// Enter opens the lit row.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.lit else {
            return;
        };
        match self.rows(cx).0.into_iter().nth(at) {
            Some(Row::Pull(pr)) => self.open_pr(&pr, window, cx),
            Some(Row::Repo(repo)) => self.open_repo(&repo, window, cx),
            None => {}
        }
    }

    /// Who is logged in changed: load for the new logins.
    fn hub_changed(&mut self, cx: &mut Context<Self>) {
        let logins = self.logins(cx);
        if !logins.is_empty() && self.loaded_for.as_ref() != Some(&logins) {
            self.load(cx);
        }
        cx.notify();
    }

    /// Who is logged in where, on both hosts: the lists load again when
    /// it changes.
    fn logins(&self, cx: &App) -> Vec<String> {
        let mut all: Vec<String> = self
            .hub
            .upgrade()
            .iter()
            .flat_map(|hub| {
                hub.read(cx)
                    .status
                    .iter()
                    .flat_map(|s| &s.accounts)
                    .map(|a| format!("{}@{}", a.login, a.host))
                    .collect::<Vec<_>>()
            })
            .collect();
        all.extend(
            gitlab_accounts(cx)
                .into_iter()
                .map(|a| format!("gitlab:{a}")),
        );
        all
    }

    /// Which hosts to ask: GitHub, GitLab, each when logged in.
    fn hosts(&self, cx: &App) -> (bool, bool) {
        let github = self.hub.upgrade().is_some_and(|h| h.read(cx).connected());
        (github, !gitlab_accounts(cx).is_empty())
    }

    /// Asks GitHub again, through the server, when the lists are a
    /// minute old.
    pub fn load_if_old(&mut self, cx: &mut Context<Self>) {
        if self.loaded_at.is_some_and(|at| at.elapsed() > STALE) {
            self.load(cx);
        }
    }

    /// Loads both lists. What shows stays until the new ones are in.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let logins = self.logins(cx);
        if logins.is_empty() {
            return;
        }
        self.loaded_for = Some(logins);
        self.loaded_at = Some(Instant::now());
        self.load_pulls(cx);
        let (github, gitlab) = self.hosts(cx);
        let server = self.server.clone();
        let filters = cx.background_spawn(async move { api::github::filters(&server) });
        cx.spawn(async move |this, cx| {
            let filters = filters.await;
            let _ = this.update(cx, |this, cx| {
                match filters {
                    Ok(f) => this.filters = Some(f),
                    Err(e) => this.filter_error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        let server = self.server.clone();
        let repos = cx.background_spawn(async move {
            both(
                github.then(|| api::github::repos(&server)),
                gitlab.then(|| api::gitlab::repos(&server)),
                |mut a, b| {
                    a.extend(b);
                    a
                },
            )
        });
        cx.spawn(async move |this, cx| {
            let repos = repos.await;
            let _ = this.update(cx, |this, cx| {
                this.repos = match repos {
                    Ok(r) => Load::Ready(r),
                    Err(e) => Load::Failed(format!("{e:#}")),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Loads the pull requests. What shows stays until they are in, and
    /// stays if they fail.
    fn load_pulls(&mut self, cx: &mut Context<Self>) {
        self.prs_asked += 1;
        self.prs_busy = true;
        cx.notify();
        let asked = self.prs_asked;
        let server = self.server.clone();
        let (github, gitlab) = self.hosts(cx);
        let prs = cx.background_spawn(async move {
            both(
                github.then(|| api::github::pull_requests(&server)),
                gitlab.then(|| api::gitlab::pull_requests(&server)),
                logic::merge_pull_requests,
            )
        });
        cx.spawn(async move |this, cx| {
            let prs = prs.await;
            let _ = this.update(cx, |this, cx| {
                if asked != this.prs_asked {
                    return;
                }
                this.prs_busy = false;
                match prs {
                    Ok(p) => {
                        this.authors = p.authors.clone();
                        this.prs = Load::Ready(p);
                        this.prs_error = None;
                    }
                    Err(e) if matches!(this.prs, Load::Ready(_)) => {
                        this.prs_error = Some(format!("{e:#}"));
                    }
                    Err(e) => this.prs = Load::Failed(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_repo(&mut self, repo: &Repo, window: &mut Window, cx: &mut Context<Self>) {
        let then: OnCloned = std::rc::Rc::new(open::repo);
        self.with_copy(
            repo.kind,
            &repo.host,
            &repo.repo,
            repo.local.as_deref(),
            then,
            window,
            cx,
        );
    }

    /// What shows until both lists are in: the field and the three cards,
    /// in the shape they will have.
    fn skeleton(&self, pal: Palette) -> Div {
        let row = |name: String| {
            crate::widgets::skeleton(&name, &[0.72, 0.4], pal)
                .px_4()
                .py(px(9.0))
        };
        let card = |k: usize, rows: usize| {
            items::card_box(pal)
                .child(
                    crate::widgets::skeleton(&format!("lists-title{k}"), &[0.3], pal)
                        .px_4()
                        .pt_4()
                        .pb_2(),
                )
                .children((0..rows).map(|i| row(format!("lists-row{k}-{i}"))))
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .h(px(34.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(pal.border)
                    .bg(pal.bg),
            )
            .child(card(0, 2))
            .child(card(1, 2))
            .child(card(2, 5))
    }

    fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }
}

impl Render for Lists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let Some(hub) = self.hub.upgrade() else {
            return div();
        };
        let (status, connected) = {
            let h = hub.read(cx);
            (h.status.clone(), h.connected())
        };
        // Logged in to GitLab: the lists show, GitHub or not.
        let gitlab = !gitlab_accounts(cx).is_empty();
        let root = div()
            // The arrows move through the rows, not the cursor in the
            // filter; Enter opens the lit one.
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.arrow(true, cx)))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.arrow(false, cx)))
            .flex()
            .flex_col()
            .gap_4()
            .min_w_0()
            .text_size(px(14.0))
            .text_color(pal.text);
        let Some(status) = status.or_else(|| gitlab.then(Default::default)) else {
            return root.child(self.skeleton(pal));
        };
        if !status.installed && !gitlab {
            return root.child(
                card("GitHub", pal).child(
                    div()
                        .mx_4()
                        .my(px(6.0))
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            "To see your pull requests and repos here, install the GitHub CLI, gh.",
                        )
                        .child(spot(
                            div()
                                .id("home-get-gh")
                                .text_color(pal.accent)
                                .cursor_pointer()
                                .hover(|el| el.underline())
                                .child("Get the GitHub CLI ↗")
                                .on_click(|_, _, cx| cx.open_url("https://cli.github.com")),
                            "home-get-gh",
                        )),
                ),
            );
        }
        if !connected && !gitlab {
            return root.child(
                card("GitHub", pal)
                    .child(note_plain(
                        "Log in to see your pull requests and repos here.",
                        pal,
                    ))
                    .child(
                        div().mx_4().my(px(6.0)).flex().child(
                            look::button("home-connect", "Connect to GitHub…", true, true, pal)
                                .on_click(|_, window, cx| super::connect(window, cx)),
                        ),
                    ),
            );
        }
        // Both lists show together, once both are in.
        if matches!(self.prs, Load::Loading) || matches!(self.repos, Load::Loading) {
            return root.child(self.skeleton(pal));
        }
        let query = self.query_text(cx);
        let waiting = self.pull_group(0, &query, pal, cx);
        let mine = self.pull_group(1, &query, pal, cx);
        let repos = self.repos(&query, pal, cx);
        root.child(spot(
            div()
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.bg)
                .px_1()
                .child(Input::new(&self.query).appearance(false)),
            "github-filter",
        ))
        .children(self.open_error.clone().map(|e| look::error(e, pal)))
        .children(self.picked_bar(pal, cx))
        .child(
            card_with(
                "Waiting for your review",
                self.group_count(0),
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        // In the title's row, so the list stays in place.
                        .children(self.prs_error.clone().map(|e| {
                            div()
                                .id("pr-refresh-error")
                                .text_size(px(13.0))
                                .text_color(pal.removed)
                                .child("Couldn't refresh")
                                .tooltip(move |window, cx| {
                                    Tooltip::new(e.clone()).build(window, cx)
                                })
                        }))
                        .child(self.refresh_button(pal, cx))
                        .child(self.filters_button(pal, cx))
                        .into_any_element(),
                ),
                pal,
            )
            .children(self.filter_panel(pal, cx))
            .child(waiting),
        )
        .child(card_with("Opened by you", self.group_count(1), None, pal).child(mine))
        .child(
            card(
                match (connected, gitlab) {
                    (true, true) => "Your repos",
                    (false, true) => "Projects on GitLab",
                    _ => "Repos on GitHub",
                },
                pal,
            )
            .child(repos),
        )
    }
}

/// What names a pull request in the lists, like `me/app#7`, or a merge
/// request, like `group/app!7`.
fn key(pr: &PullRequest) -> String {
    format!("{}{}", pr.repo, pr.kind.mark(pr.number))
}

/// The servers `glab` is logged in to.
fn gitlab_accounts(cx: &App) -> Vec<String> {
    crate::gitlab::hub(cx)
        .map(|h| h.read(cx).servers().into_iter().map(String::from).collect())
        .unwrap_or_default()
}

/// Both hosts' answers as one: each that was asked, joined by `join`.
/// One failing while the other works shows the other's alone. Fails
/// only when every host asked failed.
fn both<T>(
    github: Option<anyhow::Result<T>>,
    gitlab: Option<anyhow::Result<T>>,
    join: impl Fn(T, T) -> T,
) -> anyhow::Result<T> {
    match (github, gitlab) {
        (Some(Ok(a)), Some(Ok(b))) => Ok(join(a, b)),
        (Some(Ok(a)), _) | (_, Some(Ok(a))) => Ok(a),
        (Some(Err(e)), _) | (_, Some(Err(e))) => Err(e),
        (None, None) => Err(anyhow::anyhow!("not logged in anywhere")),
    }
}

/// Who approved and who asked for changes, as `ReviewMarks`. Hover one
/// to see who.
pub(crate) fn review_marks(key: &str, marks: &[logic::Mark], pal: Palette) -> Vec<Stateful<Div>> {
    marks
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let label: SharedString = m.label.clone().into();
            let el = div()
                .id(SharedString::from(format!("mark:{key}:{i}")))
                .flex_none()
                .px(px(6.0))
                .rounded(px(10.0))
                .text_size(px(11.0))
                .child(m.text.clone())
                .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx));
            match m.kind {
                MarkKind::Approved => el.bg(pal.added_bg).text_color(pal.added),
                MarkKind::Changes => el.bg(pal.removed_bg).text_color(pal.removed),
                MarkKind::Outdated => el
                    .border_1()
                    .border_dashed()
                    .border_color(pal.border)
                    .text_color(pal.muted),
            }
        })
        .collect()
}
