//! The range drawer's **Pull requests** tab: the main remote's open pull
//! requests. A click downloads one and shows its changes, from where it
//! split off its base to its last commit. It shows when `gh` is logged
//! in to the repo's host.

use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::super::data::RepoPull;
use super::super::{logic as home_logic, look};
use super::logic;
use crate::api;
use crate::graph::DiffRange;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::spot;

/// Shows a downloaded pull request's range, and closes the drawer.
pub type OnPick = Rc<dyn Fn(DiffRange, &mut Window, &mut App)>;

/// Whether the tab shows for a repo whose remote's page is `web_url`:
/// `gh` is logged in to its host.
pub fn available(web_url: Option<&str>, cx: &App) -> bool {
    let Some(host) = web_url.and_then(home_logic::host_of) else {
        return false;
    };
    crate::github::hub(cx).is_some_and(|h| {
        h.read(cx)
            .status
            .as_ref()
            .is_some_and(|s| s.account_on(host).is_some())
    })
}

pub struct PullsTab {
    server: Server,
    repo: String,
    /// The pull request that shows now, if one does.
    current: Option<u64>,
    /// Who is logged in on the repo's host, to say "you".
    viewer: Option<String>,
    list: Option<Result<Vec<RepoPull>, String>>,
    filter: Entity<InputState>,
    /// The pull request being downloaded.
    opening: Option<u64>,
    open_error: Option<String>,
    on_pick: OnPick,
    /// The row the arrows are on, among those the filter shows.
    lit: Option<usize>,
    scroll: ScrollHandle,
    /// Focus the filter on the next draw.
    wants_focus: bool,
    _filter: Subscription,
}

impl PullsTab {
    pub fn new(
        server: Server,
        repo: String,
        current: Option<u64>,
        viewer: Option<String>,
        on_pick: OnPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter pull requests"));
        let sub = cx.subscribe_in(
            &filter,
            window,
            |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => {
                    this.lit = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.enter(window, cx),
                _ => {}
            },
        );
        let (s, r) = (server.clone(), repo.clone());
        let work = cx.background_spawn(async move { api::github::repo_pull_requests(&s, &r) });
        cx.spawn(async move |this, cx| {
            let list = work.await.map_err(|e| format!("{e:#}"));
            let _ = this.update(cx, |this, cx| {
                this.list = Some(list);
                cx.notify();
            });
        })
        .detach();
        PullsTab {
            server,
            repo,
            current,
            viewer,
            list: None,
            filter,
            opening: None,
            open_error: None,
            on_pick,
            lit: None,
            scroll: ScrollHandle::new(),
            wants_focus: false,
            _filter: sub,
        }
    }

    /// The pull requests the filter shows.
    fn shown(&self, cx: &App) -> Vec<RepoPull> {
        let Some(Ok(list)) = &self.list else {
            return Vec::new();
        };
        let query = self.filter.read(cx).value().to_string();
        logic::filter_pulls(list, &query)
            .into_iter()
            .cloned()
            .collect()
    }

    /// Down and Up move through the rows from the filter.
    fn arrow(&mut self, down: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let n = self.shown(cx).len();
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
        self.scroll.scroll_to_item(at);
        cx.notify();
    }

    /// Enter opens the lit row, or the only one the filter leaves.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Only now does the field show: one focused before, while the
        // list loads, would lose the focus at once.
        if std::mem::take(&mut self.wants_focus) {
            self.filter.update(cx, |f, cx| f.focus(window, cx));
        }
        let shown = self.shown(cx);
        let pick = match self.lit {
            Some(i) => shown.get(i).cloned(),
            None if shown.len() == 1 => shown.first().cloned(),
            None => None,
        };
        if let Some(pr) = pick {
            self.open(pr, window, cx);
        }
    }

    /// The filter takes the focus, so a letter types there. On the first
    /// draw that shows it: a field not drawn loses the focus at once, and
    /// the window gives it back to the tab.
    pub fn focus(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.wants_focus = true;
        cx.notify();
    }

    fn open(&mut self, pr: RepoPull, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.is_some() {
            return;
        }
        self.opening = Some(pr.number);
        self.open_error = None;
        let (server, repo) = (self.server.clone(), self.repo.clone());
        let number = pr.number;
        let work =
            cx.background_spawn(async move { api::github::open_repo_pull(&server, &repo, &pr) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.opening = None;
                match result {
                    Ok(range) => (this.on_pick.clone())(range, window, cx),
                    Err(e) => this.open_error = Some(format!("#{number}: {e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn row(&self, i: usize, pr: &RepoPull, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let mono = cx.theme().mono_font_family.clone();
        let marks = home_logic::review_marks(&pr.reviews, self.viewer.as_deref());
        let key = format!("drawer:{}", pr.number);
        let url = pr.url.clone();
        let menu_url = pr.url.clone();
        let menu_head = pr.head.clone();
        let menu_checks = pr.checks;
        let picked = pr.clone();
        let current = self.current == Some(pr.number);
        let lit = self.lit == Some(i);
        let busy = self.opening.is_some();
        let when = crate::comments::time::parse(&pr.updated_at)
            .map(|t| crate::comments::time::ago(t, crate::comments::time::now()))
            .unwrap_or_default();
        let code = |text: &str| {
            div()
                .flex_none()
                .font_family(mono.clone())
                .text_size(px(12.0))
                .child(text.to_string())
        };
        let number = pr.number;
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(code(&format!("#{}", pr.number)).text_color(pal.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(look::rich(&pr.title, pal, cx)),
            )
            .when(pr.draft, |el| el.child(look::pill("Draft", pal)))
            .children(super::super::lists::review_marks(&key, &marks, pal))
            .children(look::checks_dot(format!("checks:{key}"), pr.checks, pal))
            .when(self.opening == Some(pr.number), |el| {
                el.child(div().flex_none().text_color(pal.muted).child("Fetching…"))
            })
            .child(
                div()
                    .id(("pr-web", i))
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
        let meta = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(pal.muted)
            .child(code(&pr.head))
            .child("→")
            .child(code(&pr.base))
            .child(format!("· {} · {when}", pr.author));
        spot(
            div()
                .id(("drawer-pr", i))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .px_4()
                .py(px(6.0))
                .border_b_1()
                .border_color(pal.border)
                .when(current, |el| {
                    el.bg(pal.accent.opacity(0.14))
                        .border_l(px(3.0))
                        .border_color(pal.accent)
                })
                .cursor(if busy {
                    CursorStyle::OperationNotAllowed
                } else {
                    CursorStyle::PointingHand
                })
                .when(lit, |el| el.bg(pal.surface_2))
                .hover(|el| el.bg(pal.surface_2))
                .child(line)
                .child(meta)
                .tooltip(move |window, cx| {
                    Tooltip::new(format!("Show the changes in #{number}")).build(window, cx)
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| this.open(picked.clone(), window, cx)),
                )
                .context_menu(move |menu, _, _| {
                    look::pr_menu(menu, &menu_url, &menu_head, menu_checks)
                }),
            format!("drawer-pr:{}", pr.number),
        )
        .into_any_element()
    }
}

impl Render for PullsTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);

        let note = |text: String| div().px_4().py_2().text_color(pal.muted).child(text);
        let list = match &self.list {
            None => return div().child(note("Loading pull requests…".into())),
            Some(Err(e)) => {
                return div()
                    .px_4()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(e.clone())
                    .child(look::hint(
                        "Pull requests come from the GitHub CLI. Install gh and run gh auth login.",
                        pal,
                    ));
            }
            Some(Ok(list)) => list.clone(),
        };
        if list.is_empty() {
            return div().child(note("No open pull requests.".into()));
        }
        // Only now does the field show: one focused before, while the
        // list loads, would lose the focus at once.
        if std::mem::take(&mut self.wants_focus) {
            self.filter.update(cx, |f, cx| f.focus(window, cx));
        }
        let shown = self.shown(cx);
        let rows: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(i, pr)| self.row(i, pr, pal, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .size_full()
            // The arrows move through the rows, not the cursor in the
            // filter; Enter opens the lit one.
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.arrow(true, cx)))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.arrow(false, cx)))
            .child(
                div()
                    .flex_none()
                    .px_4()
                    .pb_2()
                    .child(look::field(pal).child(Input::new(&self.filter).appearance(false))),
            )
            .children(
                self.open_error
                    .clone()
                    .map(|e| div().px_4().pb_2().child(look::error(e, pal))),
            )
            .when(shown.is_empty(), |el| {
                el.child(note("No pull request matches.".into()))
            })
            .child(
                div()
                    .id("drawer-pulls")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .border_t_1()
                    .border_color(pal.border)
                    .children(rows),
            )
    }
}
