//! What a comment does once written: sending it to the agent or the code host,
//! replies, reactions, resolving and deleting.

use super::*;

impl DiffPanel {
    /// Sends what is written: the new comment to the tab's agent, or to
    /// the code host when there's none to go to, and the answer to its
    /// thread's place. Ctrl+Enter.
    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = match self.comments.host {
            Some(host) if !self.comments.agents.on => Place::Host(host),
            _ => Place::Kopling,
        };
        self.send_to(place, window, cx);
    }

    /// Sends what is written, a new comment to `place`.
    pub(super) fn send_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.comments.ui.writing else {
            return;
        };
        let place = match writing {
            Writing::New(_) => place,
            Writing::Reply(root) => self.place_of(root),
            Writing::Edit(_) => Place::Kopling,
        };
        let number = self
            .model
            .read(cx)
            .review_target(&self.repo)
            .map(|t| (t.host, t.number));
        let Some(form) = &self.comments.form else {
            return;
        };
        let body = form.input.read(cx).value().to_string();
        if body.trim().is_empty() || form.sending {
            return;
        }
        // Kopling's comments go to the tab's agent: choose one first, and
        // wait while it answers the last.
        // An answer goes where its thread does: see `reply_to`.
        let thread = match writing {
            Writing::Reply(root) => self
                .comments
                .threads
                .iter()
                .find(|t| t.root().id == root)
                .cloned(),
            _ => None,
        };
        let to = if place == Place::Kopling {
            let a = &self.model.read(cx).agents;
            let (held, to) = match &thread {
                Some(t) => (a.reply_held(&self.repo, t), a.reply_to(&self.repo, t)),
                None => (
                    a.held(&self.repo, For::Comments),
                    a.connection(&self.repo, For::Comments).cloned(),
                ),
            };
            if let Some(why) = held {
                if let Some(form) = &mut self.comments.form {
                    form.error = Some(why);
                }
                self.relay_comments(cx);
                return;
            }
            match to {
                Some(c) if c.is_new() => {
                    self.open_then_send(c, window, cx);
                    return;
                }
                Some(c) => Some(c),
                None => {
                    self.choose_agent(true, cx);
                    return;
                }
            }
        } else {
            None
        };
        let Some(form) = &mut self.comments.form else {
            return;
        };
        form.sending = true;
        form.error = None;
        let (server, repo, range) = (self.server.clone(), self.repo.clone(), self.range.clone());
        let path = self.own(self.path().unwrap_or_default()).to_string();
        let work = cx.background_spawn(async move {
            if let Some(to) = to {
                let writ = match writing {
                    Writing::New(at) => Writ::Line {
                        label: range.label(),
                        range,
                        path,
                        line: at.line,
                        side: at.side,
                        body,
                    },
                    Writing::Reply(to) => Writ::Reply { to, body },
                    Writing::Edit(_) => {
                        anyhow::bail!("a comment sent to an agent can't be changed")
                    }
                };
                return api::agents::send(&server, &repo, &to, &writ).map(|_| None);
            }
            match (writing, place, number) {
                (Writing::New(at), Place::Host(_), Some((host, n))) => {
                    api::host::comment_on_line(&server, &repo, host, n, &path, at, &body).map(Some)
                }
                (Writing::Reply(to), Place::Host(_), Some((host, n))) => {
                    api::host::reply_to_comment(&server, &repo, host, n, to, &body).map(Some)
                }
                (_, Place::Host(host), None) => {
                    anyhow::bail!("this {} can't take comments from here now", host.request())
                }
                (Writing::New(at), _, _) => {
                    api::comments::add(&server, &repo, &range, &path, at, &body).map(|_| None)
                }
                (Writing::Reply(to), _, _) => {
                    api::comments::reply(&server, to, &body).map(|_| None)
                }
                (Writing::Edit(id), _, _) => api::comments::edit(&server, id, &body).map(|_| None),
            }
        });
        let model = self.model.clone();
        let repo = self.repo.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(posted) => {
                    if this.comments.ui.writing == Some(writing) {
                        this.stop_writing(window, cx);
                    }
                    model.update(cx, |m, cx| match posted {
                        Some(comment) => m.posted_on_github(&repo, comment, cx),
                        None => m.sent_to_agent(cx),
                    });
                }
                Err(e) => {
                    if let Some(form) = &mut this.comments.form {
                        form.sending = false;
                        form.error = Some(format!("{e:#}"));
                    }
                    this.relay_comments(cx);
                }
            });
        })
        .detach();
        self.relay_comments(cx);
    }

    /// Runs a call on the thread that starts with `root`, and reads the
    /// comments again after. A failure shows under the thread.
    pub(super) fn on_thread(
        &mut self,
        root: u64,
        call: impl FnOnce(&crate::server::Server) -> anyhow::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let ui = &mut self.comments.ui;
        if ui.busy.contains(&root) || ui.asking.contains_key(&root) {
            return;
        }
        ui.errors.remove(&root);
        ui.busy.insert(root);
        let server = self.server.clone();
        let work = cx.background_spawn(async move { call(&server) });
        let model = self.model.clone();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let ui = &mut this.comments.ui;
                ui.busy.remove(&root);
                if let Err(e) = result {
                    ui.errors.insert(root, format!("{e:#}"));
                }
                model.update(cx, |m, cx| m.refresh_comments(cx));
                this.relay_comments(cx);
            });
        })
        .detach();
        self.relay_comments(cx);
    }

    /// Adds the user's `kind` reaction to comment `id` on the code host,
    /// or takes it back. A failure shows under the thread.
    pub(super) fn react(
        &mut self,
        root: u64,
        id: u64,
        kind: ReactionKind,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let ui = &mut self.comments.ui;
        ui.reacting = None;
        if !ui.busy.insert(root) {
            return;
        }
        ui.errors.remove(&root);
        let number = self
            .model
            .read(cx)
            .review_target(&self.repo)
            .map_or(0, |t| t.number);
        let (server, repo) = (self.server.clone(), self.repo.clone());
        let r = repo.clone();
        let work =
            cx.background_spawn(async move { api::host::react(&server, &r, number, id, kind, on) });
        let model = self.model.clone();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.comments.ui.busy.remove(&root);
                match result {
                    Ok(()) => {
                        model.update(cx, |m, cx| m.reacted_on_github(&repo, id, kind, on, cx))
                    }
                    Err(e) => {
                        this.comments.ui.errors.insert(root, format!("{e:#}"));
                    }
                }
                this.relay_comments(cx);
            });
        })
        .detach();
        self.relay_comments(cx);
    }

    /// Shows the emoji to pick from under comment `id`, or hides them.
    pub(super) fn toggle_reacting(&mut self, id: u64, cx: &mut Context<Self>) {
        let ui = &mut self.comments.ui;
        ui.reacting = if ui.reacting == Some(id) {
            None
        } else {
            Some(id)
        };
        self.relay_comments(cx);
    }

    /// Shows the thread that starts with `root` resolved, or open again:
    /// kopling's through the server, a code host's on its change request. A
    /// failure shows under the thread.
    pub(super) fn resolve(&mut self, root: u64, resolved: bool, cx: &mut Context<Self>) {
        self.comments.ui.shown.remove(&root);
        if self.place_of(root) == Place::Kopling {
            self.on_thread(root, move |s| api::comments::resolve(s, root, resolved), cx);
            return;
        }
        // A code host: the change request the repo shows, as `send_to`.
        let Some(number) = self
            .model
            .read(cx)
            .review_target(&self.repo)
            .map(|t| t.number)
        else {
            let words = match self.place_of(root) {
                Place::Host(host) => host.request(),
                Place::Kopling => "change request",
            };
            self.comments.ui.errors.insert(
                root,
                format!("this {words} can't take changes from here now"),
            );
            self.relay_comments(cx);
            return;
        };
        let ui = &mut self.comments.ui;
        if !ui.busy.insert(root) {
            return;
        }
        ui.errors.remove(&root);
        let (server, repo) = (self.server.clone(), self.repo.clone());
        let r = repo.clone();
        let work = cx.background_spawn(async move {
            api::host::resolve_thread(&server, &r, number, root, resolved)
        });
        let model = self.model.clone();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.comments.ui.busy.remove(&root);
                match result {
                    Ok(()) => {
                        model.update(cx, |m, cx| m.resolved_on_github(&repo, root, resolved, cx))
                    }
                    Err(e) => {
                        this.comments.ui.errors.insert(root, format!("{e:#}"));
                    }
                }
                this.relay_comments(cx);
            });
        })
        .detach();
        self.relay_comments(cx);
    }

    pub(super) fn delete(&mut self, root: u64, id: u64, cx: &mut Context<Self>) {
        self.comments.ui.deleting = None;
        self.on_thread(root, move |s| api::comments::delete(s, id), cx);
    }

    /// Opens the new session `pending` stands for, then sends what's
    /// written to it. It may ask something first, like whether to trust
    /// the folder: then the comment waits, and says so.
    pub(super) fn open_then_send(
        &mut self,
        pending: crate::agents::data::Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = &mut self.comments.form {
            form.sending = true;
            form.error = None;
        }
        self.relay_comments(cx);
        let panel = cx.entity().downgrade();
        let repo = self.repo.clone();
        self.model.update(cx, |m, cx| {
            m.open_pending(
                repo,
                pending,
                move |opened, window, cx| {
                    let _ = panel.update(cx, |p, cx| {
                        if let Some(form) = &mut p.comments.form {
                            form.sending = false;
                            if let Err(e) = &opened {
                                form.error = Some(e.clone());
                            }
                        }
                        p.relay_comments(cx);
                        if opened.is_ok() {
                            p.send(window, cx);
                        }
                    });
                },
                window,
                cx,
            )
        });
    }

    /// Opens the picker for where what's being written goes: an answer's
    /// thread, else the tab's comments. With `then`, it goes once one is
    /// chosen.
    pub(super) fn choose_agent(&mut self, then: bool, cx: &mut Context<Self>) {
        let panel = cx.entity().downgrade();
        let then: Option<crate::agents::Then> = then.then(|| {
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = panel.update(cx, |p, cx| p.send(window, cx));
            }) as crate::agents::Then
        });
        let repo = self.repo.clone();
        let thread = match self.comments.ui.writing {
            Some(Writing::Reply(root)) => self
                .comments
                .threads
                .iter()
                .find(|t| t.root().id == root)
                .cloned(),
            _ => None,
        };
        self.model.update(cx, |m, cx| match thread {
            Some(t) => {
                let current = m.agents.reply_to(&repo, &t);
                m.open_picker_at(repo, For::Thread(t.root().id), current, then, cx)
            }
            None => m.open_picker(repo, For::Comments, then, cx),
        });
    }

    /// Stops waiting for the agent's answer in the thread `root`.
    pub(super) fn stop_waiting(&mut self, root: u64, cx: &mut Context<Self>) {
        let Some((_, d)) = self.comments.agents.sends.iter().find(|(r, _)| *r == root) else {
            return;
        };
        let id = d.id;
        self.model.update(cx, |m, cx| m.stop_waiting(id, cx));
    }
}
