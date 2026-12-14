//! Drawing a thread: each comment's card, its head, its menu, where it
//! sits, and its reactions.

use super::*;

/// Text in a comment, as the rows draw it.
pub(super) fn text_look(look: &Look) -> text::draw::Look {
    text::draw::Look {
        pal: look.pal,
        mono: look.mono.clone(),
        size: px(TEXT_SIZE),
        on_link: None,
    }
}

/// A card's slice on one row: its sides, and its top or bottom where it
/// turns. The first comment of a thread has a wide left border.
pub(super) fn card(
    r: &CommentRow,
    x: Pixels,
    w: Pixels,
    look: &Look,
    form: bool,
    inner: Div,
) -> Div {
    let pal = look.pal;
    let top = if r.top { 4.0 } else { 0.0 };
    let bottom = if r.bottom { 4.0 } else { 0.0 };
    div()
        .absolute()
        .left(x)
        .top(px(top))
        .w(w)
        .h(px(ROW - top - bottom))
        .bg(pal.surface)
        .border_color(pal.border)
        .border_r_1()
        .map(|el| {
            if form {
                el.border_l_1()
            } else {
                el.border_l(px(3.0))
            }
        })
        .when(r.top, |el| el.border_t_1().rounded_t(px(6.0)))
        .when(r.bottom, |el| el.border_b_1().rounded_b(px(6.0)))
        .px(px(CARD_PAD))
        .overflow_hidden()
        .child(inner.h_full())
}

/// A comment's first row: who wrote it, when, where it was sent with What
/// was sent, and Delete on your own.
pub(super) fn head(
    ix: usize,
    _: &CommentRow,
    c: &crate::comments::data::Comment,
    thread: &Thread,
    shown: &Shown,
    look: &Look,
) -> Div {
    let pal = look.pal;
    let mine = c.author == YOU && c.place == Place::Kopling;
    let id = c.id;
    let idn = |name: &'static str| ElementId::NamedInteger(name.into(), ix as u64);
    let editing = shown.writing == Some(Writing::Edit(id));
    let deleting = shown.deleting == Some(id);
    let _ = thread;
    let when = time::parse(&c.created_at).map(|at| time::ago(at, time::now()));
    let model = look.model.clone();
    div()
        .flex()
        .items_center()
        .gap_2()
        .whitespace_nowrap()
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::BOLD)
                .child(if c.author.is_empty() {
                    "someone".to_string()
                } else {
                    c.author.clone()
                }),
        )
        .children(when.map(|w| {
            div()
                .flex_none()
                .text_color(pal.muted)
                .text_size(px(12.0))
                .child(w)
        }))
        .children(c.sent_to.clone().map(|to| {
            div()
                .flex_none()
                .text_color(pal.muted)
                .text_size(px(12.0))
                .child(format!(
                    "to {}{}",
                    to.label(),
                    if to.whole && c.reply_to.is_some() {
                        ", with the thread"
                    } else {
                        ""
                    }
                ))
        }))
        .children(c.sent_to.clone().map(|to| {
            let model = model.clone();
            link(
                idn("agent-sent"),
                format!("agent-sent:{id}"),
                "What was sent",
                look,
            )
            .on_click(move |_, _, cx| {
                let to = to.clone();
                model.update(cx, |m, cx| m.show_agent_sent(to.label(), to.prompt, cx));
            })
        }))
        .child(div().flex_1())
        .children(place_label(ix, c, shown, look))
        .when(mine && !editing && !deleting, |el| {
            el.child(
                link(idn("delete"), format!("delete:{id}"), "Delete", look)
                    .on_click(look.on(move |p, cx| p.set_deleting(Some(id), cx))),
            )
        })
}

/// Where a comment lives, after who wrote it: **on GitHub ↗**, a link to
/// it there, or "on kopling" when the file has both places.
pub(super) fn place_label(
    ix: usize,
    c: &crate::comments::data::Comment,
    shown: &Shown,
    look: &Look,
) -> Option<AnyElement> {
    let pal = look.pal;
    let label = format!("on {}", c.place.name());
    if !c.url.is_empty() {
        let url = c.url.clone();
        return Some(
            spot(
                div()
                    .id(ElementId::NamedInteger("on-place".into(), ix as u64))
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(pal.accent)
                    .cursor_pointer()
                    .hover(|el| el.underline())
                    .child(format!("{label} ↗"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
                format!("on-place:{}", c.id),
            )
            .into_any_element(),
        );
    }
    shown.host.is_some().then(|| {
        div()
            .flex_none()
            .text_size(px(12.0))
            .text_color(pal.muted)
            .child(label)
            .into_any_element()
    })
}

/// A comment's reactions on GitHub: each emoji with its count, lit when
/// the user is one of them, and **☺+** to pick one. A click on an emoji
/// adds the user's, or takes it back. The emoji to pick from show in the
/// same row.
pub(super) fn reactions(
    ix: usize,
    c: &crate::comments::data::Comment,
    root: u64,
    shown: &Shown,
    look: &Look,
) -> Div {
    use crate::github::review::logic::{REACTIONS, reaction};
    let pal = look.pal;
    let busy = shown.busy.contains(&root);
    let picking = shown.reacting == Some(c.id);
    let id = c.id;
    let pill = |name: String, n: usize, lit: bool| {
        spot(
            div()
                .id(ElementId::NamedInteger(
                    SharedString::from(format!("reaction-{n}")),
                    ix as u64,
                ))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .h(px(18.0))
                .px(px(7.0))
                .rounded(px(9.0))
                .border_1()
                .text_size(px(12.0))
                .border_color(if lit { pal.accent } else { pal.border })
                .bg(if lit {
                    pal.accent.opacity(0.14)
                } else {
                    pal.bg
                })
                .when(busy, |el| el.opacity(0.7))
                .when(!busy, |el| {
                    el.cursor_pointer().hover(|el| el.border_color(pal.accent))
                }),
            name,
        )
    };
    let counts = c.reactions.iter().enumerate().map(|(n, r)| {
        let (emoji, title) = reaction(r.kind);
        let (kind, mine) = (r.kind, r.mine);
        let note: SharedString = format!(
            "{title}: {}{}",
            r.count,
            if mine {
                ", you too. Click to take yours back"
            } else {
                ""
            }
        )
        .into();
        pill(format!("reaction:{id}:{n}"), n, mine)
            .child(emoji)
            .child(r.count.to_string())
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(note.clone()).build(window, cx)
            })
            .when(!busy, |el| {
                el.on_click(look.on(move |p, cx| p.react(root, id, kind, !mine, cx)))
            })
    });
    let add = pill(format!("react:{id}"), 98, picking)
        .text_color(pal.muted)
        .child("☺+")
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new("Add a reaction").build(window, cx)
        })
        .when(!busy, |el| {
            el.on_click(look.on(move |p, cx| p.toggle_reacting(id, cx)))
        });
    let picks = picking.then(|| {
        REACTIONS
            .iter()
            .enumerate()
            .map(move |(n, (kind, emoji, name))| {
                let kind = *kind;
                let mine = c.reactions.iter().any(|r| r.kind == kind && r.mine);
                let name: SharedString = (*name).into();
                spot(
                    div()
                        .id(ElementId::NamedInteger(
                            SharedString::from(format!("pick-{n}")),
                            ix as u64,
                        ))
                        .flex_none()
                        .px(px(3.0))
                        .rounded(px(4.0))
                        .text_size(px(13.0))
                        .cursor_pointer()
                        .when(mine, |el| el.bg(pal.accent.opacity(0.14)))
                        .hover(|el| el.bg(pal.surface_2))
                        .child(*emoji)
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(name.clone())
                                .build(window, cx)
                        })
                        .on_click(look.on(move |p, cx| p.react(root, id, kind, !mine, cx))),
                    format!("pick:{id}:{n}"),
                )
            })
    });
    div()
        .flex()
        .items_center()
        .h_full()
        .gap(px(4.0))
        .children(counts)
        .child(add)
        .children(picks.into_iter().flatten())
}

/// A link-like button.
pub(super) fn link(id: ElementId, name: String, label: &'static str, look: &Look) -> Stateful<Div> {
    let pal = look.pal;
    spot(
        div()
            .id(id)
            .flex_none()
            .text_size(px(12.0))
            .text_color(pal.accent)
            .cursor_pointer()
            .hover(|el| el.underline())
            .child(label),
        name,
    )
}

/// A small button.
pub(super) fn small_button(
    id: ElementId,
    name: String,
    label: impl Into<SharedString>,
    look: &Look,
    primary: bool,
) -> Stateful<Div> {
    let pal = look.pal;
    spot(
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .px(px(8.0))
            .h(px(19.0))
            .rounded(px(5.0))
            .border_1()
            .text_size(px(12.0))
            .cursor_pointer()
            .when(primary, |el| {
                el.bg(pal.accent)
                    .border_color(pal.accent)
                    .text_color(pal.bg)
            })
            .when(!primary, |el| {
                el.bg(pal.surface_2)
                    .border_color(pal.border)
                    .text_color(pal.text)
                    .hover(|el| el.border_color(pal.accent))
            })
            .child(label.into()),
        name,
    )
}

/// Draws comment row `i`, at `ix` in the list. `first` is the first row
/// that shows: it draws the form when the form's first row doesn't.
/// Comment rows stay put when the code scrolls sideways.
/// The right-click menu of comment `c` in thread `t`: reply, resolve
/// or reopen the thread, copy the text, open it on its code host.
pub(super) fn card_menu(
    t: &Thread,
    c: &Comment,
    look: &Look,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    let (root, resolved) = (t.root().id, t.resolved());
    let (body, url) = (c.body.clone(), c.url.clone());
    let open_on = format!("Open on {}", c.place.name());
    let panel = look.panel.clone();
    move |menu, _, _| {
        let reply = panel.clone();
        let resolve = panel.clone();
        let menu = menu
            .item(PopupMenuItem::new("Reply").on_click(move |_, window, cx| {
                let _ = reply.update(cx, |p, cx| p.write(Writing::Reply(root), window, cx));
            }))
            .item(
                PopupMenuItem::new(if resolved { "Reopen" } else { "Resolve" }).on_click(
                    move |_, _, cx| {
                        let _ = resolve.update(cx, |p, cx| p.resolve(root, !resolved, cx));
                    },
                ),
            )
            .separator()
            .item(crate::right_click::copy("Copy text", body.clone()));
        match url.is_empty() {
            true => menu,
            false => menu.link(open_on.clone(), url.clone()),
        }
    }
}
