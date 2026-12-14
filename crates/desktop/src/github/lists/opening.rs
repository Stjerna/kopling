//! Picking and opening pull requests: one at a time or several, with
//! a download or a clone first when there's no copy here.

use super::*;

impl Lists {
    /// Runs `then` with the repo's folder, cloning it first if needed.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn with_copy(
        &mut self,
        kind: crate::hosts::HostKind,
        host: &str,
        repo: &str,
        local: Option<&str>,
        then: OnCloned,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(local) = local {
            // After this update: `then` may update the lists.
            let local = local.to_string();
            window.defer(cx, move |window, cx| then(local, window, cx));
            return;
        }
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        // A clone changes what the lists say: they load again after it.
        let me = cx.entity().downgrade();
        let then: OnCloned = std::rc::Rc::new(move |path, window, cx| {
            let _ = me.update(cx, |l, cx| l.load(cx));
            then(path, window, cx);
        });
        let (host, repo) = (host.to_string(), repo.to_string());
        hub.update(cx, |h, cx| h.show_clone(kind, host, repo, then, window, cx));
    }

    /// Opens one pull request, in place of the tab in front.
    pub(super) fn open_pr(
        &mut self,
        pr: &PullRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opening.is_some() {
            return;
        }
        self.queue.clear();
        self.fetched.clear();
        self.picks = Picks::default();
        self.start_pr(pr, false, window, cx);
    }

    /// Gets a copy of `pr`'s repo, then downloads it. `new_tab` opens it
    /// in a tab of its own, then the next in the queue.
    pub(super) fn start_pr(
        &mut self,
        pr: &PullRequest,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let me = cx.entity().downgrade();
        let (key, number) = (key(pr), pr.number);
        let (host, repo) = (pr.host.clone(), pr.repo.clone());
        let then: OnCloned = std::rc::Rc::new(move |local, window, cx| {
            let key = key.clone();
            let _ = me.update(cx, |this, cx| {
                // Others of the same repo use this copy, not a clone of
                // their own.
                for q in this.queue.iter_mut() {
                    if q.local.is_none() && q.host == host && q.repo == repo {
                        q.local = Some(local.clone());
                    }
                }
                this.download(key, local, number, new_tab, window, cx)
            });
        });
        self.with_copy(
            pr.kind,
            &pr.host,
            &pr.repo,
            pr.local.as_deref(),
            then,
            window,
            cx,
        );
    }

    /// The picked pull requests, in the order they were picked.
    pub(super) fn picked_prs(&self) -> Vec<PullRequest> {
        let Load::Ready(data) = &self.prs else {
            return Vec::new();
        };
        let all: Vec<&PullRequest> = data.review_requested.iter().chain(&data.authored).collect();
        self.picks
            .picked
            .iter()
            // One waiting for review that you opened too shows twice.
            .filter_map(|k| all.iter().find(|p| key(p) == *k).map(|p| (*p).clone()))
            .collect()
    }

    /// Opens the picked pull requests in the order they were picked:
    /// each in a tab of its own, or `together` on one canvas.
    pub(super) fn open_picked(
        &mut self,
        together: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opening.is_some() {
            return;
        }
        let picked = self.picked_prs();
        self.in_worktree = match together {
            true => picked
                .iter()
                .zip(logic::later_of_repo(&picked))
                .filter(|(_, later)| *later)
                .map(|(pr, _)| key(pr))
                .collect(),
            false => Vec::new(),
        };
        self.queue = picked.into();
        self.together = together;
        self.fetched.clear();
        self.picks = Picks::default();
        self.open_error = None;
        self.open_next(window, cx);
    }

    /// Opens the next picked pull request in the queue. Once the queue
    /// is done, the ones for one canvas open there.
    pub(super) fn open_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.queue.pop_front() {
            Some(pr) => self.start_pr(&pr, true, window, cx),
            None if !self.fetched.is_empty() => {
                crate::github::open_in_new_tab(std::mem::take(&mut self.fetched), window, cx)
            }
            None => {}
        }
        cx.notify();
    }

    /// Downloads the pull request, then hands it to [`open::pull_request`],
    /// or, for `new_tab`, opens it in a tab of its own and goes on to the
    /// next in the queue.
    pub(super) fn download(
        &mut self,
        key: String,
        local: String,
        number: u64,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.opening = Some(key.clone());
        if !new_tab {
            self.open_error = None;
        }
        cx.notify();
        let work = if new_tab && self.in_worktree.contains(&key) {
            open::download_worktree(&self.server, &local, number, cx)
        } else {
            let work = open::download(&self.server, &local, number, cx);
            let local = local.clone();
            cx.background_spawn(async move { work.await.map(|range| (local, range)) })
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.opening = None;
                match result {
                    Ok(got) if new_tab && this.together => this.fetched.push(got),
                    Ok(got) if new_tab => crate::github::open_in_new_tab(vec![got], window, cx),
                    Ok((path, range)) => open::pull_request(path, range, window, cx),
                    Err(e) => this.open_error = Some(format!("{key}: {e:#}")),
                }
                if new_tab {
                    this.open_next(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A click on a pull request with Ctrl (or Cmd) or Shift: picks it,
    /// drops it, or picks the run from the last click.
    pub(super) fn pick_pr(&mut self, pr: &PullRequest, e: &ClickEvent, cx: &mut Context<Self>) {
        let keys = e.modifiers();
        let shown: Vec<String> = self
            .rows(cx)
            .0
            .iter()
            .filter_map(|r| match r {
                Row::Pull(p) => Some(key(p)),
                Row::Repo(_) => None,
            })
            .collect();
        self.picks.click(&key(pr), true, keys.shift, &shown);
        cx.notify();
    }

    /// The bar over the pull requests while some are picked: how many,
    /// Clear, and Open in new tabs.
    pub(super) fn picked_bar(&self, pal: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = self.picks.picked.len();
        if n == 0 {
            return None;
        }
        let busy = self.opening.is_some();
        let said = match n {
            1 => "1 pull request picked".to_string(),
            n => format!("{n} pull requests picked"),
        };
        let open_label = match n {
            1 => "Open in new tab",
            _ => "Open in new tabs",
        };
        // A repo shows one range at a time: a second one from the same
        // repo opens from a worktree of its own.
        let shares = logic::later_of_repo(&self.picked_prs()).contains(&true);
        let tip = match shares {
            true => "On one canvas. A second one from the same repo opens in a worktree.",
            false => "On one canvas",
        };
        let together = (n > 1).then(|| {
            look::button("prs-picked-together", "Open together", false, !busy, pal)
                .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                .on_click(cx.listener(|this, _, window, cx| this.open_picked(true, window, cx)))
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(8.0))
                .border_1()
                .border_color(pal.accent)
                .bg(pal.accent.opacity(0.08))
                .child(div().flex_1().min_w_0().truncate().child(said))
                .child(
                    look::small_button("prs-picked-clear", "Clear", pal).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.picks = Picks::default();
                            cx.notify();
                        },
                    )),
                )
                .children(together)
                .child(
                    look::button("prs-picked-open", open_label, true, !busy, pal).on_click(
                        cx.listener(|this, _, window, cx| this.open_picked(false, window, cx)),
                    ),
                )
                .into_any_element(),
        )
    }
}
