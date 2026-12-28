//! ⌘+click (Ctrl+click elsewhere) on a name where the open file defines
//! it: a small list of where it is used, under the mouse. In this diff
//! first, then in files it didn't touch. A click or Enter goes there,
//! with a way back; ↑ and ↓ move, Esc closes. See `uses` for what it
//! lists.
//!
//! It shows what the graph knows at once, and asks the file's language
//! server too: its answer comes after, and may add `x.method()` calls
//! that name matches miss. With one place in the end, it goes straight
//! there.
//!
//! ⌘+click on an API call that several places serve opens the same list,
//! of those places, in any repo on the canvas.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::links::{Definition, Jump, Side, file_name};
use super::uses::{self, Change, Place};
use super::{DiffPanel, row_height};
use crate::api;
use crate::keys::{Close, PanDown, PanUp, ScrollDown, ScrollUp};
use crate::theme::Palette;
use crate::widgets::{MenuKey, spot};

/// The list's width, and how many rows show before it scrolls.
const WIDTH: f32 = 560.0;
const MAX_ROWS: usize = 12;

pub(super) struct UsesMenu {
    /// Its head, before the name: "Uses of", or "Served by".
    title: &'static str,
    name: String,
    /// The file of the definition: its canvas path.
    path: String,
    places: Vec<Place>,
    /// For the servers of an API call: where each place goes, as
    /// ⌘+click goes there. Empty for uses.
    goes: Vec<Definition>,
    /// The language server hasn't answered yet.
    checking: bool,
    /// Where it was clicked, in the window.
    at: Point<Pixels>,
    /// The row the arrows are on.
    lit: usize,
    /// The arrows or the mouse moved: no jump by itself any more.
    moved: bool,
    scroll: ScrollHandle,
    _checking: Option<Task<()>>,
    /// Lines whose code was asked for, and the requests.
    asked: HashSet<(String, u32)>,
    _code: Vec<Task<()>>,
}

impl DiffPanel {
    /// Opens the list of uses of `name`, defined on `line` of the open
    /// file, at `at`.
    pub(super) fn open_uses(
        &mut self,
        name: String,
        line: u32,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let (Some(file), Some(graph)) = (self.file.clone(), self.links.graph.clone()) else {
            return;
        };
        let places = uses::uses_of(&graph.files, &graph.edges, &file, &name, line);
        let path = file.path().to_string();
        // While stepping, the code isn't what is on disk, which servers read.
        let stepping = self.model.read(cx).step_id().is_some();
        let check = !stepping && file.new_path.is_some();
        let mut menu = UsesMenu {
            title: "Uses of",
            name: name.clone(),
            path: path.clone(),
            places,
            goes: Vec::new(),
            checking: check,
            at,
            lit: 0,
            moved: false,
            scroll: ScrollHandle::new(),
            _checking: None,
            asked: HashSet::new(),
            _code: Vec::new(),
        };
        if check {
            let (server, repo, range) =
                (self.server.clone(), self.repo.clone(), self.range.clone());
            let own = self.own(&path).to_string();
            let key = self.key.clone();
            let work = cx.background_spawn(async move {
                api::graph::references(&server, &repo, &range, &own, line, &name)
            });
            menu._checking = Some(cx.spawn(async move |this, cx| {
                let result = work.await;
                let _ = this.update(cx, |p, cx| p.checked_uses(result, &key, cx));
            }));
        }
        self.uses = Some(menu);
        self.go_if_one(cx);
        self.load_code(cx);
        cx.notify();
    }

    /// Opens the list of the places that serve the API call `name`, at
    /// `at`. A pick goes there as ⌘+click does, in any repo.
    pub(super) fn open_servers(
        &mut self,
        name: &str,
        servers: Vec<Definition>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.file.clone() else {
            return;
        };
        let files = self.links.graph.as_ref().map_or(&[][..], |g| &g.files[..]);
        let (places, goes) = uses::server_places(files, servers).into_iter().unzip();
        self.uses = Some(UsesMenu {
            title: "Served by",
            name: name.to_string(),
            path: file.path().to_string(),
            places,
            goes,
            checking: false,
            at,
            lit: 0,
            moved: false,
            scroll: ScrollHandle::new(),
            _checking: None,
            asked: HashSet::new(),
            _code: Vec::new(),
        });
        self.load_code(cx);
        cx.notify();
    }

    /// Asks for the code of the lines the list shows without it: one
    /// request a file. A file in the diff is read as it is at the end of
    /// the range, like the diff; one outside it from disk, as language
    /// servers read it.
    fn load_code(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let step = model.step_id();
        // Each file loads from its own repo: servers may be in another.
        let repos: HashMap<String, (String, String, crate::graph::DiffRange)> = self
            .uses
            .iter()
            .flat_map(|m| &m.places)
            .filter_map(|p| {
                let at = model.at(&p.path)?;
                let key = model.repo_at(at.index).key.clone();
                Some((p.path.clone(), (at.repo, key, at.range)))
            })
            .collect();
        let Some(menu) = self.uses.as_mut() else {
            return;
        };
        for (path, (in_diff, lines)) in uses::missing(&menu.places) {
            let lines: Vec<u32> = lines
                .into_iter()
                .filter(|&l| menu.asked.insert((path.clone(), l)))
                .collect();
            if lines.is_empty() {
                continue;
            }
            let (repo, key, range) = repos
                .get(&path)
                .cloned()
                .unwrap_or_else(|| (self.repo.clone(), self.key.clone(), self.range.clone()));
            let server = self.server.clone();
            let at = in_diff.then(|| (range, step.clone()));
            let own = crate::repos::workspace::own(&key, &path).to_string();
            let work = cx.background_spawn(async move {
                let at = at.as_ref().map(|(range, step)| (range, step.as_deref()));
                api::graph::snippets(&server, &repo, at, &own, &lines)
            });
            menu._code.push(cx.spawn(async move |this, cx| {
                let Ok(snippets) = work.await else {
                    return;
                };
                let code: HashMap<u32, String> = snippets
                    .blocks
                    .into_iter()
                    .flat_map(|b| b.lines)
                    .filter(|l| l.hit)
                    .map(|l| (l.no, l.content))
                    .collect();
                let _ = this.update(cx, |p, cx| {
                    if let Some(m) = p.uses.as_mut() {
                        uses::fill(&mut m.places, &path, &code);
                        cx.notify();
                    }
                });
            }));
        }
    }

    /// The language server's answer came.
    fn checked_uses(
        &mut self,
        result: anyhow::Result<api::graph::References>,
        key: &str,
        cx: &mut Context<Self>,
    ) {
        let graph = self.links.graph.clone();
        let Some(menu) = self.uses.as_mut() else {
            return;
        };
        menu.checking = false;
        // With no answer, or none it could give, the name matches stay.
        if let Ok(r) = result
            && r.checked
        {
            let refs: Vec<(String, u32)> = r
                .places
                .into_iter()
                .map(|p| (crate::repos::workspace::prefixed(key, &p.path), p.line))
                .collect();
            let files = graph.as_ref().map_or(&[][..], |g| &g.files[..]);
            let places = std::mem::take(&mut menu.places);
            menu.places = uses::checked(places, &refs, files, &menu.path);
            menu.lit = menu.lit.min(menu.places.len().saturating_sub(1));
        }
        self.go_if_one(cx);
        self.load_code(cx);
        cx.notify();
    }

    /// With one place, and nothing left to wait for, goes there.
    fn go_if_one(&mut self, cx: &mut Context<Self>) {
        let one = self
            .uses
            .as_ref()
            .is_some_and(|m| !m.checking && !m.moved && m.places.len() == 1);
        if one {
            self.pick_use(0, cx);
        }
    }

    pub(crate) fn close_uses(&mut self, cx: &mut Context<Self>) {
        if self.uses.take().is_some() {
            cx.notify();
        }
    }

    /// Goes to the place at `i`: in the panel when it can show the
    /// file, else in the editor.
    fn pick_use(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(menu) = self.uses.take() else {
            return;
        };
        cx.notify();
        if let Some(def) = menu.goes.into_iter().nth(i) {
            if let Some(file) = self.file.clone() {
                self.go_to_def(def, &file, cx);
            }
            return;
        }
        let Some(place) = menu.places.into_iter().nth(i) else {
            return;
        };
        if !self.can_show(&place.path, cx) {
            self.model
                .update(cx, |m, cx| m.open_in_editor(place.path, place.line, cx));
            return;
        }
        let side = (place.change == Change::Removed).then_some(Side::Old);
        self.jump_to(
            Jump {
                path: place.path,
                lines: vec![place.line],
                side,
            },
            cx,
        );
    }

    fn menu_key(&mut self, key: MenuKey, cx: &mut Context<Self>) {
        let Some(menu) = self.uses.as_mut() else {
            return;
        };
        let at = key.moved(menu.lit, menu.places.len());
        if key == MenuKey::Pick {
            self.pick_use(at, cx);
            return;
        }
        menu.lit = at;
        menu.moved = true;
        // The group titles are children of the list too.
        let places = &menu.places;
        let titles = usize::from(places.first().is_some_and(Place::in_diff))
            + usize::from(
                places
                    .iter()
                    .position(|p| !p.in_diff())
                    .is_some_and(|o| at >= o),
            );
        menu.scroll.scroll_to_item(at + titles);
        cx.notify();
    }

    /// Its keys while it is open, taken before the panel's and the
    /// canvas's: the arrows, Tab and Enter, and Esc.
    pub(crate) fn uses_keys<E: InteractiveElement>(el: E, this: &Entity<Self>) -> E {
        let open = |p: &Entity<Self>, cx: &App| p.read(cx).uses.is_some();
        let on_key = {
            let this = this.clone();
            move |key: MenuKey, cx: &mut App| this.update(cx, |p, cx| p.menu_key(key, cx))
        };
        let (keyed, down, up, pan_down, pan_up, close) = (
            this.clone(),
            this.clone(),
            this.clone(),
            this.clone(),
            this.clone(),
            this.clone(),
        );
        let (k1, k2, k3, k4, k5) = (
            on_key.clone(),
            on_key.clone(),
            on_key.clone(),
            on_key.clone(),
            on_key,
        );
        el.capture_key_down(move |e: &KeyDownEvent, _, cx| {
            if let Some(key) = MenuKey::of(&e.keystroke)
                && open(&keyed, cx)
            {
                cx.stop_propagation();
                k1(key, cx);
            }
        })
        .capture_action(move |_: &ScrollDown, _, cx| {
            if open(&down, cx) {
                cx.stop_propagation();
                k2(MenuKey::Next, cx);
            }
        })
        .capture_action(move |_: &ScrollUp, _, cx| {
            if open(&up, cx) {
                cx.stop_propagation();
                k3(MenuKey::Back, cx);
            }
        })
        .capture_action(move |_: &PanDown, _, cx| {
            if open(&pan_down, cx) {
                cx.stop_propagation();
                k4(MenuKey::Next, cx);
            }
        })
        .capture_action(move |_: &PanUp, _, cx| {
            if open(&pan_up, cx) {
                cx.stop_propagation();
                k5(MenuKey::Back, cx);
            }
        })
        .capture_action(move |_: &Close, _, cx| {
            if open(&close, cx) {
                cx.stop_propagation();
                close.update(cx, |p, cx| p.close_uses(cx));
            }
        })
    }

    /// The list, over everything, when it is open.
    pub(crate) fn uses_menu(
        &self,
        pal: Palette,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let menu = self.uses.as_ref()?;
        let hints = super::links::folder_hints(
            &menu
                .places
                .iter()
                .map(|p| p.path.as_str())
                .collect::<Vec<_>>(),
        );
        let hints = Rc::new(hints);
        let mut list = div()
            .id("uses-rows")
            .flex()
            .flex_col()
            .max_h(px(row_height() * 1.5 * MAX_ROWS as f32))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll);
        let first_outside = menu.places.iter().position(|p| !p.in_diff());
        for (i, place) in menu.places.iter().enumerate() {
            if i == 0 && place.in_diff() {
                list = list.child(group_title("In this diff", pal));
            }
            if Some(i) == first_outside {
                list = list.child(group_title("Elsewhere", pal));
            }
            // A server goes where ⌘+click goes: in the app.
            let shows = !menu.goes.is_empty() || self.can_show(&place.path, cx);
            list = list.child(use_row(
                i,
                place,
                i == menu.lit,
                &menu.path,
                &hints,
                shows,
                pal,
                mono.clone(),
                cx,
            ));
        }
        let empty = uses::empty_note(&menu.places, menu.checking);
        let body = div()
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .py_1()
            .bg(pal.surface)
            .border_1()
            .border_color(pal.border)
            .rounded(px(8.0))
            .shadow_lg()
            .text_size(px(13.0))
            .text_color(pal.text)
            // A press inside it doesn't reach the code under it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(menu.title),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(mono.clone())
                            .text_color(pal.accent)
                            .child(menu.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(pal.muted)
                            .child(if menu.places.is_empty() {
                                String::new()
                            } else {
                                uses::counts(&menu.places)
                            }),
                    ),
            )
            .children(empty.map(|note| div().px_3().py_1().text_color(pal.muted).child(note)))
            .child(list);
        let panel = cx.entity().downgrade();
        Some(
            deferred(
                anchored()
                    .position(menu.at + point(px(0.0), px(row_height() * 0.75)))
                    .snap_to_window_with_margin(px(12.0))
                    .child(body.on_mouse_down_out(move |_, _, cx| {
                        let _ = panel.update(cx, |p, cx| p.close_uses(cx));
                    })),
            )
            .with_priority(2),
        )
    }
}

fn group_title(text: &'static str, pal: Palette) -> Div {
    div()
        .px_3()
        .pt_2()
        .pb(px(2.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(pal.muted)
        .child(text)
}

/// One place: what the diff did to its line, where it is, and its code.
#[allow(clippy::too_many_arguments)]
fn use_row(
    i: usize,
    place: &Place,
    lit: bool,
    here: &str,
    hints: &Rc<std::collections::HashMap<String, String>>,
    shows: bool,
    pal: Palette,
    mono: SharedString,
    cx: &mut Context<DiffPanel>,
) -> impl IntoElement {
    let (sign, color, about) = match place.change {
        Change::Added => ("+", pal.added, "On a line the diff added"),
        Change::Removed => ("−", pal.removed, "On a line the diff removed"),
        Change::Unchanged => ("·", pal.muted, "On a line the diff didn't change"),
        Change::Outside => ("·", pal.muted, "In a file the diff didn't change"),
    };
    let hint = hints.get(&place.path).cloned().unwrap_or_default();
    let name = if place.path == here {
        format!("{hint}{} (this file)", file_name(&place.path))
    } else {
        format!("{hint}{}", file_name(&place.path))
    };
    let note = format!(
        "{}\n{}{}",
        place.path,
        about,
        if shows {
            ""
        } else {
            " · opens in your editor"
        }
    );
    let id = format!("use-row:{}:{}", place.path, place.line);
    spot(
        div()
            .id(("use-row", i))
            .mx_1()
            .px_2()
            .h(px(row_height() * 1.5))
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(6.0))
            .cursor_pointer()
            .when(lit, |el| el.bg(pal.surface_2))
            .on_mouse_move(cx.listener(move |p, _, _, cx| {
                if let Some(m) = p.uses.as_mut()
                    && m.lit != i
                {
                    m.lit = i;
                    m.moved = true;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |p, _, _, cx| p.pick_use(i, cx)))
            .tooltip(crate::widgets::note(note, ""))
            .child(
                div()
                    .w(px(12.0))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .font_family(mono.clone())
                    .text_color(color)
                    .child(sign),
            )
            .child(div().flex_none().max_w(px(200.0)).truncate().child(name))
            .child(
                div()
                    .flex_none()
                    .text_color(pal.muted)
                    .child(format!(":{}", place.line)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(mono)
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(
                        place
                            .text
                            .as_deref()
                            .map(str::trim)
                            .unwrap_or("")
                            .to_string(),
                    ),
            )
            .when(!place.confirmed, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child("name match"),
                )
            })
            .when(!shows, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child("↗"),
                )
            }),
        id,
    )
}
