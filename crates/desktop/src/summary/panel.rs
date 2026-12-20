//! The Summary panel, on **S**: the summary an agent wrote of the
//! changes, with links to the files, the files it flags and why, and the
//! changed files it never names. The flags are a checklist. Write a
//! summary sits on top, when the server can ask a model, with a moving
//! bar and a clock while it writes. Remove… takes a summary away.
//!
//! Under each repo's summary, with a terminal kopling knows: comments on the
//! whole change, sent to the summary's agent, and its answers.
//!
//! - [`body`]: file links, step notes, who wrote it, and the markdown.
//! - [`summary`]: one summary, with its flags.
//! - [`sections`]: a repo's section, Ask…, and the pull request card.
//! - [`talk`]: comments on the whole change.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::checklist::{self, Checklist};
use super::data::{self, Level, View};
use super::links::{self, Lines};
use super::steps::{self, TabStep};
use super::writing::{self, Ask};
use super::{Part, Removal};
use crate::comments::time;
use crate::diff::DiffPanel;
use crate::diff::links::{Jump, file_name, folder_hints};
use crate::github::data::ReviewInfo;
use crate::repo::model::Model;
use crate::text::select::{self, Place, Selectable};
use crate::text::{self, Block, Style};
use crate::theme::Palette;
use crate::widgets::{panel_header, spot};

mod body;
mod sections;
mod summary;
mod talk;

/// What a link in the text goes to.
#[derive(Clone)]
enum Target {
    /// A changed file, by canvas path, at lines when it names some.
    File(String, Option<Lines>),
    /// A web page.
    Web(String),
}

/// What the panel shows: when it changes, the panel draws again.
#[derive(Clone, PartialEq)]
struct Shows {
    version: usize,
    selected: Option<String>,
    asks: HashMap<String, Ask>,
    removals: HashMap<String, Removal>,
    repos: Vec<(String, String, Option<crate::graph::DiffRange>)>,
    /// Each repo's pull request, as GitHub last told it.
    pulls: Vec<Option<ReviewInfo>>,
    graph: usize,
    /// The comments and the agents, which the talk under it shows.
    comments: usize,
    agents_on: bool,
    /// The picked step, and the reviewed marks its rows count.
    picked: Option<String>,
    reviewed: u64,
}

impl Shows {
    fn of(m: &Model) -> Shows {
        let s = &m.summary;
        Shows {
            version: s.version,
            selected: m.selected.clone(),
            asks: s.asks.clone(),
            removals: s.removals.clone(),
            repos: m
                .repos
                .iter()
                .map(|r| (r.path.clone(), r.key.clone(), r.range.clone()))
                .collect(),
            pulls: m
                .repos
                .iter()
                .map(|r| m.pull_request_info(&r.path).cloned())
                .collect(),
            graph: m.graph.as_ref().map_or(0, |g| Arc::as_ptr(g) as usize),
            comments: m.comments.version,
            agents_on: m.agents.on(),
            picked: m.picked_step().map(|s| s.id.clone()),
            reviewed: m.reading.stamp,
        }
    }
}

/// What the panel needs of the model while it draws.
struct Known {
    /// The changed files, by canvas path.
    files: HashSet<String>,
    selected: Option<String>,
    /// The changed files in reading order, and the reviewed ones.
    order: Arc<Vec<String>>,
    reviewed: HashSet<String>,
    /// The summaries' steps, and the picked one's id.
    steps: Rc<Vec<TabStep>>,
    picked: Option<String>,
    /// Where each step's notes show now, by step id: `None` for a note
    /// whose line is gone from the diff.
    placed: HashMap<String, Vec<Option<u32>>>,
}

impl Known {
    fn of(m: &Model) -> Known {
        Known {
            files: m
                .graph
                .iter()
                .flat_map(|g| g.files.iter().map(|f| f.path().to_string()))
                .collect(),
            selected: m.selected.clone(),
            order: m.reading.order.clone(),
            reviewed: m.reviewed_set().clone(),
            steps: m.summary.steps.clone(),
            picked: m.picked_step().map(|s| s.id.clone()),
            placed: m
                .summary
                .steps
                .iter()
                .map(|s| {
                    let placed = s
                        .notes
                        .iter()
                        .map(|n| steps::place(n, s.stale, m.file(&n.path).map(|f| f.as_ref())))
                        .collect();
                    (s.id.clone(), placed)
                })
                .collect(),
        }
    }
}

pub struct SummaryPanel {
    model: Entity<Model>,
    diff: WeakEntity<DiffPanel>,
    shows: Option<Shows>,
    /// What you write about the whole change, by repo.
    talk: HashMap<String, Talk>,
    /// When the panel first saw each send being answered, by its id.
    talk_since: std::cell::RefCell<HashMap<u64, std::time::Instant>>,
    /// The link under the mouse in the text: its block, and which link.
    hover: Option<(usize, usize)>,
    /// The body's scroll, to bring the picked step into view.
    scroll: ScrollHandle,
    /// Where the picked step's row was last drawn.
    picked_row: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The step that was picked when the panel last drew.
    last_picked: Option<String>,
    /// The repos whose pull request card shows its description.
    pr_open: HashSet<String>,
    _model: Subscription,
}

impl SummaryPanel {
    pub fn new(model: Entity<Model>, diff: WeakEntity<DiffPanel>, cx: &mut Context<Self>) -> Self {
        model.update(cx, |m, cx| m.start_summary(cx));
        let observe = cx.observe(&model, |this: &mut Self, model, cx| {
            let now = Shows::of(model.read(cx));
            if this.shows.as_ref() != Some(&now) {
                this.shows = Some(now);
                cx.notify();
            }
        });
        SummaryPanel {
            model,
            diff,
            shows: None,
            talk: HashMap::new(),
            talk_since: Default::default(),
            hover: None,
            scroll: ScrollHandle::new(),
            picked_row: Rc::default(),
            last_picked: None,
            pr_open: HashSet::new(),
            _model: observe,
        }
    }

    /// Opens a file: at its lines, flashed, when the link names some.
    fn open(&mut self, path: String, lines: Option<Lines>, cx: &mut Context<Self>) {
        // While stepping, the file may come in a later commit: show the
        // whole range, at the lines once the file shows there.
        if self.model.read(cx).stepping() {
            if let Some(lines) = lines {
                let jump = Jump {
                    path: path.clone(),
                    lines: links::line_list(lines, links::MAX_LINES),
                    side: None,
                };
                let _ = self.diff.update(cx, |d, cx| d.open_when_shown(jump, cx));
            }
            self.model.update(cx, |m, cx| m.leave_step_for(path, cx));
            return;
        }
        match lines {
            Some(lines) => {
                let jump = Jump {
                    path,
                    lines: links::line_list(lines, links::MAX_LINES),
                    side: None,
                };
                let _ = self.diff.update(cx, |d, cx| d.jump_to(jump, cx));
            }
            None => self.model.update(cx, |m, cx| m.select(Some(path), cx)),
        }
    }

    fn light(&self, path: Option<String>, cx: &mut Context<Self>) {
        self.model
            .update(cx, |m, cx| m.light_summary_link(path, cx));
    }
}

/// A spot's and an element's name for a repo's part, so each repo's
/// differ: "" with one repo, ":api" with several.
fn name_suffix(key: &str) -> String {
    if key.is_empty() {
        String::new()
    } else {
        format!(":{key}")
    }
}

/// A flag's box: ticked, or not.
fn check_box(done: bool, pal: Palette) -> Div {
    div()
        .flex_none()
        .mt(px(3.0))
        .size(px(14.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.0))
        .border_1()
        .text_size(px(11.0))
        .when(done, |el| {
            el.bg(pal.accent)
                .border_color(pal.accent)
                .text_color(pal.surface)
                .child("✓")
        })
        .when(!done, |el| el.border_color(pal.muted).bg(pal.surface))
}

/// Where the new summary will show, while the model writes it: lines
/// that shimmer.
fn skeleton(suffix: &str, pal: Palette) -> Div {
    let (low, high) = (pal.surface_2, pal.border);
    div().flex().flex_col().gap(px(8.0)).px_4().py_1().children(
        [0.92, 0.78, 0.85, 0.40]
            .into_iter()
            .enumerate()
            .map(|(i, w)| {
                div()
                    .h(px(10.0))
                    .w(relative(w))
                    .rounded(px(4.0))
                    .bg(low)
                    .with_animation(
                        SharedString::from(format!("summary-skeleton{suffix}:{i}")),
                        Animation::new(std::time::Duration::from_millis(1400))
                            .repeat()
                            .with_easing(pulsating_between(0.0, 1.0)),
                        move |el, t| el.bg(low.blend(high.opacity(t))),
                    )
            }),
    )
}

fn small_button(name: impl Into<String>, label: &'static str, pal: Palette) -> Stateful<Div> {
    let name: String = name.into();
    spot(
        div()
            .id(SharedString::from(name.clone()))
            .flex()
            .flex_none()
            .items_center()
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_color(pal.text)
            .text_size(px(13.0))
            .cursor_pointer()
            .hover(|el| el.border_color(pal.accent))
            .child(label),
        name,
    )
}

/// A block's words, their runs, and where its links go.
type Rich = (String, Vec<TextRun>, Vec<(Range<usize>, Target)>);

impl Render for SummaryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let model = self.model.clone();
        let header = panel_header(
            "close-summary",
            "Summary",
            pal,
            Box::new(move |_, cx| model.update(cx, |m, cx| m.toggle_summary(cx))),
        );
        let (parts, can_ask, several) = {
            let m = self.model.read(cx);
            (m.summary_parts(), m.agents.on(), m.several())
        };
        let known = Known::of(self.model.read(cx));
        // A newly picked step comes into view, once its row is drawn.
        if known.picked != self.last_picked {
            self.last_picked = known.picked.clone();
            self.picked_row.set(None);
            if known.picked.is_some() {
                let (scroll, row) = (self.scroll.clone(), self.picked_row.clone());
                window.on_next_frame(move |window, _| {
                    let Some(row) = row.get() else { return };
                    let view = scroll.bounds();
                    let offset = scroll.offset();
                    if let Some(y) = steps::reveal(
                        (view.top().as_f32(), view.bottom().as_f32()),
                        (row.top().as_f32(), row.bottom().as_f32()),
                        offset.y.as_f32(),
                    ) {
                        scroll.set_offset(point(offset.x, px(y)));
                        window.refresh();
                    }
                });
            }
        }
        // The one repo's button on top. With several, each repo's is
        // beside its name.
        let toolbar = (can_ask && !several && !parts.is_empty()).then(|| {
            let again = parts[0].view.is_some();
            div()
                .px_4()
                .pb_3()
                .mb_3()
                .border_b_1()
                .border_color(pal.border)
                .child(self.ask(&parts[0].repo, false, again, "", pal, window, cx))
        });
        let talks = can_ask;
        let sections: Vec<Div> = parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                let talk = talks.then(|| self.talk(&part.repo, pal, window, cx));
                self.section(part, several, can_ask, pal, &known, window, cx)
                    .children(talk)
                    .when(i > 0, |el| {
                        el.mt_4().pt_3().border_t_1().border_color(pal.border)
                    })
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.surface)
            .text_color(pal.text)
            .child(header)
            .child(
                div()
                    .id("summary-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .py_3()
                    .children(toolbar)
                    .children(sections)
                    // On a file's link: that file's menu. Elsewhere none.
                    .context_menu({
                        let model = self.model.clone();
                        move |menu, _, cx| match model.read(cx).summary.lit.clone() {
                            Some(path) => crate::right_click::file_menu(menu, &model, &path, cx),
                            None => menu,
                        }
                    }),
            )
    }
}

/// The box to write about the whole change, for one repo.
struct Talk {
    input: Entity<gpui_kit::component::input::TextareaState>,
    sending: bool,
    error: Option<String>,
}
