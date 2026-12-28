//! Draws the panel's rows: the sections above the diff, the hunk headers
//! and their moves, and the lines of code. Every row is `row_height` tall, so
//! the list draws only the rows on screen.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::{Code, LineKind, Row, Side};
use super::expand::{STEP, Way};
use super::links::{self, Definitions, Jump, file_name};
use super::notes;
use super::sections::{Item, Sections};
use super::split::{Line, Lines};
use super::{DiffPanel, Halves, SIGN_WIDTH, code_size, row_height};
use crate::graph::{FileNode, SymbolChange};
use crate::theme::Palette;
use crate::widgets::spot;
use gpui_kit::component::tooltip::Tooltip;

/// How long a flash on lines takes to fade.
const FLASH: Duration = Duration::from_millis(1600);

/// How wide the blame column is, left of the line numbers.
pub(super) const BLAME_WIDTH: f32 = 280.0;

/// The blame column: who last changed each line, and the rows (by their
/// index in the list) that start a run of lines from one commit, which
/// name it.
pub(super) struct BlameShown {
    pub blame: Arc<crate::api::blame::Blame>,
    pub firsts: HashSet<usize>,
    pub now: i64,
}

/// A step's note as it shows: the note, and its text row by row.
#[derive(Clone, Debug)]
pub(crate) struct ShownNote {
    pub note: crate::summary::steps::LineNote,
    pub parts: Vec<String>,
}

/// What every row needs to draw itself, worked out once a frame.
#[derive(Clone)]
pub(super) struct Look {
    pub pal: Palette,
    pub mono: SharedString,
    /// The font family around the code, as of the comments in it.
    pub font: SharedString,
    /// How wide a line number's column is.
    pub number: Pixels,
    pub file: Arc<FileNode>,
    pub sections: Rc<Sections>,
    /// The items above the rows: the sections, or on the Standard view's
    /// page, all the page's slots above this file's rows.
    pub above: usize,
    pub defs: Rc<Definitions>,
    /// The names the file defines, by line: ⌘+click lists their uses.
    pub defined: Rc<HashMap<u32, Vec<String>>>,
    /// The side the file's lines count in.
    pub side: Side,
    /// Ctrl is held: names that can be followed are underlined.
    pub following: bool,
    /// Whether the whole file shows, and whether it can.
    pub whole: bool,
    pub has_whole: bool,
    /// The Blame button is on, and the column, once loaded.
    pub blame_on: bool,
    pub blame: Option<Rc<BlameShown>>,
    /// The diff's rows that flash, and which flash it is.
    pub flash: Option<(Rc<HashSet<usize>>, usize)>,
    /// Symbols whose outside uses are open.
    pub open: Rc<HashSet<usize>>,
    pub panel: WeakEntity<DiffPanel>,
    pub model: Entity<crate::repo::model::Model>,
    /// What the line comments' rows draw.
    pub comments: Option<Rc<super::comments::Shown>>,
    /// Set for a file outside the diff: its excerpts' headers and marks.
    pub excerpts: Option<Rc<super::outside::Excerpts>>,
    /// The quiet hunk under the mouse: it shows clearly.
    pub lit_hunk: Option<usize>,
    /// The steps' notes that show: what `Row::Note` points at.
    pub notes: Rc<Vec<ShownNote>>,
    /// The open file has notes, and whether they show.
    pub has_notes: bool,
    pub notes_on: bool,
    /// The selected code, over the rows it was made on.
    pub selection: Option<super::select::Selection>,
    /// The ground of selected text.
    pub selection_bg: Hsla,
    /// What find in the file marks, while its bar shows.
    pub found: Option<Rc<super::find::Lit>>,
}

impl Look {
    /// Calls the panel from a click.
    pub(super) fn on(
        &self,
        f: impl Fn(&mut DiffPanel, &mut Context<DiffPanel>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let panel = self.panel.clone();
        move |_, _, cx| {
            let _ = panel.update(cx, |p, cx| f(p, cx));
        }
    }

    fn jump(&self, jump: Jump) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        self.on(move |p, cx| p.jump_to(jump.clone(), cx))
    }
}

/// Where an item of the list is drawn.
#[derive(Clone, Copy)]
pub(super) struct At {
    /// Its index in the list.
    pub ix: usize,
    /// How far the list scrolled sideways, and its width.
    pub left: Pixels,
    pub width: Pixels,
    /// The first item the list draws.
    pub first: usize,
}

/// An item of the list: a section's row, then the diff's lines. Section
/// rows stay put when the code scrolls sideways.
pub(super) fn item(
    at: At,
    rows: &[Row],
    lines: &Lines,
    halves: Option<Halves>,
    look: &Look,
) -> AnyElement {
    let At {
        ix,
        left,
        width,
        first,
    } = at;
    let Some(line) = ix.checked_sub(look.above) else {
        return match look.sections.items.get(ix) {
            Some(item) => section(ix, item, look).ml(left).w(width).into_any_element(),
            None => div().h(px(row_height())).into_any_element(),
        };
    };
    match (lines.get(line), halves) {
        (Some(Line::Full(r)), _) => {
            let el = match &rows[r] {
                Row::Comment(i) => super::comments::row(ix, *i, first, look, left, width),
                row_ => {
                    let sel = look.selection.and_then(|s| s.in_row(rows, r));
                    let el = row(look.above + r, row_, sel, look);
                    match halves {
                        // The halves stay put, so what is between does.
                        Some(_) => div().ml(left).w(width).child(el).into_any_element(),
                        None => el,
                    }
                }
            };
            flashed(el, r, look)
        }
        (Some(Line::Pair(old, new)), Some(halves)) => pair_row(at, (old, new), rows, halves, look),
        _ => div().h(px(row_height())).into_any_element(),
    }
}

/// `el`, row `r` of the diff, with a fading color when it was jumped to.
fn flashed(el: AnyElement, r: usize, look: &Look) -> AnyElement {
    match &look.flash {
        Some((rows, n)) if rows.contains(&r) => flash(el, r, *n, look.pal),
        _ => el,
    }
}

/// Old code on the left and new code on the right. The line numbers stay
/// put when the code scrolls sideways, and both halves scroll together.
fn pair_row(
    at: At,
    (old, new): (Option<usize>, Option<usize>),
    rows: &[Row],
    halves: Halves,
    look: &Look,
) -> AnyElement {
    let pal = look.pal;
    let code = |r: Option<usize>| match rows.get(r?) {
        Some(Row::Code(code)) => Some((r?, code)),
        _ => None,
    };
    let half = |r: Option<usize>, side: Side| {
        let name = match side {
            Side::Old => "half-old",
            Side::New => "half-new",
        };
        let el = div()
            .id(ElementId::NamedInteger(name.into(), at.ix as u64))
            .w(halves.width)
            .h_full()
            .flex_none()
            .overflow_hidden()
            .when(side == Side::New, |el| {
                el.border_l_1().border_color(pal.border)
            });
        let Some((r, code)) = code(r) else {
            // Nothing on this side.
            return el.bg(pal.surface_2.opacity(0.6));
        };
        let sel = look
            .selection
            .filter(|s| s.side == Some(side))
            .and_then(|s| s.in_row(rows, r));
        let ix = look.above + r;
        let line = half_row(ix, code, side, sel, at.left, look);
        el.child(flashed(with_line_menu(ix, code, line, look), r, look))
    };
    let blame = look.blame.as_ref().map(|b| match code(new) {
        Some((r, code)) => blame_cell(look.above + r, code, b, look),
        None => div()
            .w(halves.blame)
            .h_full()
            .flex_none()
            .border_r_1()
            .border_color(pal.border),
    });
    // As wide as the code scrolls, so the list knows how far that is.
    div()
        .w(at.width + halves.over)
        .h(px(row_height()))
        .flex_none()
        .child(
            div()
                .ml(at.left)
                .w(at.width)
                .h_full()
                .flex()
                .children(blame)
                .child(half(old, Side::Old))
                .child(half(new, Side::New)),
        )
        .into_any_element()
}

/// One half of a line: its number on `side`, its sign, and its code.
fn half_row(ix: usize, code: &Code, side: Side, sel: Selected, left: Pixels, look: &Look) -> Div {
    let (bg, sign, sign_color) = ground(code, look);
    let sign = match (side, code.kind) {
        // An unchanged line takes its comments in the right half.
        (Side::Old, LineKind::Context) => div().w(px(SIGN_WIDTH)).flex_none().into_any_element(),
        _ => sign_cell(ix, code, sign, sign_color, look),
    };
    line_base(
        div().w_full().h(px(row_height())).flex().items_center(),
        code,
        bg,
        look,
    )
    .child(number(code.no(side), look))
    .child(sign)
    .child(
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(text_of(ix, code, sel, look).ml(-left)),
    )
}

/// A fading color over a row the panel jumped to.
fn flash(el: AnyElement, ix: usize, n: usize, pal: Palette) -> AnyElement {
    let id = ElementId::NamedInteger("flash".into(), ((n as u64) << 32) | ix as u64);
    let accent = pal.accent;
    div()
        .relative()
        .child(el)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .with_animation(
                    id,
                    Animation::new(FLASH).with_easing(ease_out_quint()),
                    move |el, t| el.bg(accent.opacity(0.35 * (1.0 - t))),
                ),
        )
        .into_any_element()
}

fn base() -> Div {
    div()
        .h(px(row_height()))
        .flex()
        .flex_none()
        .items_center()
        .whitespace_nowrap()
}

/// The sign of a change: `+`, `~` or `−`, in its color.
fn sign(change: SymbolChange, pal: Palette, mono: &SharedString) -> Div {
    let (text, color) = match change {
        SymbolChange::Added => ("+", pal.added),
        SymbolChange::Modified => ("~", pal.modified),
        SymbolChange::Removed => ("−", pal.removed),
    };
    div()
        .w(px(12.0))
        .flex_none()
        .font_family(mono.clone())
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(text)
}

/// A file's name, with just enough of its folder to tell it apart, as a
/// link.
fn file_link(id: ElementId, hint: &str, path: &str, look: &Look) -> Stateful<Div> {
    let pal = look.pal;
    div()
        .id(id)
        .flex()
        .flex_none()
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(pal.accent)
        .hover(|el| el.underline())
        .when(!hint.is_empty(), |el| {
            el.child(
                div()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(pal.muted)
                    .child(hint.to_string()),
            )
        })
        .child(file_name(path).to_string())
}

fn section(ix: usize, item: &Item, look: &Look) -> Div {
    let pal = look.pal;
    let file = &look.file;
    let id = |name: &'static str| ElementId::NamedInteger(name.into(), ix as u64);
    let row = base().px_4().gap_2().text_size(px(13.0)).overflow_hidden();
    match item {
        Item::Space => row,
        Item::Title(title) => row
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(pal.muted)
            .child(*title),
        Item::Symbol(i) => {
            let s = &file.symbols[*i];
            let i = *i;
            row.child(sign(s.change, pal, &look.mono))
                .child(spot(
                    div()
                        .id(id("symbol"))
                        .flex_none()
                        .font_family(look.mono.clone())
                        .text_color(pal.accent)
                        .cursor_pointer()
                        .hover(|el| el.underline())
                        .child(s.name.clone())
                        .on_click(look.on(move |p, cx| p.show_symbol(i, cx))),
                    format!("symbol:{}", s.name),
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(pal.muted)
                        .child(look.sections.hints[i].clone()),
                )
        }
        Item::FieldHead(_) => {
            let head = |text: &'static str| div().flex_1().min_w_0().px(px(6.0)).child(text);
            row.pl(px(32.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.muted)
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .items_center()
                        .border_b_1()
                        .border_color(pal.border)
                        .child(div().w(px(18.0)).flex_none())
                        .child(head("Field"))
                        .child(head("Before"))
                        .child(head("After")),
                )
        }
        Item::Field { symbol, field } => {
            let f = &file.symbols[*symbol].fields[*field];
            let cell = |text: Option<&String>, none: &'static str| {
                let cell = div().flex_1().min_w_0().px(px(6.0)).truncate();
                match text {
                    Some(t) if t.is_empty() => cell.font_family(look.mono.clone()).child("—"),
                    Some(t) => cell.font_family(look.mono.clone()).child(t.clone()),
                    None => cell.text_color(pal.muted).child(none),
                }
            };
            let bg = match f.change {
                SymbolChange::Added => Some(pal.added_bg),
                SymbolChange::Removed => Some(pal.removed_bg),
                SymbolChange::Modified => None,
            };
            row.pl(px(32.0)).text_size(px(12.0)).child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .when_some(bg, |el, bg| el.bg(bg))
                    .child(
                        div()
                            .w(px(18.0))
                            .pl(px(6.0))
                            .flex_none()
                            .child(sign(f.change, pal, &look.mono)),
                    )
                    .child(cell(Some(&f.name), ""))
                    .child(cell(f.old_type.as_ref(), "none"))
                    .child(cell(f.new_type.as_ref(), "gone")),
            )
        }
        Item::Elsewhere(i) => {
            let count = file.symbols[*i].used_elsewhere.len();
            let open = look.open.contains(i);
            let i = *i;
            row.pl(px(36.0)).child(spot(
                div()
                    .id(id("elsewhere"))
                    .flex()
                    .gap_1()
                    .text_color(pal.muted)
                    .cursor_pointer()
                    .hover(|el| el.text_color(pal.text))
                    .child(if open { "▾" } else { "▸" })
                    .child(format!(
                        "Also referenced in {count} {} outside the diff",
                        if count == 1 { "file" } else { "files" }
                    ))
                    .on_click(look.on(move |p, cx| p.toggle_elsewhere(i, cx))),
                format!("elsewhere:{}", file.symbols[i].name),
            ))
        }
        Item::ElsewhereFile { symbol, at } => {
            let uses = &file.symbols[*symbol].used_elsewhere;
            let u = &uses[*at];
            let paths: Vec<&str> = uses.iter().map(|u| u.path.as_str()).collect();
            let hint = links::folder_hints(&paths)
                .remove(&u.path)
                .unwrap_or_default();
            let path = u.path.clone();
            row.pl(px(52.0))
                .child(
                    file_link(id("outside"), &hint, &u.path, look)
                        .on_click(look.on(move |p, cx| p.open_file(&path, cx))),
                )
                .child(div().text_color(pal.muted).child(format!(
                    "{} {}",
                    if u.lines.len() == 1 { "line" } else { "lines" },
                    u.lines.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
                )))
        }
        Item::Link {
            list,
            edge,
            names,
            first,
        } => link_row(
            ix,
            &look.sections.lists[*list],
            *edge,
            names.clone(),
            *first,
            look,
            row,
        ),
        Item::Heading => heading(look, row.text_size(px(12.0))),
        Item::Says(i) => row.child(crate::text::draw::line(
            &look.sections.says[*i],
            &crate::text::draw::Look {
                pal,
                mono: look.mono.clone(),
                size: px(13.0),
                on_link: None,
            },
        )),
    }
}

/// A linked file, and the names that link it: a name opens the other
/// file where it uses the name, or where it defines it.
fn link_row(
    ix: usize,
    list: &super::sections::LinkList,
    edge: usize,
    names: std::ops::Range<usize>,
    first: bool,
    look: &Look,
    row: Div,
) -> Div {
    use super::sections::End;
    let pal = look.pal;
    let other = list.other(edge).to_string();
    let uses = &list.edges[edge].uses;
    let row = if first {
        let path = other.clone();
        row.gap(px(10.0)).child(spot(
            file_link(
                ElementId::NamedInteger("link".into(), ix as u64),
                &list.hints[edge],
                &other,
                look,
            )
            .on_click(look.on(move |p, cx| p.open_file(&path, cx))),
            format!("link:{}:{}", list.title, file_name(&other)),
        ))
    } else {
        row.pl(px(32.0))
    };
    let names = names.clone().map(|i| {
        let u = &uses[i];
        let lines = match list.end {
            End::From => u.lines.clone(),
            End::To => u.defined_at.into_iter().collect(),
        };
        let jump = Jump {
            path: other.clone(),
            lines,
            side: None,
        };
        let id = ElementId::NamedInteger("name".into(), ((ix as u64) << 16) | i as u64);
        div()
            .flex()
            .flex_none()
            .child(spot(
                div()
                    .id(id)
                    .font_family(look.mono.clone())
                    .cursor_pointer()
                    .underline()
                    .text_decoration_color(pal.border)
                    .when(u.changed, |el| {
                        el.text_color(pal.modified)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |el| el.text_color(pal.accent).text_decoration_color(pal.accent))
                    .child(u.name.clone())
                    .on_click(look.jump(jump)),
                format!("name:{}:{}", file_name(&other), u.name),
            ))
            .when(!u.confirmed, |el| {
                el.child(
                    div()
                        .id(ElementId::NamedInteger(
                            "unconfirmed".into(),
                            ((ix as u64) << 16) | i as u64,
                        ))
                        .pl(px(2.0))
                        .text_color(pal.muted)
                        .child("?")
                        .tooltip(|window, cx| {
                            Tooltip::new(
                                "Unresolved: found by name. No language server checked it.",
                            )
                            .build(window, cx)
                        }),
                )
            })
            .when(i + 1 < uses.len(), |el| el.child(", "))
    });
    row.child(div().flex().text_color(pal.muted).children(names))
}

/// "Diff" or "Whole file", and the two buttons that pick one.
fn heading(look: &Look, row: Div) -> Div {
    let pal = look.pal;
    let whole = look.whole;
    // The note names your key for it.
    let pick = |id: &'static str, label: &'static str, title: &'static str, on: bool| {
        spot(div().id(id), id)
            .tooltip(move |window, cx| {
                let note = format!("{title}{}", crate::shortcuts::hint(cx, "whole-file"));
                Tooltip::new(note).build(window, cx)
            })
            .px_2()
            .rounded(px(4.0))
            .cursor_pointer()
            .when(on, |el| el.bg(pal.surface_2).text_color(pal.text))
            .when(!on, |el| el.text_color(pal.muted))
            .child(label)
    };
    row.gap_2()
        .child(
            div()
                .flex_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.muted)
                .child(if whole { "Whole file" } else { "Diff" }),
        )
        .when(look.has_notes, |el| el.child(notes_button(look)))
        .when(look.has_whole, |el| {
            el.child(blame_button(look)).child(
                div()
                    .flex()
                    .gap_1()
                    .p(px(1.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(pal.border)
                    .child(
                        pick(
                            "show-changes",
                            "Changes",
                            "Show only the changed lines",
                            !whole,
                        )
                        .on_click(look.on(|p, cx| {
                            if p.shows_whole() {
                                p.toggle_whole(cx);
                            }
                        })),
                    )
                    .child(
                        pick(
                            "show-whole",
                            "Whole file",
                            "Show every line of the file, with the changes marked",
                            whole,
                        )
                        .on_click(look.on(|p, cx| {
                            if !p.shows_whole() {
                                p.toggle_whole(cx);
                            }
                        })),
                    ),
            )
        })
}

/// **Notes**: shows or hides the steps' notes on the file's lines.
fn notes_button(look: &Look) -> Stateful<Div> {
    let pal = look.pal;
    let on = look.notes_on;
    spot(div().id("show-notes"), "show-notes")
        .tooltip(|window, cx| Tooltip::new("The summary steps' notes on lines").build(window, cx))
        .px_2()
        .rounded(px(6.0))
        .border_1()
        .border_color(if on { pal.accent } else { pal.border })
        .cursor_pointer()
        .text_color(if on { pal.accent } else { pal.muted })
        .hover(|el| el.text_color(pal.text))
        .child("Notes")
        .on_click(look.on(|p, cx| p.toggle_notes(cx)))
}

/// **Blame**: shows or hides who last changed each line.
fn blame_button(look: &Look) -> Stateful<Div> {
    let pal = look.pal;
    let on = look.blame_on;
    spot(div().id("show-blame"), "show-blame")
        .tooltip(|window, cx| Tooltip::new("Who last changed each line").build(window, cx))
        .px_2()
        .rounded(px(6.0))
        .border_1()
        .border_color(if on { pal.accent } else { pal.border })
        .cursor_pointer()
        .text_color(if on { pal.accent } else { pal.muted })
        .hover(|el| el.text_color(pal.text))
        .child(crate::widgets::steady(
            if on && look.blame.is_none() {
                "Loading…"
            } else {
                "Blame"
            },
            &["Loading…"],
        ))
        .on_click(look.on(|p, cx| p.toggle_blame(cx)))
}

/// What of a row is selected: its bytes, and whether the selection goes
/// on past the end of the line.
type Selected = Option<(std::ops::Range<usize>, bool)>;

/// A row of the diff or the whole file.
fn row(ix: usize, row: &Row, sel: Selected, look: &Look) -> AnyElement {
    let pal = look.pal;
    let base = div()
        .w_full()
        .h(px(row_height()))
        .flex()
        .flex_none()
        .items_center();
    match row {
        Row::Gap => base.into_any_element(),
        Row::Hidden {
            after,
            before,
            lines,
        } => hidden_row(ix, base, *after, *before, *lines, look),
        Row::Hunk { hunk, .. } if look.excerpts.is_some() => {
            let label = look
                .excerpts
                .as_ref()
                .and_then(|e| e.labels.get(*hunk).cloned())
                .unwrap_or_default();
            base.bg(pal.surface_2)
                .px_4()
                .text_size(px(13.0))
                .text_color(pal.muted)
                .whitespace_nowrap()
                .child(label)
                .into_any_element()
        }
        Row::Hunk { from, to, hunk } => {
            let note = look.file.hunk_notes.get(*hunk);
            base.bg(pal.surface_2)
                .px_4()
                .gap(px(10.0))
                .text_size(px(13.0))
                .text_color(pal.muted)
                .whitespace_nowrap()
                .child(format!("Lines {from}–{to}"))
                .children(note.filter(|n| notes::tagged(n.kind)).map(|note| {
                    div()
                        .flex()
                        .gap_1()
                        .px(px(7.0))
                        .rounded(px(999.0))
                        .border_1()
                        .border_color(pal.border)
                        .text_size(px(11.0))
                        .text_color(pal.muted)
                        .child(notes::label(note.kind))
                        .children(note.rename.as_ref().map(|r| {
                            div()
                                .font_family(look.mono.clone())
                                .child(format!("{} → {}", r.from, r.to))
                        }))
                }))
                .into_any_element()
        }
        Row::Move { hunk, at } => {
            let m = &look.file.hunk_notes[*hunk].moves[*at];
            let text = notes::move_text(m, look.file.path());
            base.bg(pal.surface_2)
                .px_4()
                .text_size(px(12.0))
                .whitespace_nowrap()
                .child(
                    div()
                        .text_color(pal.muted)
                        .child(format!("{}: ", notes::line_span(&m.lines))),
                )
                .child(spot(
                    div()
                        .id(ElementId::NamedInteger("move".into(), ix as u64))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(pal.accent)
                        .cursor_pointer()
                        .hover(|el| el.underline())
                        .child(text)
                        .on_click(look.jump(notes::move_jump(m))),
                    format!("move:{at}"),
                ))
                .into_any_element()
        }
        Row::Code(code) => with_line_menu(ix, code, code_row(ix, base, code, sel, look), look),
        Row::Finding(i) => finding_row(base, *i, look),
        Row::Note { i, part } => note_row(ix, base, *i, *part, look),
        Row::Comment(_) => base.into_any_element(),
    }
}

/// `line`, the row of `code`, with the line's menu on a right-click.
fn with_line_menu(ix: usize, code: &Code, line: Div, look: &Look) -> AnyElement {
    let panel = look.panel.clone();
    let comment = look.comments.as_ref().and_then(|c| c.takes(code));
    let code_owned = code.clone();
    // Around the row, so the menu doesn't take the code's font.
    div()
        .id(ElementId::NamedInteger("code-line".into(), ix as u64))
        .w_full()
        .child(line)
        .context_menu(move |menu, window, cx| {
            let selected = gpui_kit::base::TextSelection::selected_text(window, cx);
            let at = window.mouse_position();
            match panel.upgrade() {
                Some(p) => p
                    .read(cx)
                    .line_menu(menu, &panel, &code_owned, comment, at, selected),
                None => menu,
            }
        })
        .into_any_element()
}

/// A line's cell in the blame column: a bar that is stronger for newer
/// commits, and on the first line of a run, when, who and why.
fn blame_cell(ix: usize, code: &Code, b: &BlameShown, look: &Look) -> Div {
    let pal = look.pal;
    let cell = div()
        .w(px(BLAME_WIDTH))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .border_r_1()
        .border_color(pal.border);
    let line = match code.kind {
        LineKind::Removed => None,
        _ => code.new_no,
    };
    let Some((_, commit)) = line.and_then(|l| b.blame.at(l)) else {
        return cell;
    };
    let bar = match commit {
        Some(c) => pal.accent.opacity(crate::diff_view::heat(c.time, b.now)),
        None => pal.added,
    };
    let label = b.firsts.contains(&ix).then(|| {
        div()
            .flex_1()
            .min_w_0()
            .px_2()
            .font_family(look.font.clone())
            .text_size(px(11.0))
            .text_color(if commit.is_some() {
                pal.muted
            } else {
                pal.added
            })
            .overflow_hidden()
            .text_ellipsis()
            .child(crate::diff_view::blame_label(commit, b.now))
    });
    cell.child(div().flex_1().min_w_0().children(label))
        .child(div().w(px(3.0)).h_full().flex_none().bg(bar))
}

/// An error or warning under its line: what it says, and what found it.
/// In the text color, not a status color; an error's mark is filled.
fn finding_row(base: Div, i: usize, look: &Look) -> AnyElement {
    let pal = look.pal;
    let Some(f) = look.file.findings.get(i) else {
        return base.into_any_element();
    };
    let (kind, mark) = if f.is_error() {
        (
            "Error",
            div()
                .px_1()
                .rounded(px(3.0))
                .bg(pal.text)
                .text_color(pal.surface)
                .child("⚠"),
        )
    } else {
        ("Warning", div().px_1().text_color(pal.text).child("⚠"))
    };
    let origin = f.origin();
    base.bg(pal.surface_2)
        .px_4()
        .gap(px(6.0))
        .text_size(px(12.0))
        .text_color(pal.text)
        .whitespace_nowrap()
        .child(mark)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(kind))
        .child(f.message.lines().next().unwrap_or_default().to_string())
        .when(!origin.is_empty(), |el| {
            el.child(div().text_color(pal.muted).child(origin))
        })
        .into_any_element()
}

/// A row of a step's note: on its first, its number, which folds it.
/// Muted, so it doesn't read as a review comment.
fn note_row(ix: usize, base: Div, i: usize, part: usize, look: &Look) -> AnyElement {
    let pal = look.pal;
    let Some(shown) = look.notes.get(i) else {
        return base.into_any_element();
    };
    let n = &shown.note;
    let text = shown.parts.get(part).cloned().unwrap_or_default();
    let label = n.label.clone();
    let number = div().w(px(36.0)).flex_none().text_size(px(11.0));
    let number = if part == 0 {
        let tip: SharedString = format!("Step {}'s note. Click to fold or open it", n.label).into();
        spot(
            number
                .id(ElementId::NamedInteger("note-number".into(), ix as u64))
                .cursor_pointer()
                .hover(|el| el.text_color(pal.text)),
            "note-number",
        )
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(n.label.clone())
        .on_click(look.on(move |p, cx| p.toggle_fold(&label, cx)))
        .into_any_element()
    } else {
        number.into_any_element()
    };
    base.bg(pal.surface_2)
        .px_4()
        .gap(px(6.0))
        .text_size(px(12.0))
        .text_color(pal.muted)
        .whitespace_nowrap()
        .when(n.faded, |el| el.opacity(0.5))
        .child(number)
        .child(text)
        .into_any_element()
}

/// Lines the diff hides: arrows that show the next 20 below the change
/// above, or the 20 above the change below, and ↕ for all. Muted, so
/// they don't pull the eye from the code. Their notes say what they do.
fn hidden_row(
    ix: usize,
    base: Div,
    after: Option<usize>,
    before: Option<usize>,
    lines: u32,
    look: &Look,
) -> AnyElement {
    let pal = look.pal;
    let button = |name: &'static str, arrow: &'static str, note: String, way: Way| {
        let note = SharedString::from(note);
        spot(
            div()
                .id(ElementId::NamedInteger(name.into(), ix as u64))
                .px(px(6.0))
                .rounded(px(4.0))
                .text_color(pal.muted)
                .cursor_pointer()
                .hover(|el| el.bg(pal.surface).text_color(pal.accent))
                .child(arrow)
                .tooltip(move |window, cx| Tooltip::new(note.clone()).build(window, cx))
                .on_click(look.on(move |p, cx| p.show_hidden(after, before, way, cx))),
            format!("{name}:{ix}"),
        )
    };
    let plural = if lines == 1 { "" } else { "s" };
    let mut buttons = Vec::new();
    if lines > STEP {
        if after.is_some() {
            buttons.push(button(
                "show-down",
                "↓",
                format!("Show {STEP} more lines below"),
                Way::Down,
            ));
        }
        if before.is_some() {
            buttons.push(button(
                "show-up",
                "↑",
                format!("Show {STEP} more lines above"),
                Way::Up,
            ));
        }
    }
    buttons.push(button(
        "show-all",
        "↕",
        format!("Show all {lines} hidden line{plural}"),
        Way::All,
    ));
    base.bg(pal.surface_2)
        .px_3()
        .gap(px(2.0))
        .text_size(px(12.0))
        .whitespace_nowrap()
        .children(buttons)
        .into_any_element()
}

fn code_row(ix: usize, base: Div, code: &Code, sel: Selected, look: &Look) -> Div {
    let (bg, sign, sign_color) = ground(code, look);
    line_base(base, code, bg, look)
        .children(look.blame.as_ref().map(|b| blame_cell(ix, code, b, look)))
        // Excerpts have one number: the file's line.
        .when(look.excerpts.is_none(), |el| {
            el.child(number(code.old_no, look))
        })
        .child(number(code.new_no, look))
        .child(sign_cell(ix, code, sign, sign_color, look))
        .child(text_of(ix, code, sel, look))
}

/// A line's ground, and its sign and the sign's color.
fn ground(code: &Code, look: &Look) -> (Option<Hsla>, &'static str, Hsla) {
    let pal = look.pal;
    // A line of an excerpt that uses changed code: tinted, with a `›`.
    let hit = look
        .excerpts
        .as_ref()
        .is_some_and(|e| code.new_no.is_some_and(|n| e.hits.contains(&n)));
    match code.kind {
        LineKind::Context if hit => (Some(pal.accent.opacity(0.12)), "›", pal.accent),
        LineKind::Context => (None, "", pal.muted),
        LineKind::Added => (Some(pal.added_bg), "+", pal.added),
        LineKind::Removed => (Some(pal.removed_bg), "−", pal.removed),
    }
}

/// A line number's cell.
fn number(n: Option<u32>, look: &Look) -> Div {
    div()
        .w(look.number)
        .flex()
        .flex_none()
        .justify_end()
        .pr_2()
        .text_color(look.pal.muted)
        .children(n.map(|n| n.to_string()))
}

/// What a line of code is drawn on: its font and ground, and the mouse
/// on it.
fn line_base(base: Div, code: &Code, bg: Option<Hsla>, look: &Look) -> Div {
    base.group("line")
        .font_family(look.mono.clone())
        .text_size(px(code_size()))
        .line_height(px(row_height()))
        .text_color(look.pal.text)
        .whitespace_nowrap()
        .when_some(bg, |el, bg| el.bg(bg))
        .when(code.quiet && look.lit_hunk != Some(code.hunk), |el| {
            el.opacity(0.5)
        })
        // A quiet hunk brightens as a whole under the mouse.
        .on_mouse_move({
            let lit = code.quiet.then_some(code.hunk);
            let panel = look.panel.clone();
            move |_, _, cx| {
                let _ = panel.update(cx, |p, cx| p.light_hunk(lit, cx));
            }
        })
        // A press on the code starts a selection: see `select`.
        .on_mouse_down(MouseButton::Left, {
            let panel = look.panel.clone();
            move |e, window, cx| {
                let _ = panel.update(cx, |p, cx| p.press(e, window, cx));
            }
        })
}

/// The line's text, with what is selected of it.
fn text_of(ix: usize, code: &Code, sel: Selected, look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .pr_8()
        .children(pieces(ix, code, sel.clone(), look))
        // The line's end, selected, as a browser shows it.
        .when(sel.is_some_and(|(_, on)| on), |el| {
            el.child(div().w(px(6.0)).h(px(row_height())).bg(look.selection_bg))
        })
}

/// The `+` or `−` of a line. On a line that takes a comment, pointing
/// at the line turns it into a `+` that starts one.
fn sign_cell(ix: usize, code: &Code, sign: &'static str, color: Hsla, look: &Look) -> AnyElement {
    let cell = div()
        .w(px(SIGN_WIDTH))
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .text_color(color)
        .child(sign);
    let Some(at) = look.comments.as_ref().and_then(|c| c.takes(code)) else {
        return cell.into_any_element();
    };
    let pal = look.pal;
    let panel = look.panel.clone();
    spot(
        div()
            .id(ElementId::NamedInteger("add-comment".into(), ix as u64))
            .relative()
            .flex_none()
            .h_full()
            .cursor_pointer()
            .child(cell)
            .child(
                div()
                    .absolute()
                    .top(px(1.0))
                    .bottom(px(1.0))
                    .left(px(2.0))
                    .right(px(2.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .group_hover("line", move |s| s.bg(pal.accent))
                    // A `+` of two bars: a hover may change a color, not
                    // the text a row laid out.
                    .child(bar(4.5, 8.5, 9.0, 2.0, pal))
                    .child(bar(8.0, 5.0, 2.0, 9.0, pal)),
            )
            .on_click(move |_, window, cx| {
                let _ = panel.update(cx, |p, cx| {
                    p.write(crate::comments::rows::Writing::New(at), window, cx)
                });
            }),
        format!(
            "add-comment:{}{}",
            at.line,
            if at.side == crate::comments::data::CommentSide::Old {
                "-"
            } else {
                ""
            }
        ),
    )
    .into_any_element()
}

/// One bar of the hover's `+`, seen only while the line is pointed at.
fn bar(left: f32, top: f32, w: f32, h: f32, pal: Palette) -> Div {
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(w))
        .h(px(h))
        .group_hover("line", move |s| s.bg(pal.bg))
}

/// The line's text in syntax colors. Names Ctrl+click can follow are
/// pieces of their own, underlined while Ctrl is held.
fn pieces(ix: usize, code: &Code, sel: Selected, look: &Look) -> Vec<AnyElement> {
    let pal = look.pal;
    // The row's index in the diff's rows, under the sections.
    let row = ix.saturating_sub(look.above);
    // The words that changed, on a stronger ground than their line. What
    // find marks goes over them, and what is selected over all.
    let strong = match code.kind {
        LineKind::Removed => pal.removed.opacity(0.28),
        _ => pal.added.opacity(0.28),
    };
    let changed = code.changed.iter().map(|r| (r.clone(), strong)).collect();
    let found = look.found.iter().flat_map(|f| f.on(row));
    let found = found
        .map(|(r, here)| (r, super::find::ground(here)))
        .collect();
    let picked = sel.iter().map(|(s, _)| (s.clone(), look.selection_bg));
    let grounds = links::on_top(vec![changed, found, picked.collect()]);
    let styled = |range: std::ops::Range<usize>| {
        let colors = links::clip(&code.colors, range.clone())
            .into_iter()
            .map(|(r, syntax)| (r, pal.syntax.style(syntax)));
        let grounds = links::clip(&grounds, range.clone())
            .into_iter()
            .map(|(r, ground)| {
                let style = HighlightStyle {
                    background_color: Some(ground),
                    ..Default::default()
                };
                (r, style)
            });
        let lit: Vec<_> = combine_highlights(colors, grounds).collect();
        StyledText::new(code.text[range].to_string()).with_highlights(lit)
    };
    if let Some(e) = &look.excerpts {
        return marked(code, e, look, styled);
    }
    let no = code.no(look.side);
    let found = no.and_then(|no| look.defs.get(&no));
    // Names defined here, on the new side: a click lists their uses.
    let defined = no
        .filter(|_| look.side == Side::New)
        .and_then(|no| look.defined.get(&no));
    if found.is_none() && defined.is_none() {
        return vec![styled(0..code.text.len()).into_any_element()];
    }
    let empty = HashMap::new();
    let found = found.unwrap_or(&empty);
    let mut names: Vec<&str> = found.keys().map(String::as_str).collect();
    // A name used here goes to its definition, not to its uses.
    names.extend(
        defined
            .into_iter()
            .flatten()
            .map(String::as_str)
            .filter(|n| !found.contains_key(*n)),
    );
    names.sort_unstable();
    names.dedup();
    let mut out = Vec::new();
    let mut at = 0;
    for (k, (range, name)) in links::name_places(&code.text, &names)
        .into_iter()
        .enumerate()
    {
        if range.start > at {
            out.push(styled(at..range.start).into_any_element());
        }
        let def = found.get(name).cloned();
        let (line, owned) = (no.unwrap_or_default(), name.to_string());
        let id = ElementId::NamedInteger("def".into(), ((ix as u64) << 16) | k as u64);
        let panel = look.panel.clone();
        let el = div()
            .id(id)
            .when(look.following, |el| {
                el.cursor_pointer()
                    .underline()
                    .text_decoration_color(pal.accent)
                    .hover(move |el| el.text_color(pal.accent))
            })
            .child(styled(range.clone()))
            // Keeps the name for the line's menu, which opens next.
            .on_mouse_down(MouseButton::Right, {
                let panel = look.panel.clone();
                let (def, name) = (def.clone(), owned.clone());
                move |e, _, cx| {
                    let pressed = super::line_menu::PressedName {
                        at: e.position,
                        name: name.clone(),
                        def: def.clone(),
                        line,
                    };
                    let _ = panel.update(cx, |p, _| p.press_name(pressed));
                }
            })
            .on_click(move |e, _, cx| {
                if !e.modifiers().secondary(cx) {
                    return;
                }
                let (def, name, at) = (def.clone(), owned.clone(), e.position());
                // A drag from the name selected it: no jump.
                let _ = panel.update(cx, |p, cx| {
                    if p.selects() {
                        return;
                    }
                    match def {
                        Some(def) => p.follow(def, at, cx),
                        None => p.open_uses(name, line, at, cx),
                    }
                });
            });
        let spot_id = if found.contains_key(name) {
            format!("def:{name}")
        } else {
            format!("uses:{name}")
        };
        out.push(spot(el, spot_id).into_any_element());
        at = range.end;
    }
    if at < code.text.len() || out.is_empty() {
        out.push(styled(at..code.text.len()).into_any_element());
    }
    out
}

/// An excerpt's line, with the names it uses outlined on a marked line.
/// The outline sits over the text, so it moves nothing.
fn marked(
    code: &Code,
    e: &super::outside::Excerpts,
    look: &Look,
    styled: impl Fn(std::ops::Range<usize>) -> StyledText,
) -> Vec<AnyElement> {
    let hit = code.new_no.is_some_and(|n| e.hits.contains(&n));
    let names: Vec<&str> = e.marks.iter().map(String::as_str).collect();
    if !hit || names.is_empty() {
        return vec![styled(0..code.text.len()).into_any_element()];
    }
    let accent = look.pal.accent;
    let mut out = Vec::new();
    let mut at = 0;
    for (range, _) in links::name_places(&code.text, &names) {
        if range.start > at {
            out.push(styled(at..range.start).into_any_element());
        }
        out.push(
            div()
                .relative()
                .child(styled(range.clone()))
                .child(
                    div()
                        .absolute()
                        .top(px(1.0))
                        .bottom(px(1.0))
                        .left(px(-2.0))
                        .right(px(-2.0))
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(accent),
                )
                .into_any_element(),
        );
        at = range.end;
    }
    if at < code.text.len() || out.is_empty() {
        out.push(styled(at..code.text.len()).into_any_element());
    }
    out
}
