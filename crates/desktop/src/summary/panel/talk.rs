//! Comments on the whole change, sent to the summary's agent, and its
//! answers.

use super::*;

impl SummaryPanel {
    /// The repo's comments on the whole change, and the box to write one.
    /// A comment answers the open thread, or starts one when there's
    /// none: Resolve ends a thread, and the next comment starts anew.
    pub(super) fn talk(
        &mut self,
        repo: &str,
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        use crate::agents::For;
        use crate::agents::data::{Status, open_send};
        use gpui_kit::component::Sizable as _;
        use gpui_kit::component::input::{Textarea, TextareaState};

        if !self.talk.contains_key(repo) {
            let input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 10)
                    .placeholder("Comment on the whole change")
            });
            self.talk.insert(
                repo.to_string(),
                Talk {
                    input,
                    sending: false,
                    error: None,
                },
            );
        }
        let m = self.model.read(cx);
        let threads: Vec<crate::comments::data::Thread> = m
            .change_threads(repo)
            .into_iter()
            .filter(|t| !t.resolved())
            .collect();
        let to = m.agents.connection(repo, For::Summary).map(|c| c.label());
        let same = m.agents.summary_same(repo);
        let held = m.agents.held(repo, For::Summary);
        let sends = m.agents.sends(repo).to_vec();
        let t = &self.talk[repo];
        let me = cx.entity().downgrade();
        let mut out = div()
            .mx_4()
            .mt_4()
            .pt_3()
            .border_t_1()
            .border_color(pal.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Comments on the whole change"),
            );
        for thread in &threads {
            let root = thread.root().id;
            for c in &thread.comments {
                let when = time::parse(&c.created_at).map(|at| time::ago(at, time::now()));
                let to = c.sent_to.as_ref().map(|s| {
                    let thread = if s.whole && c.reply_to.is_some() {
                        ", with the thread"
                    } else {
                        ""
                    };
                    format!("to {}{thread}", s.label())
                });
                let sent = c.sent_to.clone().map(|s| {
                    let model = self.model.clone();
                    let id = format!("talk-sent:{}", c.id);
                    spot(
                        div()
                            .id(ElementId::NamedInteger("talk-sent".into(), c.id))
                            .text_color(pal.accent)
                            .cursor_pointer()
                            .hover(|el| el.underline())
                            .child("What was sent")
                            .on_click(move |_, _, cx| {
                                let s = s.clone();
                                model
                                    .update(cx, |m, cx| m.show_agent_sent(s.label(), s.prompt, cx));
                            }),
                        id,
                    )
                });
                out = out.child(
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(pal.border)
                        .bg(pal.surface_2)
                        .when(c.reply_to.is_some() && c.sent_to.is_none(), |el| {
                            el.ml(px(16.0))
                        })
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .text_size(px(12.0))
                                .child(div().font_weight(FontWeight::BOLD).child(c.author.clone()))
                                .children(when.map(|w| div().text_color(pal.muted).child(w)))
                                .children(to.map(|w| div().text_color(pal.muted).child(w)))
                                .children(sent),
                        )
                        .child(div().text_size(px(13.0)).child(c.body.clone())),
                );
            }
            match open_send(&sends, root) {
                Some(d) if d.waiting() => {
                    let words = if d.status == Status::Blocked {
                        format!("{} waits for you in {}.", d.kind.name(), d.host.name())
                    } else {
                        format!("{} is on it…", d.kind.name())
                    };
                    let started = *self
                        .talk_since
                        .borrow_mut()
                        .entry(d.id)
                        .or_insert_with(std::time::Instant::now);
                    window.request_animation_frame();
                    let model = self.model.clone();
                    let comment = d.id;
                    out = out
                        .child(crate::progress::card(
                            ElementId::NamedInteger("talk-progress".into(), root),
                            words,
                            started,
                            pal,
                        ))
                        .child(
                            small_button(format!("talk-stop:{root}"), "Stop waiting", pal)
                                .on_click(move |_, _, cx| {
                                    model.update(cx, |m, cx| m.stop_waiting(comment, cx))
                                }),
                        );
                }
                Some(d) if d.status == Status::NoAnswer => {
                    let why = d.why.clone().unwrap_or_default();
                    out = out.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(pal.removed)
                            .child(format!("No answer: {why}")),
                    );
                }
                _ => {}
            }
            let model = self.model.clone();
            out = out.child(div().flex().child(
                small_button(format!("talk-resolve:{root}"), "Resolve", pal).on_click(
                    move |_, _, cx| {
                        let server = model.read(cx).server.clone();
                        let model = model.clone();
                        cx.spawn(async move |cx| {
                            let done = cx
                                .background_spawn(async move {
                                    crate::api::comments::resolve(&server, root, true)
                                })
                                .await;
                            if done.is_ok() {
                                model.update(cx, |m, cx| m.refresh_comments(cx));
                            }
                        })
                        .detach();
                    },
                ),
            ));
        }
        let choose = {
            let model = self.model.clone();
            let repo = repo.to_string();
            let words = match (&to, same) {
                (Some(to), true) => format!("To {to} (same as comments) ▾"),
                (Some(to), false) => format!("To {to} ▾"),
                (None, _) => "Select agent ▾".to_string(),
            };
            spot(
                div()
                    .id("talk-to")
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .hover(|el| el.text_color(pal.accent))
                    .child(words),
                "talk-to",
            )
            .on_click(move |_, _, cx| {
                let repo = repo.clone();
                model.update(cx, |m, cx| m.open_picker(repo, For::Summary, None, cx))
            })
        };
        let send = {
            let me = me.clone();
            let repo = repo.to_string();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let repo = repo.clone();
                let _ = me.update(cx, |p, cx| p.send_talk(repo, window, cx));
            }
        };
        out.child(
            div()
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.bg)
                .px_1()
                .text_size(px(13.0))
                .child(
                    Textarea::new(&t.input)
                        .appearance(false)
                        .small()
                        .disabled(t.sending),
                ),
        )
        .children(
            t.error
                .clone()
                .map(|e| div().text_size(px(12.0)).text_color(pal.removed).child(e)),
        )
        .children(
            held.clone()
                .map(|h| div().text_size(px(12.0)).text_color(pal.muted).child(h)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(choose)
                .child(div().flex_1())
                .child(
                    small_button(
                        "talk-send",
                        crate::widgets::steady(
                            if t.sending { "Sending…" } else { "Ask agent" },
                            &["Sending…", "Ask agent"],
                        ),
                        pal,
                    )
                    .when(held.is_some() || t.sending, |el| el.opacity(0.5))
                    .when(held.is_none() && !t.sending, |el| el.on_click(send)),
                ),
        )
    }

    /// Sends what's written about the whole change in `repo`: an answer in
    /// its open thread, or a new one.
    pub(super) fn send_talk(&mut self, repo: String, window: &mut Window, cx: &mut Context<Self>) {
        use crate::agents::For;
        use crate::agents::data::Writ;
        let Some(t) = self.talk.get(&repo) else {
            return;
        };
        let body = t.input.read(cx).value().to_string();
        if body.trim().is_empty() || t.sending {
            return;
        }
        let m = self.model.read(cx);
        if m.agents.held(&repo, For::Summary).is_some() {
            return;
        }
        let Some(to) = m.agents.connection(&repo, For::Summary).cloned() else {
            // Choose first; then it goes.
            let me = cx.entity().downgrade();
            let again = repo.clone();
            let then: crate::agents::Then = Rc::new(move |window: &mut Window, cx: &mut App| {
                let again = again.clone();
                let _ = me.update(cx, |p, cx| p.send_talk(again, window, cx));
            });
            self.model.update(cx, |m, cx| {
                m.open_picker(repo, For::Summary, Some(then), cx)
            });
            return;
        };
        if to.is_new() {
            // Open it first; then it goes.
            if let Some(t) = self.talk.get_mut(&repo) {
                t.sending = true;
                t.error = None;
            }
            let me = cx.entity().downgrade();
            let again = repo.clone();
            self.model.update(cx, |m, cx| {
                m.open_pending(
                    repo,
                    to,
                    move |opened, window, cx| {
                        let _ = me.update(cx, |p, cx| {
                            if let Some(t) = p.talk.get_mut(&again) {
                                t.sending = false;
                                t.error = opened.as_ref().err().cloned();
                            }
                            cx.notify();
                            if opened.is_ok() {
                                p.send_talk(again, window, cx);
                            }
                        });
                    },
                    window,
                    cx,
                )
            });
            cx.notify();
            return;
        }
        let open = m
            .change_threads(&repo)
            .into_iter()
            .rfind(|t| !t.resolved())
            .map(|t| t.root().id);
        let range = m
            .repos
            .iter()
            .find(|r| r.path == repo)
            .and_then(|r| r.range.clone())
            .unwrap_or_default();
        let writ = match open {
            Some(to) => Writ::Reply { to, body },
            None => Writ::Change {
                label: range.label(),
                range,
                body,
            },
        };
        let server = m.server.clone();
        if let Some(t) = self.talk.get_mut(&repo) {
            t.sending = true;
            t.error = None;
        }
        let r = repo.clone();
        let work =
            cx.background_spawn(async move { crate::api::agents::send(&server, &r, &to, &writ) });
        let model = self.model.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |p, window, cx| {
                let Some(t) = p.talk.get_mut(&repo) else {
                    return;
                };
                t.sending = false;
                match result {
                    Ok(_) => {
                        t.input.update(cx, |i, cx| i.set_value("", window, cx));
                        model.update(cx, |m, cx| m.sent_to_agent(cx));
                    }
                    Err(e) => t.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
