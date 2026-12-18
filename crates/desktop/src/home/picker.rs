//! The repo picker's view: a field to find a repo, the recent canvases,
//! the folder shown and its folders, and a footer to open what was
//! picked.
//!
//! Keys, in the field: ↓ and ↑ move through the rows that show, Enter
//! opens a repo or goes into a folder. Esc closes the dialog.
//!
//! The recent list has every canvas opened before, one repo or several,
//! and scrolls. The field narrows it by name or path, and the folder's
//! rows by name. Esc clears it. A canvas with a folder that is gone shows
//! greyed, and can't open. On a start tab, a click opens a canvas, and
//! the canvas of the tab it came from tops the list.
//!
//! It picks several repos: a click picks one, Ctrl+click (Cmd+click on a Mac)
//! adds or drops one, Shift+click picks the run from the last click. They
//! open together on one canvas, here or in a new tab, or join the repos on
//! the canvas now with **Add to this canvas**. A canvas with several repos
//! adds what is picked, so one click can't throw the set away.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::canvases;
use super::rows::{self, Picks, Place, Recent, Row, Rows, parent_of};
use super::{How, OnOpen, check};
use crate::api;
use crate::api::picker::FolderList;
use crate::fuzzy::spans;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::{keep_wheel, spot};

/// A row in the folder's list is this tall, so the list can draw only
/// the rows that show.
const ROW: f32 = 34.0;
/// The folder's list grows to this tall, then scrolls.
const LIST_MAX: f32 = 320.0;
/// A recent repo's row: its name, and its path under it.
const RECENT_ROW: f32 = 52.0;
/// The recent list grows to six rows, then scrolls.
const RECENT_MAX: f32 = 6.0 * RECENT_ROW;

pub struct Picker {
    server: Server,
    /// The repos of the tab it shows over. Empty on the first page.
    current: Vec<String>,
    /// What Enter and a double-click do.
    prefer: How,
    on_open: OnOpen,
    /// Every canvas opened before, newest first.
    recent: Vec<Recent>,
    /// On top of the recent list: the canvas of the tab a start tab came
    /// from.
    first: Vec<String>,
    /// On a start tab: a plain click on a repo opens it.
    click_opens: bool,
    folder: Option<FolderList>,
    /// The folder a start tab lists first, as Settings has it: the
    /// `repos_dir` setting. `None` before it is read, or when unset.
    start_dir: Option<String>,
    /// The field that narrows the list.
    query: Entity<InputState>,
    /// The folder's path, to type one and Go.
    typed: Entity<InputState>,
    rows: Rows,
    /// The row the arrows moved to.
    at: Option<usize>,
    /// The repos picked, in the order they were clicked.
    picks: Picks,
    /// Why the folder couldn't be listed.
    error: Option<String>,
    /// Why a repo couldn't open.
    note: Option<String>,
    /// The repos being checked before they open.
    opening: Option<Vec<String>>,
    list: UniformListScrollHandle,
    recent_list: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl Picker {
    /// A picker next to the folder of `current`'s first repo, or in the
    /// home folder.
    pub fn new(
        server: Server,
        current: Vec<String>,
        prefer: How,
        on_open: OnOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find a repo by name or path"));
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder("~/code"));
        let subscriptions = vec![
            cx.subscribe_in(
                &query,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => {
                        let empty = this.query_text(cx).trim().is_empty();
                        this.at = (!empty).then_some(0);
                        this.refresh(cx);
                    }
                    InputEvent::PressEnter { .. } => this.enter(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(&typed, window, |this, typed, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    let path = typed.read(cx).value().to_string();
                    this.go(path, false, window, cx);
                }
            }),
        ];
        let mut this = Picker {
            server,
            prefer,
            on_open,
            recent: Vec::new(),
            first: Vec::new(),
            click_opens: false,
            folder: None,
            start_dir: None,
            query,
            typed,
            rows: Rows::default(),
            at: None,
            picks: Picks::default(),
            error: None,
            note: None,
            opening: None,
            list: UniformListScrollHandle::new(),
            recent_list: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
            current: Vec::new(),
        };
        this.load_recent(cx);
        let start = current
            .first()
            .map(|c| parent_of(c))
            .unwrap_or("")
            .to_string();
        this.current = current;
        this.go(start, true, window, cx);
        this
    }

    /// Makes this a start tab's picker: a click opens a repo, and
    /// `first`, the repos of the tab it came from, top the recent list.
    pub fn start_page(&mut self, first: Vec<String>, cx: &mut Context<Self>) {
        self.first = first;
        self.click_opens = true;
        self.load_start_dir(cx);
        self.refresh(cx);
    }

    /// Reads which folder a start tab lists first.
    fn load_start_dir(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::settings::get(&server) });
        cx.spawn(async move |this, cx| {
            let Ok(status) = work.await else {
                return;
            };
            let dir = status
                .settings
                .into_iter()
                .find(|s| s.key == "repos_dir")
                .and_then(|s| s.value)
                .and_then(|v| v.as_str().map(str::to_string));
            let _ = this.update(cx, |this, cx| {
                this.start_dir = dir;
                cx.notify();
            });
        })
        .detach();
    }

    /// Makes the folder shown the one a start tab lists first.
    fn start_here(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.folder.as_ref().map(|f| f.path.clone()) else {
            return;
        };
        let server = self.server.clone();
        let value = serde_json::Value::from(path.clone());
        let work = cx
            .background_spawn(async move { api::settings::set(&server, "repos_dir", Some(value)) });
        cx.spawn(async move |this, cx| {
            let saved = work.await;
            let _ = this.update(cx, |this, cx| {
                match saved {
                    Ok(_) => {
                        this.start_dir = Some(path);
                        this.error = None;
                    }
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
            // Settings, if open, shows it.
            cx.update(|cx| {
                let n = cx
                    .try_global::<crate::settings::Changed>()
                    .map_or(0, |c| c.0);
                cx.set_global(crate::settings::Changed(n + 1));
            });
        })
        .detach();
    }

    /// Puts the cursor in the field that finds a repo.
    pub fn focus(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let query = this.read(cx).query.clone();
        query.update(cx, |q, cx| q.focus(window, cx));
    }

    /// Says why a repo didn't open, as when it was picked here.
    pub fn show_note(&mut self, note: String, cx: &mut Context<Self>) {
        self.note = Some(note);
        cx.notify();
    }

    fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let recent = rows::recent_order(&self.first, &self.recent);
        self.rows = Rows::new(&recent, self.folder.as_ref(), &self.query_text(cx));
        // The row the arrows are on stays in view, in either list.
        if let Some(i) = rows::at(self.at, self.rows.len()) {
            match i.checked_sub(self.rows.folder_start()) {
                Some(j) => self.list.scroll_to_item(j, ScrollStrategy::Nearest),
                None => self.recent_list.scroll_to_item(i, ScrollStrategy::Nearest),
            }
        }
        cx.notify();
    }

    /// Every canvas opened before, and whether its folders are still
    /// there. Before the app kept any, each recent repo is one.
    fn load_recent(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move {
            let kept = canvases::file().and_then(|f| canvases::read(&f));
            let list = match kept {
                Some(list) => list,
                None => api::repo::recent(&server)?
                    .into_iter()
                    .map(|p| vec![p])
                    .collect(),
            };
            anyhow::Ok(
                list.into_iter()
                    .map(|repos| {
                        let gone = repos.iter().any(|p| !std::path::Path::new(p).is_dir());
                        Recent::canvas(repos, gone)
                    })
                    .collect::<Vec<_>>(),
            )
        });
        cx.spawn(async move |this, cx| {
            let recent = work.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.recent = recent;
                this.refresh(cx);
            });
        })
        .detach();
    }

    /// Lists the folder at `path`. `keep_query` keeps what was typed to
    /// find a repo; going into a folder clears it.
    fn go(&mut self, path: String, keep_query: bool, window: &mut Window, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::picker::browse(&server, &path) });
        cx.spawn_in(window, async move |this, cx| {
            let listed = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match listed {
                    Ok(list) => {
                        let path = list.path.clone();
                        this.typed.update(cx, |t, cx| t.set_value(path, window, cx));
                        this.folder = Some(list);
                        this.error = None;
                        this.list.scroll_to_item(0, ScrollStrategy::Top);
                        if !keep_query {
                            this.query.update(cx, |q, cx| q.set_value("", window, cx));
                            this.at = None;
                        }
                    }
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.folder.as_ref().and_then(|f| f.parent.clone()) {
            self.go(parent, false, window, cx);
        }
    }

    /// ↓ or ↑ in the field that finds a repo. In the folder's path they
    /// do what they do in any field.
    fn arrow(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let typing = |field: &Entity<InputState>| field.focus_handle(cx).is_focused(window);
        if typing(&self.query) {
            self.at = rows::step(self.at, down, self.rows.len());
            self.refresh(cx);
            cx.stop_propagation();
        }
    }

    /// Enter in the field: opens the row the arrows are on, or goes into
    /// it.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = rows::at(self.at, self.rows.len()).and_then(|i| self.rows.get(i)) else {
            return;
        };
        let (path, repo) = (row.path.clone(), row.repo);
        if row.gone {
            self.show_note(gone_note(row), cx);
        } else if repo {
            self.choose(path, window, cx);
        } else {
            self.go(path, false, window, cx);
        }
    }

    /// A click on a repo: picks it, adds it, or picks a run, as `e`'s
    /// keys say.
    fn pick(&mut self, path: &str, e: &ClickEvent, cx: &mut Context<Self>) {
        let keys = e.modifiers();
        let add = keys.control || keys.platform;
        let repos: Vec<String> = (0..self.rows.len())
            .filter_map(|i| self.rows.get(i))
            .filter(|r| r.repo && !r.gone)
            .map(|r| r.path.clone())
            .collect();
        self.picks.click(path, add, keys.shift, &repos);
        self.note = None;
        cx.notify();
    }

    /// A canvas with several repos is a workspace: picking adds to it.
    fn workspace(&self) -> bool {
        self.current.len() > 1
    }

    /// Enter or a double-click on a repo or a recent canvas: opens it as
    /// the picker prefers, or adds it to a workspace.
    fn choose(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let repos = rows::repos_in(&[path]);
        if !self.workspace() {
            self.open(repos, self.prefer, window, cx);
        } else {
            let to_add = rows::to_add(&repos, &self.current);
            if !to_add.is_empty() {
                self.open(to_add, How::Add, window, cx);
            }
        }
    }

    /// Checks `paths` can open, then hands them to the window. If one
    /// can't, the picker stays and says why.
    fn open(&mut self, paths: Vec<String>, how: How, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.is_some() || paths.is_empty() {
            return;
        }
        let server = self.server.clone();
        let asked = paths.clone();
        let work =
            cx.background_spawn(
                async move { asked.iter().try_for_each(|path| check(&server, path)) },
            );
        let path = paths;
        self.opening = Some(path.clone());
        self.note = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let checked = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.opening = None;
                match checked {
                    Ok(()) => {
                        let on_open = this.on_open.clone();
                        cx.defer_in(window, move |_, window, cx| on_open(path, how, window, cx));
                    }
                    Err(note) => this.note = Some(note),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_picked(&mut self, how: How, window: &mut Window, cx: &mut Context<Self>) {
        let paths = match how {
            How::Add => rows::to_add(&self.picks.picked, &self.current),
            _ => rows::repos_in(&self.picks.picked),
        };
        self.open(paths, how, window, cx);
    }

    /// Whether every repo of `path`, a repo's path or a canvas's key, is
    /// on the canvas now.
    fn is_current(&self, path: &str) -> bool {
        rows::repos_in(&[path.to_string()])
            .iter()
            .all(|p| self.current.iter().any(|c| rows::norm(c) == rows::norm(p)))
    }

    /// The right-click menu of a row: open a repo here, in a new tab or
    /// on this canvas, or go into a folder; copy its path; take a recent
    /// one off the list.
    fn row_menu(
        &self,
        row: &Row,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let this = cx.entity().downgrade();
        let path = row.path.clone();
        let several = row.repos.len() > 1;
        let (repo, gone, recent) = (row.repo, row.gone, row.place == Place::Recent);
        let (workspace, current) = (self.workspace(), self.is_current(&row.path));
        // A start tab has no canvas to add to.
        let canvas = !self.current.is_empty();
        move |menu, _, _| {
            let item =
                |label: &'static str,
                 f: fn(&mut Picker, String, &mut Window, &mut Context<Picker>)| {
                    let (this, path) = (this.clone(), path.clone());
                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        let _ = this.update(cx, |p, cx| f(p, path.clone(), window, cx));
                    })
                };
            let mut menu = menu;
            if !repo {
                menu = menu.item(item("Go into it", |p, path, w, cx| {
                    p.go(path, false, w, cx)
                }));
            } else if !gone && !current {
                if !workspace {
                    menu = menu.item(item("Open here", |p, path, w, cx| {
                        p.open(rows::repos_in(&[path]), How::Here, w, cx)
                    }));
                }
                menu = menu.item(item("Open in new tab", |p, path, w, cx| {
                    p.open(rows::repos_in(&[path]), How::NewTab, w, cx)
                }));
                if canvas {
                    menu = menu.item(item("Add to this canvas", |p, path, w, cx| {
                        let to_add = rows::to_add(&[path], &p.current);
                        p.open(to_add, How::Add, w, cx)
                    }));
                }
            }
            if !menu.is_empty() {
                menu = menu.separator();
            }
            let copy = if several { "Copy paths" } else { "Copy path" };
            menu = menu.item(crate::right_click::copy(copy, path.clone()));
            match recent {
                true => menu.item(item("Remove from recent", |p, path, _, cx| {
                    p.forget(path, cx)
                })),
                false => menu,
            }
        }
    }

    /// Takes the canvas `key` off the recent list, and lists it again.
    fn forget(&mut self, key: String, cx: &mut Context<Self>) {
        let repos = rows::repos_in(&[key]);
        let work = cx.background_spawn(async move { canvases::forget(&repos) });
        cx.spawn(async move |this, cx| {
            if let Err(e) = work.await {
                kopling_log::warn!("couldn't take the canvas off the recent list: {e:#}");
            }
            let _ = this.update(cx, |this, cx| this.load_recent(cx));
        })
        .detach();
    }

    /// The row at `i` in the order the arrows go, drawn.
    fn row(&self, i: usize, row: &Row, pal: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lit = rows::at(self.at, self.rows.len()) == Some(i);
        let picked = row.repo && self.picks.has(&row.path);
        if row.gone {
            return self.gone_row(i, row, lit, pal, cx);
        }
        // A folder that isn't a repo ends in `/`.
        let shown = match (row.repo, row.place) {
            (false, _) => format!("{}/", row.name),
            (true, Place::Here) => format!("{} (this folder)", row.name),
            (true, _) => row.name.clone(),
        };
        let name = marked(&shown, &row.hits, pal);
        let path = row.path.clone();
        let el = div()
            .id(("row", i))
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x_2()
            .px(px(10.0))
            .py(px(6.0))
            .line_height(px(20.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(transparent_black())
            .text_size(px(14.0))
            .cursor_pointer()
            .hover(move |el| el.bg(pal.surface_2))
            .when(lit || picked, |el| el.bg(pal.surface_2))
            .when(picked, |el| el.border_color(pal.accent))
            .when(lit && !picked, |el| el.border_color(pal.border));
        let el = if row.repo {
            el.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text)
                    .child(name),
            )
            .when(self.is_current(&row.path), |el| {
                el.child(
                    div()
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .bg(pal.added_bg)
                        .text_color(pal.added)
                        .text_size(px(12.0))
                        .child("open now"),
                )
            })
            .when(row.place == Place::Recent, |el| {
                el.child(path_line(&row.repos, pal, cx))
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                // On a start tab a plain click opens it, as a browser's
                // new tab does. Ctrl (or Cmd) and Shift still pick.
                let keys = e.modifiers();
                let plain = !(keys.control || keys.platform || keys.shift);
                this.pick(&path, e, cx);
                if e.click_count() == 2 || (this.click_opens && plain) {
                    this.choose(path.clone(), window, cx);
                }
            }))
        } else {
            el.child(div().text_color(pal.muted).child(name)).on_click(
                cx.listener(move |this, _, window, cx| this.go(path.clone(), false, window, cx)),
            )
        };
        let menu = self.row_menu(row, cx);
        spot(el.context_menu(menu), format!("row:{i}")).into_any_element()
    }

    /// A recent repo whose folder is gone: greyed, with why. A click
    /// says so, and it doesn't open.
    fn gone_row(
        &self,
        i: usize,
        row: &Row,
        lit: bool,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let note = gone_note(row);
        let el = div()
            .id(("row", i))
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x_2()
            .px(px(10.0))
            .py(px(6.0))
            .line_height(px(20.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(transparent_black())
            .when(lit, |el| el.border_color(pal.border))
            .text_size(px(14.0))
            .opacity(0.55)
            .child(
                div()
                    .text_color(pal.muted)
                    .line_through()
                    .child(marked(&row.name, &row.hits, pal)),
            )
            .child(
                div()
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .bg(pal.surface_2)
                    .text_color(pal.muted)
                    .text_size(px(12.0))
                    .child("Folder is gone"),
            )
            .child(path_line(&row.repos, pal, cx))
            .tooltip(crate::widgets::note("This folder was moved or deleted", ""))
            .on_click(cx.listener(move |this, _, _, cx| this.show_note(note.clone(), cx)));
        let menu = self.row_menu(row, cx);
        spot(el.context_menu(menu), format!("row:{i}")).into_any_element()
    }

    /// The recent rows from `range`, for the list that draws only what
    /// shows.
    fn recent_rows(
        &mut self,
        range: std::ops::Range<usize>,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let shown: Vec<Row> = self.rows.recent
            [range.start.min(self.rows.recent.len())..range.end.min(self.rows.recent.len())]
            .to_vec();
        shown
            .iter()
            .enumerate()
            .map(|(k, row)| {
                div()
                    .h(px(RECENT_ROW))
                    .child(self.row(range.start + k, row, pal, cx))
                    .into_any_element()
            })
            .collect()
    }

    /// The recent canvases: a list that scrolls.
    fn recent(&self, pal: Palette, cx: &mut Context<Self>) -> Option<Div> {
        if self.recent.is_empty() && self.first.is_empty() {
            return None;
        }
        let n = self.rows.recent.len();
        let filtering = !self.query_text(cx).trim().is_empty();
        let head = heading("Recent", pal);
        let empty = (n == 0).then(|| {
            div()
                .px(px(10.0))
                .py(px(6.0))
                .text_color(pal.muted)
                .child(match filtering {
                    true => "No recent canvas matches.",
                    false => "Nothing here matches.",
                })
        });
        let height = (n as f32 * RECENT_ROW).min(RECENT_MAX);
        Some(div().child(head).children(empty).when(n > 0, |el| {
            el.child(
                uniform_list(
                    "recent",
                    n,
                    cx.processor(move |this, range, _, cx| this.recent_rows(range, pal, cx)),
                )
                .track_scroll(&self.recent_list)
                .map(|list| keep_wheel(list, &self.recent_list))
                .h(px(height)),
            )
        }))
    }

    /// The folder's rows from `range`, for the list that draws only what
    /// shows.
    fn folder_rows(
        &mut self,
        range: std::ops::Range<usize>,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let start = self.rows.folder_start();
        let shown: Vec<Row> = self
            .rows
            .in_folder()
            .skip(range.start)
            .take(range.len())
            .cloned()
            .collect();
        shown
            .iter()
            .enumerate()
            .map(|(k, row)| {
                div()
                    .h(px(ROW))
                    .child(self.row(start + range.start + k, row, pal, cx))
                    .into_any_element()
            })
            .collect()
    }

    /// On a start tab: a button to list the folder shown first each
    /// time, or a word that it is.
    fn start_here_button(&self, pal: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.click_opens {
            return None;
        }
        let shown = &self.folder.as_ref()?.path;
        if self.start_dir.as_ref() == Some(shown) {
            return Some(
                div()
                    .flex_none()
                    .self_center()
                    .text_size(px(13.0))
                    .text_color(pal.muted)
                    .child("Starts here")
                    .into_any_element(),
            );
        }
        Some(
            small_button("start-here", "Start here".into(), pal)
                .tooltip(|window, cx| {
                    Tooltip::new("List this folder first on the start page").build(window, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| this.start_here(cx)))
                .into_any_element(),
        )
    }

    fn browse(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let has_parent = self.folder.as_ref().is_some_and(|f| f.parent.is_some());
        let form = div()
            .flex()
            .gap(px(6.0))
            .mb_2()
            .child(
                small_button("up", "↑ Up".into(), pal)
                    .when(!has_parent, |el| el.opacity(0.5))
                    .on_click(cx.listener(|this, _, window, cx| this.up(window, cx))),
            )
            .child(
                field(&self.typed, pal)
                    .flex_1()
                    .min_w_0()
                    .font_family(cx.theme().mono_font_family.clone()),
            )
            .child(small_button("go", "Go".into(), pal).on_click(cx.listener(
                |this, _, window, cx| {
                    let path = this.typed.read(cx).value().to_string();
                    this.go(path, false, window, cx)
                },
            )))
            .children(self.start_here_button(pal, cx));
        let error = self
            .error
            .clone()
            .map(|e| div().mb_2().text_color(pal.removed).child(e));
        let list = self.folder.as_ref().map(|folder| {
            let n = self.rows.in_folder().count();
            let query = !self.query_text(cx).trim().is_empty();
            let empty = if folder.folders.is_empty() && !folder.repo {
                Some("No folders here.")
            } else if query && n == 0 {
                Some("Nothing here matches.")
            } else {
                None
            };
            let height = (n as f32 * ROW).min(LIST_MAX);
            div()
                .p_1()
                .rounded(px(6.0))
                .border_1()
                .border_color(pal.border)
                .children(empty.map(|e| {
                    div()
                        .px(px(10.0))
                        .py(px(6.0))
                        .text_color(pal.muted)
                        .child(e)
                }))
                .when(n > 0, |el| {
                    el.child(
                        uniform_list(
                            "folders",
                            n,
                            cx.processor(move |this, range, _, cx| {
                                this.folder_rows(range, pal, cx)
                            }),
                        )
                        .track_scroll(&self.list)
                        .map(|list| keep_wheel(list, &self.list))
                        .h(px(height)),
                    )
                })
        });
        div()
            .child(heading("Browse", pal))
            .child(form)
            .children(error)
            .children(list)
    }

    fn footer(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let picked = &self.picks.picked;
        let none = picked.is_empty();
        let many = rows::repos_in(picked).len() > 1;
        let busy = self.opening.is_some();
        let tab = !self.current.is_empty();
        let to_add = rows::to_add(picked, &self.current);
        let note = match (&self.opening, &self.note) {
            (Some(paths), _) => div()
                .text_color(pal.muted)
                .child(format!("Opening {}…", paths.join(", "))),
            (None, Some(note)) => div().text_color(pal.removed).child(note.clone()),
            (None, None) => div().text_color(pal.muted).child(rows::picked_note(picked)),
        };
        let here: SharedString = match (tab, many) {
            (true, true) => "Open here together".into(),
            (true, false) => "Open here".into(),
            (false, true) => "Open together".into(),
            (false, false) => "Open".into(),
        };
        let new_tab: SharedString = match many {
            true => "Open together in new tab".into(),
            false => "Open in new tab".into(),
        };
        // A workspace adds what is picked; else Open here is the main
        // button, or Open in new tab when the picker came from **+**.
        let (primary, others) = if self.workspace() {
            let add = (
                How::Add,
                "Add to this canvas".into(),
                "add-here",
                to_add.is_empty(),
            );
            (add, vec![(How::NewTab, new_tab, "open-new-tab", none)])
        } else {
            let here = (How::Here, here, "open-here", none);
            let new_tab = (How::NewTab, new_tab, "open-new-tab", none);
            let add = (
                How::Add,
                "Add to this canvas".into(),
                "add-here",
                to_add.is_empty(),
            );
            match (self.prefer, tab) {
                (How::NewTab, true) => (new_tab, vec![add, here]),
                (_, true) => (here, vec![new_tab, add]),
                // With no tab yet, there is no canvas to add to. A start
                // tab fills with what opens.
                (_, false) if many && !self.click_opens => (here, vec![new_tab]),
                (_, false) => (here, vec![]),
            }
        };
        let action = move |how: How| {
            move |this: &mut Self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                this.open_picked(how, window, cx)
            }
        };
        // The note on a line of its own, when it says something, so the
        // buttons keep to one row.
        let has_note = busy || self.note.is_some() || !none;
        let buttons = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap_2()
            .when(!none, |el| {
                el.child(
                    small_button("clear", "Clear".into(), pal).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.picks.picked.clear();
                            cx.notify();
                        },
                    )),
                )
            })
            .children(others.into_iter().map(|(how, label, name, off)| {
                small_button(name, label, pal)
                    .when(off || busy, |el| el.opacity(0.5))
                    .on_click(cx.listener(action(how)))
            }))
            .child(spot(
                div()
                    .id(primary.2)
                    .px(px(14.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(pal.accent)
                    .bg(pal.accent)
                    .text_color(pal.surface)
                    .cursor_pointer()
                    .when(primary.3 || busy, |el| el.opacity(0.5))
                    .child(primary.1)
                    .on_click(cx.listener(action(primary.0))),
                primary.2,
            ));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(pal.border)
            .when(has_note, |el| {
                el.child(
                    note.min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(12.0))
                        .font_family(cx.theme().mono_font_family.clone()),
                )
            })
            .child(buttons)
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let recent = self.recent(pal, cx);
        let body = div()
            .id("picker-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .pb_2()
            .child(field(&self.query, pal).mt_2())
            .children(recent)
            .child(self.browse(pal, cx));
        div()
            .key_context("RepoPicker")
            .flex()
            .flex_col()
            .min_h_0()
            .text_size(px(14.0))
            .text_color(pal.text)
            // The arrows move through the rows, not the cursor in the
            // field: taken before the field sees them.
            .capture_action(
                cx.listener(|this, _: &MoveDown, window, cx| this.arrow(true, window, cx)),
            )
            .capture_action(
                cx.listener(|this, _: &MoveUp, window, cx| this.arrow(false, window, cx)),
            )
            // Esc in the field clears it, before it closes anything.
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                let query = this.query.clone();
                let on = query.focus_handle(cx).is_focused(window);
                if on && !query.read(cx).value().is_empty() {
                    query.update(cx, |q, cx| q.set_value("", window, cx));
                    this.at = None;
                    this.refresh(cx);
                    cx.stop_propagation();
                }
            }))
            .child(body)
            .child(self.footer(pal, cx))
    }
}

/// Why a recent canvas with a folder that is gone can't open.
fn gone_note(row: &Row) -> String {
    let gone = row
        .repos
        .iter()
        .find(|p| !std::path::Path::new(p).is_dir())
        .unwrap_or(&row.path);
    rows::why_not(gone, None, "")
}

/// A recent canvas's repo paths, under its name, cut short with … when
/// long.
fn path_line(repos: &[String], pal: Palette, cx: &App) -> Div {
    div()
        .w_full()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_color(pal.muted)
        .text_size(px(12.0))
        .font_family(cx.theme().mono_font_family.clone())
        .child(repos.join(", "))
}

/// A section's title, like Recent or Browse.
fn heading(title: &'static str, pal: Palette) -> Div {
    div()
        .mt_3()
        .mb(px(6.0))
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(pal.muted)
        .child(title)
}

/// A text field, in its box.
fn field(state: &Entity<InputState>, pal: Palette) -> Div {
    div()
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.bg)
        .px_1()
        .child(Input::new(state).appearance(false))
}

/// A plain button.
fn small_button(name: &'static str, label: SharedString, pal: Palette) -> Stateful<Div> {
    spot(
        div()
            .id(name)
            .flex_none()
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_color(pal.text)
            .cursor_pointer()
            .hover(move |el| el.border_color(pal.accent))
            .child(label),
        name,
    )
}

/// `text` with the letters at `hits` in the accent color.
fn marked(text: &str, hits: &[usize], pal: Palette) -> StyledText {
    let lit = HighlightStyle {
        color: Some(pal.accent),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let spans = spans(text, hits)
        .into_iter()
        .map(|r| (r, lit))
        .collect::<Vec<_>>();
    StyledText::new(text.to_string()).with_highlights(spans)
}
