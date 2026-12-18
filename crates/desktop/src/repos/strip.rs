//! The repo chips in the top bar, for a canvas with several repos: a dot
//! in the repo's color, its name, a dot for uncommitted changes, its
//! range, and a ✕ on the corner while pointed at. A click opens that
//! repo's range drawer. The chip of the repo whose file is open is lit. **+ Add repo** after them opens the picker.

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::keys::OpenRepo;
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::spot;

/// The right-click menu of repo `i` on the canvas: pick its changes,
/// open it in a tab of its own, take it off the canvas, copy its
/// folder, open it on GitHub.
pub fn repo_menu(menu: PopupMenu, model: &Entity<Model>, i: usize, cx: &App) -> PopupMenu {
    let m = model.read(cx);
    let Some(repo) = m.repos.get(i) else {
        return menu;
    };
    let several = m.several();
    let path = repo.path.clone();
    let web = repo
        .info
        .as_ref()
        .and_then(|i| i.remote.as_ref())
        .and_then(|r| r.web_url.clone());
    let pick = model.clone();
    let mut menu = menu.item(
        PopupMenuItem::new("Pick changes…").on_click(move |_, window, cx| {
            let back = window.focused(cx);
            pick.update(cx, |m, cx| m.toggle_range_of(i, back, cx));
        }),
    );
    if several {
        let open = path.clone();
        menu = menu
            .item(
                PopupMenuItem::new("Open in new tab").on_click(move |_, window, cx| {
                    if let Some(app) = crate::app::Kopling::of(window, cx) {
                        app.update(cx, |app, cx| app.open(vec![open.clone()], window, cx));
                    }
                }),
            )
            .item(crate::right_click::act(
                "Take off the canvas",
                model,
                move |m, cx| m.remove_repo(i, cx),
            ));
    }
    menu = menu
        .separator()
        .item(crate::right_click::copy("Copy folder path", path));
    match web {
        Some(url) => menu.link("Open on GitHub", url),
        None => menu,
    }
}

/// The chips and **+ Add repo**, in place of the repo's name and range.
/// `None` with one repo.
pub fn strip(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<Div> {
    let m = model.read(cx);
    if !m.several() {
        return None;
    }
    let open = m.range_open().then_some(m.range.repo);
    // The repo of the file open now, lit too.
    let focused = m.selected.as_deref().and_then(|p| m.part_of(p));
    let chips = m.repos.iter().enumerate().map(|(i, r)| {
        let color = pal.repos[i % pal.repos.len()];
        let label = r
            .asked
            .as_ref()
            .or(r.range.as_ref())
            .map(|r| r.label())
            .unwrap_or_else(|| "Loading…".into());
        let dirty = r.info.as_ref().is_some_and(|i| i.dirty);
        let lit = open == Some(i) || focused == Some(i);
        let pick = model.clone();
        let remove = model.clone();
        let hover = model.clone();
        let group: SharedString = format!("repo-chip-{i}").into();
        let main = div()
            .id(("repo-chip", i))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_2()
            .px(px(12.0))
            .py(px(5.0))
            .rounded_full()
            .cursor_pointer()
            .child(div().flex_none().size(px(9.0)).rounded_full().bg(color))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .whitespace_nowrap()
                    .child(r.name.clone()),
            )
            .when(dirty, |el| {
                el.child(
                    div()
                        .flex_none()
                        .size(px(7.0))
                        .rounded_full()
                        .bg(pal.modified),
                )
            })
            .child(
                div()
                    .min_w(px(14.0))
                    .truncate()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child(label),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(10.0))
                    .text_color(pal.muted)
                    .child("▾"),
            )
            .tooltip(crate::widgets::note(
                format!("Pick changes in {}", r.name),
                "",
            ))
            // Lights its repo on the canvas.
            .on_hover(move |on, _, cx| hover.update(cx, |m, cx| m.hover_repo(i, *on, cx)))
            .on_click(move |_, window, cx| {
                let back = window.focused(cx);
                pick.update(cx, |m, cx| m.toggle_range_of(i, back, cx));
            });
        let close = div()
            .id(("repo-chip-remove", i))
            .absolute()
            .top(px(-5.0))
            .right(px(-5.0))
            .size(px(18.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface)
            .text_size(px(9.0))
            .text_color(pal.muted)
            .cursor_pointer()
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .hover(|s| s.bg(pal.surface_2).text_color(pal.text))
            .child("✕")
            .tooltip(crate::widgets::note(
                format!("Take {} off the canvas", r.name),
                "",
            ))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                remove.update(cx, |m, cx| m.remove_repo(i, cx));
            });
        div()
            .id(("repo-chip-box", i))
            .group(group)
            .relative()
            .flex()
            .flex_initial()
            .min_w(px(
                r.name.len() as f32 * 8.0 + if dirty { 105.0 } else { 90.0 }
            ))
            .max_w(px(340.0))
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(if lit { color } else { pal.border })
            .bg(if lit {
                color.opacity(0.08)
            } else {
                pal.surface
            })
            .hover(move |s| s.border_color(color).bg(color.opacity(0.08)))
            .child(spot(main, format!("repo-chip:{i}")))
            .child(spot(close, format!("repo-chip-remove:{i}")))
            .context_menu({
                let model = model.clone();
                move |menu, _, cx| repo_menu(menu, &model, i, cx)
            })
    });
    let add = spot(
        div()
            .id("add-repo")
            .flex_none()
            .px(px(12.0))
            .py(px(5.0))
            .rounded_full()
            .border_1()
            .border_dashed()
            .border_color(pal.border)
            .text_color(pal.muted)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| s.border_color(pal.muted).text_color(pal.text))
            .child("+ Add repo")
            .tooltip(crate::widgets::note("Add a repo", "open-repo"))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenRepo), cx)),
        "add-repo",
    );
    Some(
        div()
            .flex()
            .flex_1()
            .min_w(px(160.0))
            .items_center()
            .gap_2()
            // With many repos, the chips scroll sideways.
            .child(
                div()
                    .id("repo-strip")
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .pt(px(6.0))
                    .pr(px(6.0))
                    .pb(px(2.0))
                    .pl(px(2.0))
                    .overflow_x_scroll()
                    .children(chips),
            )
            .child(add),
    )
}

/// The repo's dot and name after "Pick changes" in its range drawer, with
/// several repos.
pub fn drawer_repo(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<Div> {
    let m = model.read(cx);
    if !m.several() {
        return None;
    }
    let i = m.range.repo;
    let repo = m.repos.get(i)?;
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .ml(px(10.0))
            .text_size(px(14.0))
            .font_weight(FontWeight::NORMAL)
            .text_color(pal.muted)
            .child(
                div()
                    .size(px(9.0))
                    .rounded_full()
                    .bg(pal.repos[i % pal.repos.len()]),
            )
            .child(repo.name.clone()),
    )
}
