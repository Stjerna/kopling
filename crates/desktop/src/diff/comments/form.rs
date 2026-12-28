//! The form to write a comment or a reply, and its keys.

use super::*;

/// The form: the field, why sending failed, Cancel and the button that
/// sends. It reports its height, so it gets the rows it needs.
pub(super) fn form(
    input: &Entity<TextareaState>,
    sending: bool,
    error: Option<String>,
    shown: &Shown,
    look: &Look,
) -> Div {
    let pal = look.pal;
    let label = match shown.writing {
        Some(Writing::Reply(_)) => "Reply",
        Some(Writing::Edit(_)) => "Save",
        _ if shown.agents.on => "Ask agent",
        _ => "Comment",
    };
    let measured = shown.measured.clone();
    let cancel = look.panel.clone();
    let suggest = look.panel.clone();
    let send = look.panel.clone();
    let post = look.panel.clone();
    let choose = look.panel.clone();
    // Where it goes: the tab's agent, unless it's an answer on the code host.
    let on_host = match shown.writing {
        Some(Writing::Reply(root)) => shown
            .laid
            .threads
            .iter()
            .any(|t| t.root().id == root && matches!(t.root().place, Place::Host(_))),
        _ => !shown.agents.on,
    };
    let (to, held) = shown.agents.target(shown.writing);
    let held = held.filter(|_| !on_host);
    let to_agent = (shown.agents.on && !on_host).then(|| {
        let words = match &to {
            Some(to) => format!("To {to} ▾"),
            None => "Select agent ▾".to_string(),
        };
        spot(
            div()
                .id("comment-to")
                .flex_none()
                .text_size(px(12.0))
                .text_color(pal.muted)
                .cursor_pointer()
                .hover(|el| el.text_color(pal.accent))
                .child(words),
            "comment-to",
        )
        .on_click(move |_, _, cx| {
            let _ = choose.update(cx, |p, cx| p.choose_agent(false, cx));
        })
    });
    let body = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .child(
            div()
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .bg(pal.bg)
                .px_1()
                .text_size(px(TEXT_SIZE))
                .child(
                    Textarea::new(input)
                        .appearance(false)
                        .small()
                        .disabled(sending),
                ),
        )
        .children(error.map(|e| div().text_size(px(12.0)).text_color(pal.removed).child(e)))
        .children(
            held.clone()
                .map(|h| div().text_size(px(12.0)).text_color(pal.muted).child(h)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .children(to_agent)
                // A new comment on a file in a pull request can suggest
                // the line it's on, if the line is on the new side.
                .when(
                    shown.host.is_some()
                        && matches!(shown.writing, Some(Writing::New(at)) if at.side == CommentSide::New),
                    |el| {
                        el.child(
                            small_button(
                                "suggest".into(),
                                "suggest".into(),
                                "Suggest",
                                look,
                                false,
                            )
                            .when(!sending, |el| {
                                el.on_click(move |_, window, cx| {
                                    let _ = suggest.update(cx, |p, cx| p.suggest(window, cx));
                                })
                            }),
                        )
                    },
                )
                .child(div().flex_1())
                .child(
                    small_button(
                        "cancel-comment".into(),
                        "cancel-comment".into(),
                        "Cancel",
                        look,
                        false,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = cancel.update(cx, |p, cx| p.stop_writing(window, cx));
                    }),
                )
                .when(shown.agents.on || on_host, |el| {
                    el.child(
                        small_button(
                            "send-comment".into(),
                            "send-comment".into(),
                            crate::widgets::steady(if sending { "Sending…" } else { label }, &["Sending…"]),
                            look,
                            true,
                        )
                        .when(held.is_some(), |el| el.opacity(0.5))
                        .when(held.is_none(), |el| {
                            el.on_click(move |_, window, cx| {
                                let _ = send.update(cx, |p, cx| p.send(window, cx));
                            })
                        }),
                    )
                })
                // A new comment on a file in a change request can go to
                // its code host instead.
                .when_some(
                    shown.host.filter(|_| {
                        shown.agents.on && matches!(shown.writing, Some(Writing::New(_)))
                    }),
                    |el, host| {
                        el.child(
                            small_button(
                                "post-github".into(),
                                "post-github".into(),
                                crate::widgets::steady(
                                    if sending {
                                        "Sending…".to_string()
                                    } else {
                                        format!("Post on {}", host.name())
                                    },
                                    &["Post on GitHub"],
                                ),
                                look,
                                false,
                            )
                            .on_click(move |_, window, cx| {
                                let _ = post
                                    .update(cx, |p, cx| p.send_to(Place::Host(host), window, cx));
                            }),
                        )
                    },
                ),
        );
    let panel = look.panel.clone();
    form_keys(
        div().child(body).child(
            canvas(
                move |bounds, _, cx| {
                    let h = bounds.size.height.as_f32();
                    if (h - measured.get()).abs() >= 1.0 {
                        measured.set(h);
                        let panel = panel.clone();
                        cx.defer(move |cx| {
                            let _ = panel.update(cx, |p, cx| p.fit_form(h, cx));
                        });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        ),
        look.panel.clone(),
    )
    .relative()
}

/// The form's keys, taken before the field's: Ctrl+Enter (⌘ on a Mac)
/// sends, Esc stops writing and leaves the panel open.
pub(super) fn form_keys(el: Div, panel: WeakEntity<DiffPanel>) -> Div {
    let esc = panel.clone();
    el.capture_action(move |e: &Enter, window, cx| {
        if e.secondary {
            cx.stop_propagation();
            let _ = panel.update(cx, |p, cx| p.send(window, cx));
        }
    })
    .capture_action(move |_: &Escape, window, cx| {
        cx.stop_propagation();
        let _ = esc.update(cx, |p, cx| p.stop_writing(window, cx));
    })
}
