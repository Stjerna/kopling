//! Step through a range's commits: the bar under the top bar, when the
//! range has more than one. Step k shows the range from its start up to
//! the end of commit k, so the canvas grows the way it was built, and the
//! files a step touched glow.
//!
//! - [`logic`]: where a step goes (no GPUI).
//! - Here: the tab's steps, the loads, the keys **[** and **]**, the bar.
//!
//! While stepping, live loads wait (`Model::follow_latest`), line
//! comments are off, and only the quick graph loads.

pub mod logic;

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::api::steps::Commit;
use crate::comments::time;
use crate::graph::{DiffRange, Graph};
use crate::keys::{self, NextCommit, PreviousCommit};
use crate::live::news;
use crate::repo::model::Model;
use crate::text;
use crate::theme::Palette;
use crate::widgets::spot;

/// The tab's steps, in `Model::steps`.
#[derive(Default)]
pub struct State {
    /// The range's commits, oldest first.
    pub commits: Arc<Vec<Commit>>,
    /// The commit the canvas shows up to, or `None` for the whole range.
    pub step: Option<usize>,
    /// **Only this commit**: a step shows only that commit's own
    /// changes, not the range up to it. Kept for the next range.
    pub alone: bool,
    /// The range `commits` are of.
    range: Option<DiffRange>,
    /// Reads the commits.
    reading: Option<Task<()>>,
    /// A step was asked for: its load glows what changed.
    pending: bool,
    /// The slider, with more than `MAX_DOTS` commits, and the step it
    /// was made at.
    slider: Option<(Entity<SliderState>, usize, Subscription)>,
}

impl State {
    /// Forgets the steps, for a new range.
    /// A step was asked for, and its load runs: it is quiet.
    pub(crate) fn stepped(&self) -> bool {
        self.pending
    }

    pub fn reset(&mut self) {
        *self = State {
            alone: self.alone,
            ..State::default()
        };
    }
}

impl Model {
    /// Whether the canvas shows one step, not the whole range.
    pub fn stepping(&self) -> bool {
        self.steps.step.is_some()
    }

    /// The id of the commit loads stop at, when stepping.
    pub fn step_id(&self) -> Option<String> {
        let s = &self.steps;
        Some(s.commits.get(s.step?)?.id.clone())
    }

    /// The commit loads stop at, when stepping, and whether they show
    /// only its own changes.
    pub fn step_load(&self) -> Option<(String, bool)> {
        Some((self.step_id()?, self.steps.alone))
    }

    /// **Only this commit**: shows only each commit's own changes, or
    /// the range up to it. With no commit picked yet, it starts at the
    /// first one.
    pub fn toggle_alone(&mut self, cx: &mut Context<Self>) {
        self.steps.alone = !self.steps.alone;
        if self.steps.alone && self.steps.step.is_none() {
            self.go_step(Some(0), cx);
        } else if self.stepping() {
            self.reload(cx);
        } else {
            cx.notify();
        }
    }

    /// Shows the range up to commit `next`, or all of it.
    pub fn go_step(&mut self, next: Option<usize>, cx: &mut Context<Self>) {
        if next.is_some_and(|i| i >= self.steps.commits.len()) || next == self.steps.step {
            return;
        }
        self.steps.step = next;
        self.steps.pending = true;
        self.sync_slider(cx);
        self.reload(cx);
    }

    /// The next commit: **]**, ▶.
    pub fn next_commit(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = logic::next(self.steps.step, self.steps.commits.len()) {
            self.go_step(Some(i), cx);
        }
    }

    /// The commit before: **[**, ◀.
    pub fn previous_commit(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = logic::previous(self.steps.step, self.steps.commits.len()) {
            self.go_step(Some(i), cx);
        }
    }

    /// Back to the whole range, with `path` selected: comments are off
    /// while stepping, so a click on one shows it in the whole range.
    pub fn leave_step_for(&mut self, path: String, cx: &mut Context<Self>) {
        self.go_step(None, cx);
        self.select(Some(path), cx);
    }

    /// Reads the range's commits again, off the main thread. A step
    /// stays on its commit, or goes back to the whole range when its
    /// commit is gone.
    pub fn refresh_steps(&mut self, cx: &mut Context<Self>) {
        if let Some(range) = self.repo().range.clone() {
            self.read_commits(range, cx);
        }
    }

    /// Reads the commits of `range`, which shows once they come.
    fn read_commits(&mut self, range: DiffRange, cx: &mut Context<Self>) {
        // Commits in different repos don't line up: no steps with several.
        if self.several() {
            self.steps.commits = Arc::default();
            return;
        }
        let server = self.server.clone();
        let path = self.repo().path.clone();
        let asked = range.clone();
        let work = cx.background_spawn(async move { api::steps::commits(&server, &path, &asked) });
        self.steps.reading = Some(cx.spawn(async move |this, cx| {
            let commits = work.await.unwrap_or_default();
            let _ = this.update(cx, |m, cx| {
                m.steps.reading = None;
                if m.repo().range.as_ref() != Some(&range) {
                    return;
                }
                let at = m.step_id();
                m.steps.range = Some(range);
                m.steps.commits = Arc::new(commits);
                match at {
                    Some(id) => match logic::find(&m.steps.commits, &id) {
                        Some(i) => m.steps.step = Some(i),
                        None => {
                            m.steps.step = None;
                            m.steps.pending = true;
                            m.reload(cx);
                        }
                    },
                    None => m.steps.step = None,
                }
                m.steps.slider = None;
                m.sync_slider(cx);
                cx.notify();
            });
        }));
    }

    /// Makes the slider anew when the step moved by other means, so it
    /// shows it. A drag moves it itself.
    fn sync_slider(&mut self, cx: &mut Context<Self>) {
        let count = self.steps.commits.len();
        if count <= logic::MAX_DOTS {
            self.steps.slider = None;
            return;
        }
        let at = self.steps.step.unwrap_or(count - 1);
        if self.steps.slider.as_ref().is_some_and(|s| s.1 == at) {
            return;
        }
        let state = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max((count - 1) as f32)
                .step(1.0)
                .default_value(at as f32)
        });
        let sub = cx.subscribe(&state, |m, _, e: &SliderEvent, cx| {
            let SliderEvent::Change(value) = e else {
                return;
            };
            let i = logic::slider_step(value.start(), m.steps.commits.len());
            if let Some(s) = &mut m.steps.slider {
                s.1 = i;
            }
            m.go_step(Some(i), cx);
        });
        self.steps.slider = Some((state, at, sub));
    }
}

/// Called by `Model::loaded` with what a load brought, before it shows.
/// A new range reads its commits; a step's load makes the files it
/// touched glow, and fits the canvas unless a card is selected.
pub fn loaded(m: &mut Model, range: &DiffRange, graph: &Graph, cx: &mut Context<Model>) {
    if m.steps.range.as_ref() != Some(range) {
        m.steps.reset();
        m.read_commits(range.clone(), cx);
        return;
    }
    if !std::mem::take(&mut m.steps.pending) {
        return;
    }
    if let Some(before) = m.graph.clone() {
        let touched: HashSet<String> = news::changed_paths(&before.files, &graph.files)
            .into_iter()
            .collect();
        m.live.glow(touched);
    }
    if m.selected.is_none() {
        m.filters.refits += 1;
    }
}

/// **]** and **[** (and Shift+N, Shift+P) step through the commits.
pub fn keys<E: InteractiveElement>(el: E, model: &Entity<Model>) -> E {
    el.on_action(keys::on(model, |m, _: &NextCommit, _, cx| {
        m.next_commit(cx)
    }))
    .on_action(keys::on(model, |m, _: &PreviousCommit, _, cx| {
        m.previous_commit(cx)
    }))
}

/// A small button: ◀ or ▶.
fn arrow(
    name: &'static str,
    label: &'static str,
    title: &'static str,
    action: &'static str,
    enabled: bool,
    pal: Palette,
) -> Stateful<Div> {
    spot(
        div()
            .id(name)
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
            .child(label)
            .tooltip(move |window, cx| {
                let note = format!("{title}{}", crate::shortcuts::hint(cx, action));
                Tooltip::new(note).build(window, cx)
            })
            .when(enabled, |el| {
                el.cursor_pointer().hover(|el| el.border_color(pal.accent))
            })
            .when(!enabled, |el| el.opacity(0.5)),
        name,
    )
}

/// The step bar, under the top bar, when the range has more than one
/// commit. Spots: `step-all`, `step-prev`, `step-next`, `step-alone`,
/// `step-dot:N`.
pub fn bar(model: &Entity<Model>, pal: Palette, cx: &App) -> Option<Div> {
    let m = model.read(cx);
    let commits = m.steps.commits.clone();
    if commits.len() < 2 {
        return None;
    }
    let step = m.steps.step;
    let count = commits.len();
    let last = count - 1;
    let on = |f: fn(&mut Model, &mut Context<Model>)| {
        let model = model.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| model.update(cx, f)
    };

    let all = spot(
        div()
            .id("step-all")
            .flex_none()
            .px(px(12.0))
            .py(px(3.0))
            .rounded_full()
            .text_size(px(13.0))
            .cursor_pointer()
            .when(step.is_none(), |el| {
                el.bg(pal.accent.opacity(0.14)).text_color(pal.text)
            })
            .when(step.is_some(), |el| {
                el.text_color(pal.muted).hover(|el| el.text_color(pal.text))
            })
            .child(format!("All {count} commits"))
            .tooltip(|window, cx| Tooltip::new("Show the whole range").build(window, cx))
            .on_click(on(|m, cx| m.go_step(None, cx))),
        "step-all",
    );
    let arrows = div()
        .flex()
        .flex_none()
        .gap(px(6.0))
        .child(
            arrow(
                "step-prev",
                "◀",
                "Previous commit",
                "previous-commit",
                step != Some(0),
                pal,
            )
            .on_click(on(Model::previous_commit)),
        )
        .child(
            arrow(
                "step-next",
                "▶",
                "Next commit",
                "next-commit",
                step != Some(last),
                pal,
            )
            .on_click(on(Model::next_commit)),
        );

    let alone = m.steps.alone;
    let only = spot(
        div()
            .id("step-alone")
            .flex_none()
            .px(px(12.0))
            .py(px(3.0))
            .rounded_full()
            .text_size(px(13.0))
            .cursor_pointer()
            .when(alone, |el| {
                el.bg(pal.accent.opacity(0.14)).text_color(pal.text)
            })
            .when(!alone, |el| {
                el.text_color(pal.muted).hover(|el| el.text_color(pal.text))
            })
            .child("Only this commit")
            .tooltip(move |window, cx| Tooltip::new(logic::alone_title(alone)).build(window, cx))
            .on_click(on(Model::toggle_alone)),
        "step-alone",
    );
    let info = div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_baseline()
        .gap(px(10.0))
        .whitespace_nowrap();
    let info = match step.and_then(|i| Some((i, commits.get(i)?))) {
        Some((i, c)) => {
            let look = text::draw::Look {
                pal,
                mono: cx.theme().mono_font_family.clone(),
                size: px(14.0),
                on_link: None,
            };
            let summary: AnyElement = if c.summary.is_empty() {
                div().child("(no message)").into_any_element()
            } else {
                let line = text::Line {
                    kind: text::LineKind::Text {
                        heading: false,
                        marker: None,
                        hang: false,
                    },
                    spans: text::code_spans(&c.summary),
                };
                text::draw::line(&line, &look).into_any_element()
            };
            info.child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .child(format!("Commit {} of {count}", i + 1)),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(c.short.clone()),
            )
            // The whole message on hover, when it is cut.
            .child(
                div()
                    .id("step-summary")
                    .min_w_0()
                    .overflow_hidden()
                    .tooltip(crate::widgets::note(c.summary.clone(), ""))
                    .child(summary),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(pal.muted)
                    .child(format!("{} · {}", c.author, time::ago(c.time, time::now()))),
            )
        }
        // No hint: the space stays, so the dots keep to the right.
        None => info,
    };

    let pick: AnyElement = match &m.steps.slider {
        Some((state, _, _)) => div()
            .flex_none()
            .w(px(200.0))
            .child(Slider::new(state))
            .into_any_element(),
        None if count <= logic::MAX_DOTS => div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .children(commits.iter().enumerate().map(|(i, c)| {
                let look = logic::dot(i, step, m.steps.alone);
                let model = model.clone();
                let title: SharedString = logic::dot_title(i, c).into();
                spot(
                    div()
                        .id(("step-dot", i))
                        .relative()
                        .flex_none()
                        .size(px(12.0))
                        .rounded_full()
                        .border_2()
                        .cursor_pointer()
                        .when(look.done, |el| el.bg(pal.accent).border_color(pal.accent))
                        .when(!look.done, |el| {
                            el.border_color(pal.muted)
                                .hover(|el| el.border_color(pal.accent))
                        })
                        // A ring: 3 px around the current dot.
                        .when(look.current, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(-5.0))
                                    .left(px(-5.0))
                                    .size(px(18.0))
                                    .rounded_full()
                                    .bg(pal.accent.opacity(0.35)),
                            )
                        })
                        .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                        .on_click(move |_, _, cx| model.update(cx, |m, cx| m.go_step(Some(i), cx))),
                    format!("step-dot:{i}"),
                )
            }))
            .into_any_element(),
        // The slider is made with the commits: it comes next frame.
        None => div().into_any_element(),
    };

    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.0))
            .px_4()
            .py(px(8.0))
            .min_w_0()
            .bg(pal.surface_2)
            .border_b_1()
            .border_color(pal.border)
            .text_size(px(14.0))
            .text_color(pal.text)
            .child(all)
            .child(arrows)
            .child(only)
            .child(info)
            .child(pick),
    )
}
