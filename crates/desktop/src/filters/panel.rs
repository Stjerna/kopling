//! The filter panel on the right: Fade or Hide, then each kind of
//! filter, then what they leave out and Reset.
//!
//! Its body is one `list`, which draws only the rows that show: the
//! folders of a big change can be many.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use kopling_canvas::{Direction, Grouping};

use super::logic::{self, Filters, Focus, NO_SYMBOLS};
use super::{Outcome, USER_STEPS};
use crate::repo::model::Model;
use crate::theme::Palette;
use crate::widgets::{panel_header, spot};

/// Hops away the focus can reach.
const MAX_HOPS: usize = 3;

/// A group of checkboxes, one per value, with **Only** and **All**.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    Links,
    Statuses,
    Changes,
    Kinds,
    Languages,
    Folders,
}

impl Group {
    /// In the panel's order.
    const ALL: [Group; 6] = [
        Group::Links,
        Group::Statuses,
        Group::Changes,
        Group::Kinds,
        Group::Languages,
        Group::Folders,
    ];

    fn title(self) -> &'static str {
        match self {
            Group::Links => "Dependencies",
            Group::Statuses => "Status",
            Group::Changes => "Symbol change",
            Group::Kinds => "Symbol kind",
            Group::Languages => "Language",
            Group::Folders => "Folder",
        }
    }

    /// Its name in `shot` spots, like `status:added`.
    fn key(self) -> &'static str {
        match self {
            Group::Links => "links",
            Group::Statuses => "status",
            Group::Changes => "change",
            Group::Kinds => "kind",
            Group::Languages => "language",
            Group::Folders => "folder",
        }
    }

    /// The values it leaves out.
    pub fn hidden(self, f: &Filters) -> &BTreeSet<String> {
        match self {
            Group::Links => &f.links,
            Group::Statuses => &f.statuses,
            Group::Changes => &f.changes,
            Group::Kinds => &f.kinds,
            Group::Languages => &f.languages,
            Group::Folders => &f.folders,
        }
    }

    fn hidden_mut(self, f: &mut Filters) -> &mut BTreeSet<String> {
        match self {
            Group::Links => &mut f.links,
            Group::Statuses => &mut f.statuses,
            Group::Changes => &mut f.changes,
            Group::Kinds => &mut f.kinds,
            Group::Languages => &mut f.languages,
            Group::Folders => &mut f.folders,
        }
    }

    fn values(self, c: &super::Counts) -> &[(String, usize)] {
        match self {
            Group::Links => &c.links,
            Group::Statuses => &c.statuses,
            Group::Changes => &c.changes,
            Group::Kinds => &c.kinds,
            Group::Languages => &c.languages,
            Group::Folders => &c.folders,
        }
    }

    /// A value as the panel names it.
    pub fn label(self, value: &str) -> String {
        match self {
            Group::Links => match value {
                logic::CALL => "Calls".into(),
                _ => "Other uses".into(),
            },
            Group::Statuses => status_label(value).into(),
            Group::Changes => capital(value),
            Group::Kinds if value == NO_SYMBOLS => "No changed symbols".into(),
            Group::Kinds => capital(value),
            Group::Languages => value.into(),
            Group::Folders if value.is_empty() => "(repo root)".into(),
            Group::Folders => value.into(),
        }
    }

    fn note(self) -> Option<&'static str> {
        (self == Group::Links).then_some("Other uses are types, imports and values.")
    }
}

/// A file status in words.
fn status_label(status: &str) -> &str {
    match status {
        "added" => "Added",
        "modified" => "Modified",
        "deleted" => "Deleted",
        "renamed" => "Renamed",
        "copied" => "Copied",
        "type_changed" => "Type changed",
        other => other,
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The name at the end of a path.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// One switch under **Show**.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShowOption {
    Functions,
    Outside,
    UnchangedLinks,
    Generated,
    Tests,
    Findings,
}

/// What one checkbox under a heading does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Check {
    Show(ShowOption),
    Reviewed,
    CommentOnly,
    DeadCode,
}

/// One row of the panel's body.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    /// Fade or Hide.
    Mode(bool),
    /// A section's title, its **All** when it leaves something out, and
    /// what it does, on hover.
    Heading(&'static str, Option<Group>, Option<&'static str>),
    /// A checkbox with a count.
    Check {
        check: Check,
        label: &'static str,
        title: Option<&'static str>,
        count: usize,
        on: bool,
        disabled: bool,
    },
    /// A value of a group, ticked when shown.
    Choice {
        group: Group,
        value: String,
        count: usize,
        on: bool,
    },
    /// What the focus is on, like "Files near main.rs".
    FocusOn(String),
    Hops(usize),
    /// Focus on the open file, and Stop focus.
    FocusButtons {
        on: Option<String>,
        stop: bool,
    },
    /// Any, 1+, 3+, 10+.
    Steps(usize),
    Note(SharedString),
    /// Always, On focus, Off: which lines show their names.
    LineNames(crate::link_names::Shown),
    /// Left to right, or top to bottom.
    Direction(Direction),
    /// Room after a section.
    Gap,
}

/// The rows the panel shows, from the model.
fn rows(m: &Model) -> Vec<Row> {
    let mut rows = vec![Row::Mode(m.filters.filters.hide)];
    let Some(_) = &m.view else {
        return rows;
    };
    let f = &m.filters.filters;
    let now: &Outcome = m.filtered();
    let c = &now.counts;

    let show = [
        (
            ShowOption::Functions,
            "Functions",
            "Show changed functions inside each file, and their dependencies",
            c.functions,
            !m.opened.is_empty(),
        ),
        (
            ShowOption::Outside,
            "Outside users",
            "Files outside the diff that use changed code",
            c.outside,
            m.options.show_outside,
        ),
        (
            ShowOption::UnchangedLinks,
            "Unchanged dependencies",
            "Imports and exports too, where none of the names used changed",
            c.unchanged_links,
            m.unchanged_links,
        ),
        (
            ShowOption::Generated,
            "Generated",
            "Lock files, minified files and files marked as generated",
            c.generated,
            m.options.show_generated,
        ),
        (
            ShowOption::Tests,
            "Tests",
            "Tests, fixtures, mocks and stories",
            c.tests,
            m.options.show_tests,
        ),
        (
            ShowOption::Findings,
            "Findings",
            "Errors and warnings from language servers, on the lines the change added",
            m.findings.total(),
            m.findings.on,
        ),
    ];
    // Every switch shows, even with nothing to show.
    rows.push(Row::Heading("Show", None, None));
    for (option, label, title, count, on) in show {
        rows.push(Row::Check {
            check: Check::Show(option),
            label,
            title: Some(title),
            count,
            on,
            disabled: false,
        });
    }
    rows.push(Row::Gap);

    rows.push(Row::Heading(
        "Names on lines",
        None,
        Some("Which lines show the names one file uses from another."),
    ));
    rows.push(Row::LineNames(m.line_names));
    rows.push(Row::Gap);

    rows.push(Row::Heading(
        "Direction",
        None,
        Some("Which way dependencies run in Flow and Folders."),
    ));
    if m.options.grouping == Grouping::Diff {
        rows.push(Row::Note("Diff always runs left to right.".into()));
    } else {
        rows.push(Row::Direction(m.direction));
    }
    rows.push(Row::Gap);

    rows.push(Row::Heading(
        "Focus",
        None,
        Some("Open a file to see only the files near it."),
    ));
    let selected = m
        .selected
        .clone()
        .filter(|s| !s.starts_with("batch:") && now.passing.contains(s));
    match &f.focus {
        Some(focus) => {
            rows.push(Row::FocusOn(focus.path.clone()));
            rows.push(Row::Hops(focus.hops));
            rows.push(Row::FocusButtons {
                on: selected.filter(|s| *s != focus.path),
                stop: true,
            });
        }
        None if selected.is_some() => rows.push(Row::FocusButtons {
            on: selected,
            stop: false,
        }),
        // Not an empty heading: say how to start.
        None => rows.push(Row::Note("Open a file to focus on it.".into())),
    }
    rows.push(Row::Gap);

    let reviewed = m.reviewed_paths().len();
    if reviewed > 0 || c.comment_only > 0 {
        rows.push(Row::Heading("Leave out", None, None));
        if reviewed > 0 {
            rows.push(Row::Check {
                check: Check::Reviewed,
                label: "Reviewed files",
                title: None,
                count: reviewed,
                on: f.hide_reviewed,
                disabled: false,
            });
        }
        if c.comment_only > 0 {
            rows.push(Row::Check {
                check: Check::CommentOnly,
                label: "Comment-only changes",
                title: Some("Files where only comments or blank lines changed"),
                count: c.comment_only,
                on: f.hide_comment_only,
                disabled: false,
            });
        }
        rows.push(Row::Gap);
    }

    if c.used[1] > 0 {
        rows.push(Row::Heading("Exported to", None, None));
        rows.push(Row::Steps(f.min_users));
        rows.push(Row::Gap);
    }

    if c.has_symbols {
        rows.push(Row::Heading("Dead code", None, None));
        rows.push(Row::Check {
            check: Check::DeadCode,
            label: "Has dead code",
            title: Some("Changed functions, classes and types a language server found no use of"),
            count: c.unused,
            on: f.only_unused,
            disabled: c.unused == 0 && !f.only_unused,
        });
        let note = if c.unused > 0 {
            "Tests and entry points like main show up here too, since no code calls them."
        } else if m.checking_links() {
            "Language servers are still checking."
        } else if c.lsp_ready {
            "None found."
        } else {
            "Needs a language server."
        };
        rows.push(Row::Note(note.into()));
        rows.push(Row::Gap);
    }

    for group in Group::ALL {
        let values = group.values(c);
        if values.len() < 2 {
            continue;
        }
        let hidden = group.hidden(f);
        rows.push(Row::Heading(
            group.title(),
            (!hidden.is_empty()).then_some(group),
            None,
        ));
        for (value, count) in values {
            rows.push(Row::Choice {
                group,
                value: value.clone(),
                count: *count,
                on: !hidden.contains(value),
            });
        }
        if let Some(note) = group.note() {
            rows.push(Row::Note(note.into()));
        }
        rows.push(Row::Gap);
    }
    rows
}

pub struct FilterPanel {
    model: Entity<Model>,
    list: ListState,
    rows: Rc<Vec<Row>>,
    /// What it showed last, to draw again only when that changes.
    seen: Option<Seen>,
    _model: Subscription,
}

/// What the panel shows comes from these.
#[derive(PartialEq)]
struct Seen {
    open: bool,
    outcome: usize,
    selected: Option<String>,
    options: kopling_canvas::Options,
    opened: bool,
}

impl FilterPanel {
    pub fn new(model: Entity<Model>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&model, |this: &mut Self, model, cx| {
            // What passes follows the model: a new view, or a new open file.
            model.update(cx, |m, cx| m.refilter(cx));
            let seen = Self::seen(model.read(cx));
            if this.seen.as_ref() != Some(&seen) {
                this.seen = Some(seen);
                cx.notify();
            }
        });
        FilterPanel {
            model,
            list: ListState::new(0, ListAlignment::Top, px(200.0)),
            rows: Rc::new(Vec::new()),
            seen: None,
            _model: observe,
        }
    }

    fn seen(m: &Model) -> Seen {
        Seen {
            open: m.filters.open,
            outcome: Arc::as_ptr(m.filtered()) as usize,
            selected: m.selected.clone(),
            options: m.options,
            opened: m.opened.is_empty(),
        }
    }

    /// The rows, and the list told when they changed.
    fn refresh_rows(&mut self, cx: &App) {
        let rows = rows(self.model.read(cx));
        if *self.rows == rows {
            return;
        }
        if rows.len() == self.rows.len() {
            self.list.remeasure();
        } else {
            self.list.reset(rows.len());
        }
        self.rows = Rc::new(rows);
    }
}

/// Changes the model's filters with `f`, on a click.
fn change<F: Fn(&mut Filters) + 'static>(
    model: &Entity<Model>,
    f: F,
) -> impl Fn(&mut App) + use<F> {
    let model = model.clone();
    move |cx| model.update(cx, |m, cx| m.change_filters(&f, cx))
}

/// A tooltip that says `text`.
fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |window, cx| Tooltip::new(text).build(window, cx)
}

/// A checkbox, ticked or not, like the drawer's.
pub(crate) fn checkbox(on: bool, disabled: bool, pal: Palette) -> Div {
    let color = if disabled { pal.border } else { pal.accent };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.0))
        .rounded(px(3.0))
        .border_1()
        .border_color(if on { color } else { pal.muted })
        .when(on, |el| el.bg(color))
        .text_size(px(10.0))
        .text_color(pal.surface)
        .when(on, |el| el.child("✓"))
}

/// A count in a pill. None shows at 0, but its place stays.
fn count(n: usize, pal: Palette) -> Div {
    div()
        .flex_none()
        .min_w(px(18.0))
        .px(px(5.0))
        .rounded_full()
        .bg(pal.surface_2)
        .text_size(px(11.0))
        .text_color(pal.text)
        .flex()
        .justify_center()
        .when(n == 0, |el| el.invisible())
        .child(n.to_string())
}

/// Toggles in a pill that share its width, like Fade and Hide.
fn pill(
    name: &'static str,
    labels: Vec<SharedString>,
    tips: &'static [&'static str],
    on: usize,
    pal: Palette,
    pick: impl Fn(usize, &mut App) + 'static,
) -> Div {
    let pick = Rc::new(pick);
    div()
        .flex()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(pal.border)
        .children(labels.into_iter().enumerate().map(|(i, label)| {
            let pick = pick.clone();
            let lit = i == on;
            spot(
                div()
                    .id((name, i))
                    .flex_1()
                    .flex()
                    .justify_center()
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded_full()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .when(lit, |el| {
                        el.bg(pal.accent.opacity(0.14)).text_color(pal.text)
                    })
                    .when(!lit, |el| {
                        el.text_color(pal.muted).hover(|el| el.text_color(pal.text))
                    })
                    .when_some(tips.get(i), |el, t| el.tooltip(tip(t)))
                    .child(label)
                    .on_click(move |_, _, cx| pick(i, cx)),
                format!("{name}:{i}"),
            )
        }))
}

/// A small button.
fn small_button(
    name: SharedString,
    label: impl Into<SharedString>,
    disabled: bool,
    pal: Palette,
    on_click: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    spot(
        div()
            .id(name.clone())
            .flex()
            .flex_none()
            .max_w_full()
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .text_size(px(13.0))
            .text_color(if disabled { pal.muted } else { pal.text })
            .when(!disabled, |el| {
                el.cursor_pointer()
                    .hover(|el| el.border_color(pal.accent))
                    .on_click(move |_, _, cx| on_click(cx))
            })
            .child(div().truncate().child(label.into())),
        name,
    )
}

/// One row of the body.
fn row(model: &Entity<Model>, row: &Row, mono: &SharedString, pal: Palette) -> AnyElement {
    let section = || div().w_full().px_4();
    match row {
        Row::Mode(hide) => div()
            .px_4()
            .pb_3()
            .child(pill(
                "filter-mode",
                vec!["Fade".into(), "Hide".into()],
                &[
                    "Filtered-out files stay in place, faded",
                    "Filtered-out files leave the canvas",
                ],
                usize::from(*hide),
                pal,
                {
                    let model = model.clone();
                    move |i, cx| model.update(cx, |m, cx| m.change_filters(|f| f.hide = i == 1, cx))
                },
            ))
            .into_any_element(),
        Row::Heading(title, all, tip) => section()
            .flex()
            .items_end()
            .justify_between()
            .pt_1()
            .pb(px(6.0))
            .child(
                div()
                    .id(SharedString::from(format!("heading:{title}")))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.muted)
                    .child(*title)
                    .when_some(*tip, |el, tip| el.tooltip(crate::widgets::note(tip, ""))),
            )
            .when_some(*all, |el, group| {
                let all = change(model, move |f| group.hidden_mut(f).clear());
                el.child(spot(
                    div()
                        .id(SharedString::from(format!("all:{}", group.key())))
                        .text_size(px(12.0))
                        .text_color(pal.accent)
                        .cursor_pointer()
                        .child("All")
                        .on_click(move |_, _, cx| all(cx)),
                    format!("all:{}", group.key()),
                ))
            })
            .into_any_element(),
        Row::Check {
            check,
            label,
            title,
            count: n,
            on,
            disabled,
        } => {
            let name = match check {
                Check::Show(ShowOption::Functions) => "show:functions",
                Check::Show(ShowOption::Outside) => "show:outside",
                Check::Show(ShowOption::UnchangedLinks) => "show:unchanged-links",
                Check::Show(ShowOption::Generated) => "show:generated",
                Check::Show(ShowOption::Tests) => "show:tests",
                Check::Show(ShowOption::Findings) => "show:findings",
                Check::Reviewed => "leave:reviewed",
                Check::CommentOnly => "leave:comments",
                Check::DeadCode => "dead-code",
            };
            let (check, on, disabled) = (*check, *on, *disabled);
            let model = model.clone();
            let flip = move |cx: &mut App| {
                model.update(cx, |m, cx| match check {
                    Check::Show(ShowOption::Functions) => m.toggle_functions(cx),
                    Check::Show(ShowOption::Outside) => m.toggle_outside(cx),
                    Check::Show(ShowOption::UnchangedLinks) => m.toggle_unchanged_links(cx),
                    Check::Show(ShowOption::Generated) => m.toggle_generated(cx),
                    Check::Show(ShowOption::Tests) => m.toggle_tests(cx),
                    Check::Show(ShowOption::Findings) => m.toggle_findings(cx),
                    Check::Reviewed => m.change_filters(|f| f.hide_reviewed = !on, cx),
                    Check::CommentOnly => m.change_filters(|f| f.hide_comment_only = !on, cx),
                    Check::DeadCode => m.change_filters(|f| f.only_unused = !on, cx),
                })
            };
            section()
                .child(spot(
                    div()
                        .id(name)
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_1()
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .text_size(px(14.0))
                        .text_color(if disabled { pal.muted } else { pal.text })
                        .when_some(*title, |el, t| el.tooltip(tip(t)))
                        .when(!disabled, |el| {
                            el.cursor_pointer()
                                .hover(|el| el.bg(pal.surface_2))
                                .on_click(move |_, _, cx| flip(cx))
                        })
                        .child(checkbox(on, disabled, pal))
                        .child(div().flex_1().min_w_0().truncate().child(*label))
                        .child(count(*n, pal)),
                    name,
                ))
                .into_any_element()
        }
        Row::Choice {
            group,
            value,
            count: n,
            on,
        } => {
            let group = *group;
            let label = group.label(value);
            let name = format!("{}:{value}", group.key());
            let flip = {
                let value = value.clone();
                change(model, move |f| {
                    let set = group.hidden_mut(f);
                    if !set.remove(&value) {
                        set.insert(value.clone());
                    }
                })
            };
            let only = {
                let value = value.clone();
                let model = model.clone();
                move |cx: &mut App| {
                    model.update(cx, |m, cx| {
                        let rest: BTreeSet<String> = group
                            .values(&m.filtered().counts.clone())
                            .iter()
                            .map(|(v, _)| v.clone())
                            .filter(|v| *v != value)
                            .collect();
                        m.change_filters(|f| *group.hidden_mut(f) = rest, cx)
                    })
                }
            };
            let only_name = format!("only:{name}");
            section()
                .child(
                    div()
                        .id(SharedString::from(format!("choice:{name}")))
                        .group("choice")
                        .relative()
                        .flex()
                        .items_center()
                        .rounded(px(6.0))
                        .hover(|el| el.bg(pal.surface_2))
                        .child(spot(
                            div()
                                .id(SharedString::from(name.clone()))
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_1()
                                .py(px(3.0))
                                .cursor_pointer()
                                .text_size(px(14.0))
                                .text_color(pal.text)
                                .child(checkbox(*on, false, pal))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .when(group == Group::Folders, |el| {
                                            el.font_family(mono.clone()).text_size(px(13.0))
                                        })
                                        .child(label.clone()),
                                )
                                .child(count(*n, pal))
                                .on_click(move |_, _, cx| flip(cx)),
                            name,
                        ))
                        // Over the count, on hover, so long names keep their room.
                        .child(spot(
                            div()
                                .id(SharedString::from(only_name.clone()))
                                .absolute()
                                .right(px(2.0))
                                .px(px(8.0))
                                .py(px(1.0))
                                .rounded_full()
                                .border_1()
                                .border_color(pal.border)
                                .bg(pal.surface)
                                .text_size(px(12.0))
                                .text_color(pal.accent)
                                .cursor_pointer()
                                .opacity(0.0)
                                .group_hover("choice", |s| s.opacity(1.0))
                                // On top of the row: a click here must not
                                // also flip the row's box.
                                .occlude()
                                .child("Only")
                                .on_click(move |_, _, cx| only(cx)),
                            only_name,
                        )),
                )
                .into_any_element()
        }
        Row::FocusOn(path) => section()
            .flex()
            .gap_1()
            .text_size(px(13.0))
            .text_color(pal.muted)
            .child("Files near")
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(mono.clone())
                    .font_weight(FontWeight::BOLD)
                    .text_color(pal.text)
                    .child(file_name(path).to_string()),
            )
            .into_any_element(),
        Row::Hops(hops) => {
            let labels = (1..=MAX_HOPS)
                .map(|n| {
                    SharedString::from(if n == 1 {
                        "1 hop".into()
                    } else {
                        format!("{n} hops")
                    })
                })
                .collect();
            let pick = change_with(model, |i, f| {
                if let Some(focus) = &mut f.focus {
                    focus.hops = i + 1;
                }
            });
            section()
                .py_2()
                .child(pill(
                    "hops",
                    labels,
                    &[
                        "Direct dependencies and dependents",
                        "Up to 2 hops away",
                        "Up to 3 hops away",
                    ],
                    hops.saturating_sub(1),
                    pal,
                    pick,
                ))
                .into_any_element()
        }
        Row::FocusButtons { on, stop } => {
            let mut el = section().flex().flex_wrap().gap(px(6.0));
            if let Some(path) = on {
                let focus = Focus {
                    path: path.clone(),
                    hops: 1,
                };
                let go = change(model, move |f| {
                    let hops = f.focus.as_ref().map_or(1, |f| f.hops);
                    f.focus = Some(Focus {
                        hops,
                        ..focus.clone()
                    });
                });
                el = el.child(small_button(
                    "focus".into(),
                    format!("Focus on {}", file_name(path)),
                    false,
                    pal,
                    go,
                ));
            }
            if *stop {
                el = el.child(small_button(
                    "stop-focus".into(),
                    "Stop focus",
                    false,
                    pal,
                    change(model, |f| f.focus = None),
                ));
            }
            el.into_any_element()
        }
        Row::Steps(min) => {
            let labels = USER_STEPS
                .iter()
                .map(|n| {
                    SharedString::from(if *n == 0 {
                        "Any".into()
                    } else {
                        format!("{n}+")
                    })
                })
                .collect();
            let at = USER_STEPS.iter().position(|n| n == min).unwrap_or(0);
            section()
                .py_2()
                .child(pill(
                    "users",
                    labels,
                    &[
                        "Every file",
                        "Files whose changed code is referenced in 1 or more files",
                        "Files whose changed code is referenced in 3 or more files",
                        "Files whose changed code is referenced in 10 or more files",
                    ],
                    at,
                    pal,
                    change_with(model, |i, f| f.min_users = USER_STEPS[i]),
                ))
                .into_any_element()
        }
        Row::Note(text) => section()
            .text_size(px(13.0))
            .text_color(pal.muted)
            .child(text.clone())
            .into_any_element(),
        Row::LineNames(shown) => {
            use crate::link_names::Shown;
            section()
                .child(pill(
                    "line-names",
                    vec!["Always".into(), "On focus".into(), "Off".into()],
                    &[
                        "Every line shows its names",
                        "Only the open file's lines, and the line under the mouse",
                        "No line shows its names",
                    ],
                    Shown::ALL.iter().position(|s| s == shown).unwrap_or(1),
                    pal,
                    {
                        let model = model.clone();
                        move |i, cx| model.update(cx, |m, cx| m.set_line_names(Shown::ALL[i], cx))
                    },
                ))
                .into_any_element()
        }
        Row::Direction(direction) => {
            const ALL: [Direction; 2] = [Direction::Right, Direction::Down];
            section()
                .child(pill(
                    "direction",
                    vec!["Left to right".into(), "Top to bottom".into()],
                    &[
                        "A file sits to the left of the files it uses",
                        "A file sits above the files it uses",
                    ],
                    ALL.iter().position(|d| d == direction).unwrap_or(0),
                    pal,
                    {
                        let model = model.clone();
                        move |i, cx| model.update(cx, |m, cx| m.set_direction(ALL[i], cx))
                    },
                ))
                .into_any_element()
        }
        Row::Gap => div().h(px(14.0)).into_any_element(),
    }
}

/// Changes the filters with `f` and the index picked, on a click.
fn change_with<F: Fn(usize, &mut Filters) + 'static>(
    model: &Entity<Model>,
    f: F,
) -> impl Fn(usize, &mut App) + use<F> {
    let model = model.clone();
    move |i, cx| model.update(cx, |m, cx| m.change_filters(|filters| f(i, filters), cx))
}

impl Render for FilterPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        self.refresh_rows(cx);
        let m = self.model.read(cx);
        let filtering = m.filters.filters.filtering();
        let label = m
            .filtered()
            .label
            .clone()
            .filter(|_| filtering)
            .unwrap_or_else(|| "Nothing filtered out".into());
        let model = self.model.clone();
        let close = Box::new(move |_: &mut Window, cx: &mut App| {
            model.update(cx, |m, cx| m.toggle_filters(cx))
        });
        let rows = self.rows.clone();
        let model = self.model.clone();
        let mono = cx.theme().mono_font_family.clone();
        let body = list(self.list.clone(), move |i, _, _| match rows.get(i) {
            Some(r) => row(&model, r, &mono, pal),
            None => div().into_any_element(),
        })
        .flex_1()
        .min_h_0()
        .pt_3();
        let reset = {
            let model = self.model.clone();
            small_button(
                "reset-filters".into(),
                "Reset",
                !filtering,
                pal,
                move |cx| model.update(cx, |m, cx| m.reset_filters(cx)),
            )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(pal.surface)
            .text_color(pal.text)
            .child(panel_header("close-filters", "Filters", pal, close))
            .child(div().h(px(1.0)).mt_1().bg(pal.border))
            .child(body)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(pal.border)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .text_color(pal.muted)
                            .child(label),
                    )
                    .child(reset),
            )
    }
}
