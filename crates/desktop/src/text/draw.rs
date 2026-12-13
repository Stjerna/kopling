//! Draws laid-out text with GPUI: one [`Line`] a row. `code` in a small
//! box in the code font, **bold** bold, links in the accent color, code
//! blocks in a box of their own.
//!
//! To use it: lay the text out with [`crate::text::wrap`] and a
//! [`Fonts`] measure, at the width the text gets, then draw each line
//! with [`line`] in a row as tall as you like.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::select::Selectable;
use super::{Line, LineKind, Measure, Style};
use crate::theme::Palette;

/// The text's fonts, and what the text system says of their widths.
pub struct Fonts<'a> {
    text: &'a TextSystem,
    plain: FontId,
    strong: FontId,
    mono: FontId,
    /// The text's size. Code is 0.88 of it.
    pub size: Pixels,
}

/// What a click on a link does, with its target.
pub type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// How text looks: its colors, fonts and size.
#[derive(Clone)]
pub struct Look {
    pub pal: Palette,
    pub mono: SharedString,
    pub size: Pixels,
    /// Links are plain text without it.
    pub on_link: Option<OnLink>,
}

impl<'a> Fonts<'a> {
    /// `family` at `size`, and `mono` for code. `text` is the app's
    /// (`cx.text_system()`); the families are gpui-component's theme's.
    pub fn new(
        text: &'a TextSystem,
        family: SharedString,
        mono: SharedString,
        size: Pixels,
    ) -> Fonts<'a> {
        let base = font(family);
        let strong = Font {
            weight: FontWeight::SEMIBOLD,
            ..base.clone()
        };
        let code = Font {
            family: mono,
            ..base.clone()
        };
        Fonts {
            plain: text.resolve_font(&base),
            strong: text.resolve_font(&strong),
            mono: text.resolve_font(&code),
            text,
            size,
        }
    }
}

/// The size of code inside text: 0.88em.
fn code_size(size: Pixels) -> Pixels {
    size * 0.88
}

impl Measure for Fonts<'_> {
    fn width(&self, text: &str, style: Style, heading: bool) -> f32 {
        let (font, size) = match style {
            Style::Code => (self.mono, code_size(self.size)),
            _ if heading => (self.strong, self.size),
            Style::Strong => (self.strong, self.size),
            Style::Plain | Style::Link => (self.plain, self.size),
        };
        text.chars()
            .map(|c| {
                self.text
                    .advance(font, size, c)
                    .map_or(size.as_f32() * 0.6, |a| a.width.as_f32())
            })
            .sum()
    }

    fn code_pad(&self) -> f32 {
        // 5 px each side, and the border.
        12.0
    }

    fn hang(&self) -> f32 {
        20.0
    }
}

/// One laid-out line, as a row's content. It fills the row's height and
/// centers its text.
pub fn line(line: &Line, look: &Look) -> Div {
    drawn(line, look, None)
}

/// Where a selectable line goes: its id, its place in reading order
/// (`select::order`), and the font around it.
pub struct Selecting {
    pub id: ElementId,
    pub order: u64,
    pub base: Font,
}

/// [`line`], that you can select and copy, as one of the lines of a
/// text drawn a row each, like a comment in the diff. Each line is a
/// text of its own, in reading order, so a copy of several has a line
/// break after each. `code` shows on a shaded ground, without the box.
pub fn selectable_line(line: &Line, look: &Look, at: Selecting) -> Div {
    drawn(line, look, Some(at))
}

fn drawn(line: &Line, look: &Look, select: Option<Selecting>) -> Div {
    let pal = look.pal;
    // The line's text, selectable, when it is.
    let selectable = |select: Selecting, block: super::Block, bold: bool| {
        let base = Font {
            weight: if bold {
                FontWeight::SEMIBOLD
            } else {
                select.base.weight
            },
            ..select.base
        };
        let (text, runs) = flowing_runs(&[block], &base, look, false);
        Selectable::new(select.id, text, runs).order(select.order)
    };
    let row = div()
        .flex()
        .items_center()
        .h_full()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(look.size);
    match &line.kind {
        LineKind::Space => row,
        LineKind::Code {
            first,
            last,
            suggested,
        } => row.child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .h_full()
                .px(px(8.0))
                .bg(if *suggested {
                    pal.added_bg
                } else {
                    pal.surface_2
                })
                .border_x_1()
                .border_color(if *suggested { pal.added } else { pal.border })
                .when(*first, |el| el.border_t_1().rounded_t(px(6.0)))
                .when(*last, |el| el.border_b_1().rounded_b(px(6.0)))
                .font_family(look.mono.clone())
                .text_size(px(12.0))
                .overflow_hidden()
                .map(|el| match select {
                    Some(at) => {
                        let text = line.spans.iter().map(|s| s.text.as_str()).collect();
                        let block = if *suggested {
                            super::Block::Suggestion(vec![text])
                        } else {
                            super::Block::Code(vec![text])
                        };
                        el.child(selectable(at, block, false))
                    }
                    None => el.children(line.spans.first().map(|s| s.text.clone())),
                }),
        ),
        LineKind::Text {
            heading,
            marker,
            hang,
        } => row
            .when(*heading, |el| el.font_weight(FontWeight::SEMIBOLD))
            .when(*hang, |el| {
                el.child(
                    div()
                        .w(px(20.0))
                        .flex_none()
                        .text_color(pal.muted)
                        .children(marker.clone()),
                )
            })
            .map(|el| match select {
                Some(at) => el.child(selectable(
                    at,
                    super::Block::Text {
                        spans: line.spans.clone(),
                        heading: *heading,
                        marker: None,
                    },
                    *heading,
                )),
                None => el.children(
                    line.spans
                        .iter()
                        .enumerate()
                        .map(|(i, s)| piece(i, s, look)),
                ),
            }),
    }
}

/// One stretch of a line, in its style.
fn piece(i: usize, s: &super::Span, look: &Look) -> AnyElement {
    let pal = look.pal;
    match s.style {
        Style::Plain => div().flex_none().child(s.text.clone()).into_any_element(),
        Style::Strong => div()
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .child(s.text.clone())
            .into_any_element(),
        Style::Code => div()
            .flex_none()
            .px(px(5.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(pal.border)
            .bg(pal.surface_2)
            .font_family(look.mono.clone())
            .text_size(code_size(look.size))
            .line_height(code_size(look.size) * 1.35)
            .child(s.text.clone())
            .into_any_element(),
        Style::Link => {
            let link = div()
                .id(("text-link", i))
                .flex_none()
                .text_color(pal.accent)
                .child(s.text.clone());
            match (&look.on_link, &s.link) {
                (Some(on), Some(target)) => {
                    let (on, target) = (on.clone(), target.clone());
                    link.cursor_pointer()
                        .hover(|el| el.underline())
                        .on_click(move |_, window, cx| on(&target, window, cx))
                        .into_any_element()
                }
                _ => link.into_any_element(),
            }
        }
    }
}

/// Blocks as one text that wraps by itself, for a place whose rows may
/// grow, like a list item. Line breaks stay. Code shows in the code font
/// on a shaded ground, without the box. `base` is the font around it.
/// You can select it and copy it: `id` keeps its selection, unique among
/// its siblings.
pub fn flowing(
    id: impl Into<ElementId>,
    blocks: &[super::Block],
    base: &Font,
    look: &Look,
) -> Selectable {
    flowing_struck(id, blocks, base, look, false)
}

/// [`flowing`], with a line through it all when `struck`, as a ticked
/// flag's reason.
pub fn flowing_struck(
    id: impl Into<ElementId>,
    blocks: &[super::Block],
    base: &Font,
    look: &Look,
    struck: bool,
) -> Selectable {
    let (text, runs) = flowing_runs(blocks, base, look, struck);
    Selectable::new(id, text, runs)
}

/// [`flowing`] that you can't select, for a place you click, like a
/// row in a list.
pub fn flowing_styled(
    blocks: &[super::Block],
    base: &Font,
    look: &Look,
    struck: bool,
) -> StyledText {
    let (text, runs) = flowing_runs(blocks, base, look, struck);
    StyledText::new(text).with_runs(runs)
}

/// [`flowing`]'s text, and its runs of fonts and colors.
fn flowing_runs(
    blocks: &[super::Block],
    base: &Font,
    look: &Look,
    struck: bool,
) -> (String, Vec<TextRun>) {
    let strike = struck.then(|| StrikethroughStyle {
        thickness: px(1.0),
        color: Some(look.pal.text),
    });
    let pal = look.pal;
    let mono = Font {
        family: look.mono.clone(),
        ..base.clone()
    };
    let strong = Font {
        weight: FontWeight::SEMIBOLD,
        ..base.clone()
    };
    let mut text = String::new();
    let mut runs: Vec<TextRun> = Vec::new();
    let mut push = |text: &mut String, piece: &str, font: &Font, color: Hsla, bg: Option<Hsla>| {
        if piece.is_empty() {
            return;
        }
        text.push_str(piece);
        runs.push(TextRun {
            len: piece.len(),
            font: font.clone(),
            color,
            background_color: bg,
            underline: None,
            strikethrough: strike,
        });
    };
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            push(&mut text, "\n", base, pal.text, None);
        }
        match block {
            super::Block::Space => {}
            super::Block::Code(lines) => {
                push(
                    &mut text,
                    &lines.join("\n"),
                    &mono,
                    pal.text,
                    Some(pal.surface_2),
                );
            }
            super::Block::Suggestion(lines) => {
                push(
                    &mut text,
                    &lines.join("\n"),
                    &mono,
                    pal.text,
                    Some(pal.added_bg),
                );
            }
            super::Block::Text { spans, marker, .. } => {
                if let Some(m) = marker {
                    push(&mut text, &format!("{m} "), base, pal.muted, None);
                }
                for s in spans {
                    match s.style {
                        Style::Plain => push(&mut text, &s.text, base, pal.text, None),
                        Style::Strong => push(&mut text, &s.text, &strong, pal.text, None),
                        Style::Link => push(&mut text, &s.text, base, pal.accent, None),
                        Style::Code => {
                            push(&mut text, &s.text, &mono, pal.text, Some(pal.surface_2))
                        }
                    }
                }
            }
        }
    }
    (text, runs)
}
