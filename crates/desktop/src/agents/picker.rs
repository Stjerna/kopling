//! The dialog to choose where a tab's comments go: an open agent session
//! in any terminal here, the repo's own first, or a new one. For the
//! summary's comments, **Same as comments** comes first.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::For;
use super::data::{Agent, Connection, Kind, Listed};
use crate::repo::model::Model;
use crate::settings::look::{Look, button};
use crate::theme::Palette;
use crate::widgets::{OnClick, dialog, spot};

/// How tall the list of sessions grows before it scrolls: about six.
const LIST_HEIGHT: f32 = 300.0;

/// The last part of a pane's ID, to tell two apart: `block:01a2…` shows
/// as its end.
fn short_pane(pane: &str) -> &str {
    let id = pane.rsplit(':').next().unwrap_or(pane);
    let n = id.len();
    if n > 6 { &id[n - 6..] } else { id }
}

/// The last folder of a path.
fn folder(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

/// One agent to choose: its kind and host, its pane, its state.
fn agent_row(model: &Entity<Model>, i: usize, a: &Agent, chosen: bool, pal: Palette) -> AnyElement {
    let model = model.clone();
    let agent = a.clone();
    // A free agent says nothing of its state: only a busy one does.
    let mut parts: Vec<String> = Vec::new();
    if !a.state.free() {
        parts.push(a.state.words().to_string());
    }
    if let Some(dir) = &a.elsewhere {
        parts.push(format!("in {}", folder(dir)));
    }
    parts.extend(a.title.clone());
    parts.push(short_pane(&a.pane).to_string());
    let mut about = parts.join(" · ");
    if let Some(w) = &a.worktree {
        about.push_str(&format!(" · worktree {}", folder(w)));
    }
    spot(
        div()
            .id(("agent", i))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .rounded(px(6.0))
            .border_1()
            .border_color(if chosen { pal.accent } else { pal.border })
            .when(chosen, |el| el.bg(pal.accent.opacity(0.1)))
            .cursor_pointer()
            .hover(|el| el.border_color(pal.accent))
            .child(
                div()
                    .flex_none()
                    .w(px(14.0))
                    .text_color(pal.accent)
                    .child(if chosen { "✓" } else { "" }),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} · {}", a.kind.name(), a.host.name())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(if a.state.free() {
                        pal.muted
                    } else {
                        pal.modified
                    })
                    .child(about),
            )
            .on_click(move |_, window, cx| {
                model.update(cx, |m, cx| m.choose_agent(&agent, window, cx))
            }),
        format!("agent:{i}"),
    )
    .into_any_element()
}

fn heading(text: &'static str, pal: Palette) -> Div {
    div()
        .pt_2()
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(pal.muted)
        .child(text)
}

/// What to say when the list isn't all there: a terminal didn't answer,
/// or no session is open.
fn none_or_unread(listed: &Listed) -> Option<String> {
    if !listed.unread.is_empty() {
        let names: Vec<_> = listed.unread.iter().map(|h| h.name()).collect();
        return Some(format!("Couldn't read {}.", names.join(", ")));
    }
    listed
        .agents
        .is_empty()
        .then(|| "No open sessions".to_string())
}

/// The dialog, while it shows.
pub fn dialog_of(
    model: &Entity<Model>,
    pal: Palette,
    on_close: OnClick,
    cx: &App,
) -> Option<AnyElement> {
    let m = model.read(cx);
    let p = m.agents.picker.as_ref()?;
    let now = p
        .current
        .clone()
        .or_else(|| m.agents.connection(&p.repo, p.for_).cloned());
    let summary_same = p.for_ == For::Summary && m.agents.summary_same(&p.repo);
    let hosts = m.agents.hosts.clone();
    let busy = p.starting.is_some();
    let title = match p.for_ {
        For::Comments => "Send comments to",
        For::Summary => "Send comments on the summary to",
        For::Thread(_) => "Send answers in this thread to",
    };
    let mut body = div()
        .id("agents-body")
        .flex()
        .flex_col()
        .gap(px(8.0))
        .px_4()
        .pt_1()
        .overflow_y_scroll();

    if p.for_ == For::Summary {
        let model = model.clone();
        let same = m
            .agents
            .connection(&p.repo, For::Comments)
            .map(Connection::label);
        body = body.child(spot(
            div()
                .id("agent-same")
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(6.0))
                .border_1()
                .border_color(if summary_same { pal.accent } else { pal.border })
                .when(summary_same, |el| el.bg(pal.accent.opacity(0.1)))
                .cursor_pointer()
                .hover(|el| el.border_color(pal.accent))
                .child(
                    div()
                        .flex_none()
                        .w(px(14.0))
                        .text_color(pal.accent)
                        .child(if summary_same { "✓" } else { "" }),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Same as comments"),
                )
                .children(same.map(|s| div().text_size(px(12.0)).text_color(pal.muted).child(s)))
                .on_click(move |_, window, cx| model.update(cx, |m, cx| m.choose_same(window, cx))),
            "agent-same",
        ));
    }

    body = body.child(heading("Open sessions", pal));
    let mut gone = now.clone();
    match &p.listed {
        None => {
            body = body.child(
                div()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child("Looking…"),
            );
        }
        // Couldn't read the list: it's in the log.
        Some(Err(())) => {}
        Some(Ok(listed)) => {
            if let Some(words) = none_or_unread(listed) {
                body = body.child(div().text_size(px(13.0)).text_color(pal.muted).child(words));
            }
            // Many sessions scroll in their own list, so New session
            // stays in view.
            let mut rows = div()
                .id("agent-list")
                .flex()
                .flex_col()
                .gap(px(8.0))
                .max_h(px(LIST_HEIGHT))
                .overflow_y_scroll();
            for (i, a) in listed.agents.iter().enumerate() {
                let chosen = !summary_same && now.as_ref().is_some_and(|c| c.is(a));
                if now.as_ref().is_some_and(|c| c.is(a)) {
                    gone = None;
                }
                rows = rows.child(agent_row(model, i, a, chosen, pal));
            }
            body = body.child(rows);
        }
    }
    // The session it talked to is gone: open it again.
    let resume = gone
        .filter(|_| matches!(p.listed, Some(Ok(_))))
        .filter(|c| !c.elsewhere)
        .and_then(|c| Some((c.kind, c.session.clone()?, c.host)))
        .filter(|(k, _, h)| k.resumes() && hosts.contains(h));
    if let Some((kind, session, host)) = resume {
        let model = model.clone();
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().text_size(px(13.0)).child(format!(
                    "The {} session this tab talked to isn't running.",
                    kind.name()
                )))
                .child(
                    button(
                        "agent-resume",
                        "Open that session again",
                        Look::Small,
                        !busy,
                        pal,
                    )
                    .when(!busy, |el| {
                        el.on_click(move |_, window, cx| {
                            let resume = Some((kind, session.clone()));
                            model.update(cx, |m, cx| m.start_agent(host, resume, window, cx))
                        })
                    }),
                ),
        );
    }

    // A new session: click its kind, then where it opens. It opens with
    // the first comment.
    body = body.child(heading("New session", pal));
    let pending = now.clone().filter(|c| c.is_new() && !summary_same);
    // Only the agents installed here.
    let installed: Vec<Kind> = match &p.listed {
        Some(Ok(listed)) => listed.kinds.clone(),
        _ => Vec::new(),
    };
    if matches!(p.listed, Some(Ok(_))) && installed.is_empty() {
        body = body.child(
            div()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child("No Claude Code, Codex, opencode or pi on this computer."),
        );
    }
    let kinds = div()
        .flex()
        .flex_wrap()
        .gap(px(6.0))
        .children(installed.iter().map(|&k| {
            let model = model.clone();
            let on = if p.picked {
                k == p.kind
            } else {
                pending.as_ref().is_some_and(|c| c.kind == k)
            };
            spot(
                div()
                    .id(SharedString::from(format!("agent-kind-{}", k.name())))
                    .px_2()
                    .py(px(2.0))
                    .rounded_full()
                    .border_1()
                    .text_size(px(12.0))
                    .border_color(if on { pal.accent } else { pal.border })
                    .when(on, |el| el.bg(pal.accent.opacity(0.14)))
                    .cursor_pointer()
                    .child(k.name())
                    .on_click(move |_, _, cx| model.update(cx, |m, cx| m.pick_kind(k, cx))),
                format!("agent-kind:{}", k.name()),
            )
        }));
    body = body.child(kinds);
    if p.picked {
        let kind = p.kind;
        let wheres = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child(format!("Open {} in", kind.name())),
            )
            .children(hosts.iter().map(|&h| {
                let model = model.clone();
                let on = pending
                    .as_ref()
                    .is_some_and(|c| c.host == h && c.kind == kind);
                button(
                    SharedString::from(format!("agent-new-{}", h.name())),
                    h.name(),
                    if on { Look::Primary } else { Look::Small },
                    !busy,
                    pal,
                )
                .when(!busy, |el| {
                    el.on_click(move |_, window, cx| {
                        model.update(cx, |m, cx| m.choose_new(h, window, cx))
                    })
                })
            }));
        body = body.child(wheres);
    }
    if let Some(c) = &pending {
        body = body.child(
            div()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child(format!(
                    "✓ A new {} session in {} opens when you send your first comment.",
                    c.kind.name(),
                    c.host.name()
                )),
        );
    }
    if let Some(s) = &p.starting {
        body = body.child(
            div()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .child(s.clone()),
        );
    }
    let connected = match p.for_ {
        For::Comments => now.is_some(),
        For::Summary => !summary_same,
        // A thread goes where it went last: nothing to disconnect.
        For::Thread(_) => false,
    };
    if connected {
        let model = model.clone();
        body =
            body.child(div().flex().justify_end().pt_1().child(
                button("agent-disconnect", "Disconnect", Look::Small, true, pal).on_click(
                    move |_, window, cx| model.update(cx, |m, cx| m.disconnect(window, cx)),
                ),
            ));
    }
    Some(dialog(title, 560.0, pal, on_close, body).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::super::data::{Host, Listed};
    use super::{folder, none_or_unread, short_pane};

    #[test]
    fn an_empty_list_says_so_only_when_all_was_read() {
        let mut l = Listed::default();
        assert_eq!(none_or_unread(&l).as_deref(), Some("No open sessions"));
        l.unread = vec![Host::Tmux, Host::Rex];
        assert_eq!(
            none_or_unread(&l).as_deref(),
            Some("Couldn't read tmux, Rex.")
        );
    }

    #[test]
    fn panes_show_their_end() {
        assert_eq!(
            short_pane("block:01a2264c-7bd9-79bc-9343-58259458819b"),
            "58819b"
        );
        assert_eq!(short_pane("w1:p1"), "p1");
        assert_eq!(folder("/r/app-review/"), "app-review");
    }
}
