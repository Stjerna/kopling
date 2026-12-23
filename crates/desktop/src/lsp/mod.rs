//! Language servers: the second load of the graph, checked by them, and
//! the pill in the top bar that says how the check went.
//!
//! A load first gets the quick graph, from Tree-sitter, and shows it.
//! Then it asks again with `precise=true`, and shows that one when it
//! comes: links a server confirmed are solid, names in the file panel
//! lose their `?`, "Also referenced" shows, and the filters find dead
//! code. A live load asks for the checked graph at once, so the canvas
//! doesn't change twice. While stepping there is no second load: the
//! servers read the files on disk.
//!
//! - [`logic`]: what the pill says (no GPUI).
//! - [`data`]: what `/api/lsp` answers (no GPUI).
//! - [`install`]: installing a missing server from the pill.

pub mod data;
mod install;
pub mod logic;
#[cfg(all(test, feature = "shot"))]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::graph::{DiffRange, Graph, LspState, LspStatus};
use crate::keys::{self, Close};
use crate::repo::model::{Loaded, Model, Source, load};
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::{spot, with_popover};
use logic::Pill;

/// How a load asks for the graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// The quick graph, and the checked one after it, unless stepping.
    Quick,
    /// The checked graph at once, or the quick one if that fails: a live
    /// load. No second load.
    Checked,
    /// The checked graph, after the quick one showed.
    Upgrade,
}

/// The language servers' part of a tab's model.
#[derive(Default)]
pub struct State {
    /// The second load, while it runs.
    checking: Option<Task<()>>,
    /// Why the last check failed.
    pub error: Option<String>,
    /// The pill's list of servers shows.
    pub open: bool,
    /// Installs started from the pill, by language.
    installs: HashMap<String, install::Phase>,
    /// Each running install's poll.
    polls: HashMap<String, Task<()>>,
}

/// Gets the graph as `how` says. A failed checked load falls back to
/// the quick graph.
pub(crate) fn fetch(
    server: &Server,
    repo: &str,
    range: &DiffRange,
    step: Option<(&str, bool)>,
    how: How,
) -> Result<(kopling_canvas::Workspace, Graph)> {
    match how {
        How::Quick => api::graph::graph(server, repo, range, step, false),
        How::Upgrade => api::graph::graph(server, repo, range, step, true),
        How::Checked => api::graph::graph(server, repo, range, step, true)
            .or_else(|_| api::graph::graph(server, repo, range, step, false)),
    }
}

/// Called by `Model::loaded`: starts the second load after a quick one.
pub(crate) fn loaded(m: &mut Model, how: How, cx: &mut Context<Model>) {
    match how {
        How::Quick if !m.stepping() => m.check_links(cx),
        How::Quick => {}
        How::Checked | How::Upgrade => m.lsp.error = None,
    }
}

/// The server's answer when a newer checked load took this one's place.
fn replaced(e: &anyhow::Error) -> bool {
    format!("{e:#}").contains("a newer request replaced this one")
}

impl Model {
    /// How the next load asks for the graph. A check that runs stops: the
    /// new load brings its own.
    pub(crate) fn load_how(&mut self) -> How {
        self.lsp.checking = None;
        let live = self.live.pending && self.graph.is_some();
        if live && !self.stepping() {
            How::Checked
        } else {
            How::Quick
        }
    }

    /// Language servers are checking the links.
    pub fn checking_links(&self) -> bool {
        self.lsp.checking.is_some()
    }

    /// Loads the graph again, checked by language servers, and shows it
    /// if it differs.
    fn check_links(&mut self, cx: &mut Context<Self>) {
        // Each repo on the range that shows now.
        let mut sources = Vec::new();
        for r in &self.repos {
            let Some(range) = r.range.clone() else {
                return;
            };
            sources.push((r.path.clone(), Some(range)));
        }
        let server = self.server.clone();
        let before = self.graph.clone();
        let (options, outside) = (self.options, crate::saved_view::outside(cx));
        let work = cx.background_spawn(async move {
            let loaded = load(&server, &sources, None, options, outside, How::Upgrade)?;
            // The same graph, as with language servers off: nothing to show.
            let same = before.is_some_and(|b| *b == loaded.graph);
            Ok::<_, anyhow::Error>((!same).then_some(loaded))
        });
        self.lsp.checking = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |m, cx| {
                m.lsp.checking = None;
                match result {
                    Ok(Some(loaded)) => m.upgrade(loaded, cx),
                    Ok(None) => m.lsp.error = None,
                    // Another tab asked for it too: its answer will do.
                    Err(e) if replaced(&e) => {}
                    Err(e) => m.lsp.error = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Shows the checked graph. Outside files may have come: the canvas
    /// fits again, unless a file is open.
    fn upgrade(&mut self, loaded: Loaded, cx: &mut Context<Self>) {
        let outside = |m: &Model| m.view.as_ref().map(|v| (v.ghosts.len(), v.servers.len()));
        let was = outside(self);
        self.loaded(loaded, cx);
        if self.selected.is_none() && outside(self) != was {
            self.filters.refits += 1;
        }
    }

    /// Loads the changes again, after a server was installed.
    pub fn recheck_links(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    /// Turns the servers on for the repo at `path`, a pull request's
    /// worktree, and checks the links again.
    pub(crate) fn trust_repo(&mut self, path: String, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::lsp::trust(&server, &path) });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |m, cx| match done {
                Ok(()) => m.recheck_links(cx),
                Err(e) => {
                    m.lsp.error = Some(format!("{e:#}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens the pill's list of servers, or closes it.
    pub fn toggle_lsp(&mut self, cx: &mut Context<Self>) {
        self.lsp.open = !self.lsp.open;
        cx.notify();
    }

    fn close_lsp(&mut self, cx: &mut Context<Self>) {
        if self.lsp.open {
            self.lsp.open = false;
            cx.notify();
        }
    }
}

/// Esc closes the list first, while it shows.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>, cx: &App) -> E {
    if !model.read(cx).lsp.open {
        return el;
    }
    el.on_action(keys::on(model, |m, _: &Close, _, cx| m.close_lsp(cx)))
}

/// The pill in the top bar: how many links, and whether language
/// servers checked them. When they did, a click lists them.
pub fn pill(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<AnyElement> {
    let m = model.read(cx);
    let graph = m.graph.as_ref()?;
    let label = logic::links_label(graph.edges.len());
    let look = Pill::of(m.checking_links(), m.lsp.error.as_deref(), &graph.lsp);
    // The count shows in the note, so the pill stays small.
    let note = format!("{label}. {}", look.note());
    // The dependencies' icon, in the color of how the check went: green
    // when every server checked them, orange when one is missing or
    // failed, grey when none did. A spinner while they check.
    let (color, ground): (Hsla, Option<Hsla>) = match &look {
        Pill::Checking => (pal.muted, Some(pal.surface_2)),
        Pill::Failed(_) => (pal.modified, Some(pal.surface_2)),
        Pill::Plain => (pal.muted, None),
        Pill::Checked { all_ready, .. } => {
            let color = if *all_ready { pal.added } else { pal.modified };
            (color, Some(pal.surface_2))
        }
    };
    let icon = (look != Pill::Checking).then(|| {
        svg()
            .path("icons/network.svg")
            .size(px(15.0))
            .flex_none()
            .text_color(color)
    });
    let opens = matches!(look, Pill::Checked { .. });
    let open = opens && m.lsp.open;
    let toggle = model.clone();
    let body = div()
        .id("lsp")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .px(px(9.0))
        .py(px(4.0))
        .rounded_full()
        .border_1()
        .border_color(pal.border)
        .when_some(ground, |el, bg| el.bg(bg))
        .text_size(px(13.0))
        .text_color(color)
        .whitespace_nowrap()
        .when(look == Pill::Checking, |el| {
            el.child(Spinner::new().with_size(Size::XSmall).color(pal.accent))
        })
        .children(icon)
        .tooltip(move |window, cx| Tooltip::new(note.clone()).build(window, cx))
        .when(opens, |el| {
            el.cursor_pointer()
                .on_click(move |_, _, cx| toggle.update(cx, |m, cx| m.toggle_lsp(cx)))
        });
    let close = model.clone();
    Some(
        with_popover(
            spot(body, "lsp"),
            open.then(|| popover(model, graph, pal, cx)),
            move |cx| close.update(cx, |m, cx| m.close_lsp(cx)),
        )
        .into_any_element(),
    )
}

/// The row of a pull request's worktree, where the servers are off until
/// you turn them on.
fn untrusted_row(model: &Entity<Model>, repo: &Source, pal: Palette) -> Div {
    let request = repo.range.as_ref().and_then(|r| r.change_request());
    let request = request.map(|(host, n)| host.label(n));
    let said = logic::untrusted(request.as_deref());
    let (model, path) = (model.clone(), repo.path.clone());
    let button = install::small(format!("trust:{}", repo.name), "Turn on".into(), false, pal)
        .on_click(move |_, _, cx| model.update(cx, |m, cx| m.trust_repo(path.clone(), cx)));
    bullet(
        status_line(&repo.name, None, &said, true, pal),
        Some(div().flex().child(button)),
        pal,
    )
}

/// One line of the list, with what goes `below` it.
fn bullet(line: StyledText, below: Option<Div>, pal: Palette) -> Div {
    div()
        .flex()
        .gap(px(6.0))
        .child(div().flex_none().text_color(pal.muted).child("•"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(line)
                .children(below),
        )
}

/// The list of servers under the pill.
fn popover(model: &Entity<Model>, graph: &Arc<Graph>, pal: Palette, cx: &App) -> Div {
    let m = model.read(cx);
    let off = |s: &LspStatus| s.state == LspState::Untrusted;
    let untrusted = m
        .repos
        .iter()
        .filter(|r| r.graph.as_ref().is_some_and(|g| g.lsp.iter().any(off)))
        .map(|r| untrusted_row(model, r, pal));
    let rows = graph.lsp.iter().filter(|s| !off(s)).map(|s| {
        let warn = s.state != LspState::Ready;
        let ask = match &s.state {
            LspState::Missing {
                can_install: true, ..
            } => Some(install::Ask {
                language: &s.language,
                hint: install_hint(s),
                status: "not installed.".into(),
                warn: false,
                label: "Install".into(),
            }),
            _ => s.update.as_ref().map(|to| install::Ask {
                language: &s.language,
                hint: "kopling lsp update".into(),
                status: format!("{}.", logic::describe(s)),
                warn,
                label: format!("Update to {to}"),
            }),
        };
        let (said, warn, below) = match ask {
            Some(ask) => {
                let (said, warn, below) = install::row(model, &m.lsp.installs, ask, pal);
                (said, warn, Some(below))
            }
            None => (logic::describe(s), warn, None),
        };
        let line = status_line(&s.language, s.server.as_deref(), &said, warn, pal);
        bullet(line, below, pal)
    });
    div()
        .absolute()
        .top(px(34.0))
        .right_0()
        .w(px(420.0))
        .px_4()
        .py_3()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .shadow_lg()
        .text_size(px(14.0))
        .text_color(pal.text)
        .whitespace_normal()
        // The canvas under it gets no clicks.
        .occlude()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Language servers"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(rows)
                .children(untrusted),
        )
}

/// "**Rust** (rust-analyzer): ready", as one text that wraps.
fn status_line(
    name: &str,
    server: Option<&str>,
    said: &str,
    warn: bool,
    pal: Palette,
) -> StyledText {
    let mut text = name.to_string();
    let mut lit = vec![(
        0..text.len(),
        HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        },
    )];
    if let Some(server) = server {
        let start = text.len();
        text.push_str(&format!(" ({server})"));
        lit.push((start..text.len(), HighlightStyle::color(pal.muted)));
    }
    text.push_str(": ");
    let start = text.len();
    text.push_str(said);
    if warn {
        lit.push((start..text.len(), HighlightStyle::color(pal.modified)));
    }
    StyledText::new(text).with_highlights(lit)
}

/// The command to install a missing server by hand.
fn install_hint(s: &LspStatus) -> String {
    match &s.state {
        LspState::Missing { install, .. } => install.clone(),
        _ => "kopling lsp update".into(),
    }
}
