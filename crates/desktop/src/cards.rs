//! The canvas's cards and boxes. What each says is in [`face`], worked
//! out once per layout. Here it is only drawn, each frame, at the zoom's
//! size.
//!
//! A card or box says all it says at every zoom, its title too: further
//! out, it is only smaller.
//!
//! Other features add their marks to a file's card in [`marks`]: one line
//! each.

pub mod face;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::graph::SymbolChange;
use crate::repo::model::Model;
use crate::theme::Palette;
use face::{BatchFace, Below, DirFace, DirKind, FileFace, OutsideFace, Stats, SymbolFace};

/// Where a node shows on screen, inside the canvas, and the zoom.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub z: f32,
}

impl Place {
    pub(crate) fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(point(px(self.x), px(self.y)), size(px(self.w), px(self.h)))
    }

    /// `v` canvas pixels on screen.
    pub(crate) fn s(&self, v: f32) -> Pixels {
        px(v * self.z)
    }

    /// The place grown by `by` screen pixels on each side.
    fn grown(&self, by: f32) -> Place {
        Place {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2.0 * by,
            h: self.h + 2.0 * by,
            z: self.z,
        }
    }
}

/// How a card shows: picked, faded, under the mouse.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub selected: bool,
    pub dim: bool,
    pub hover: bool,
}

/// A small mark on a card, like a reading number or a comment count:
/// text in a pill.
pub struct Mark {
    pub text: SharedString,
    pub color: Hsla,
    pub fill: Option<Hsla>,
    pub border: Option<Hsla>,
}

/// What other features add to a file's card, each in its place.
#[derive(Default)]
pub struct Marks {
    /// Before the status, like the reading number or ✓ (`reading`).
    pub lead: Vec<Mark>,
    /// Before the stats, like the summary's flag (`summary`) or a
    /// comment count (`comments`).
    pub end: Vec<Mark>,
    /// Right of the name, like the button that opens the functions
    /// (`functions`). A click on it is the canvas's to catch.
    pub after_name: Option<Mark>,
    /// A ring around the card, like for one that just changed (`live`).
    pub ring: Option<Hsla>,
    /// The name and symbols in the muted color, like a reviewed file.
    pub muted: bool,
}

/// The marks on the card of the file at `path`. Called for each card
/// that shows, each frame: keep it to lookups. A feature adds one line:
/// `crate::FEATURE::mark(model, path, pal, &mut marks);`
pub fn marks(model: &Model, path: &str, pal: &Palette) -> Marks {
    let mut marks = Marks::default();
    crate::functions::mark(model, path, pal, &mut marks);
    crate::live::mark(model, path, pal, &mut marks);
    crate::summary::mark(model, path, pal, &mut marks);
    crate::findings::mark(model, path, pal, &mut marks);
    crate::reading::mark(model, path, pal, &mut marks);
    marks
}

/// The text styles a card needs from the app.
#[derive(Clone)]
pub struct Fonts {
    pub mono: SharedString,
}

/// What a frame draws for the cards and boxes. Shapes are painted by
/// hand, as quads in a layer, which is far cheaper than an element
/// each: boxes under the lines, cards over them. Only text is elements.
/// Places are in the canvas, before its place in the window.
#[derive(Default)]
pub struct Sink {
    pub boxes: Vec<PaintQuad>,
    pub cards: Vec<PaintQuad>,
    /// Text, over the cards.
    pub texts: Vec<Div>,
}

impl Sink {
    /// Paints the shapes in `layer`, moved to the canvas's place.
    pub fn paint(quads: Vec<PaintQuad>, bounds: Bounds<Pixels>, window: &mut Window) {
        window.paint_layer(bounds, |window| {
            for mut q in quads {
                q.bounds.origin += bounds.origin;
                window.paint_quad(q);
            }
        });
    }
}

/// A shape at `p`, with rounded corners and a border.
pub(crate) fn shape(
    p: Place,
    radius: f32,
    bg: Hsla,
    border: f32,
    color: Hsla,
    style: BorderStyle,
) -> PaintQuad {
    quad(p.bounds(), px(radius), bg, px(border), color, style)
}

/// A color, faded when its card is.
pub(crate) fn fade(color: Hsla, dim: bool) -> Hsla {
    if dim { color.opacity(0.3) } else { color }
}

/// A selected card's ring and halo, the same size on screen however far
/// out.
pub(crate) fn selection(out: &mut Vec<PaintQuad>, p: Place, radius: f32, pal: &Palette) {
    let q = p.z.max(1.0);
    let none = gpui_kit::transparent_black();
    out.push(shape(
        p.grown(7.0 * q),
        radius * p.z + 7.0 * q,
        pal.accent.opacity(0.18),
        0.0,
        none,
        BorderStyle::Solid,
    ));
    out.push(shape(
        p.grown(4.5 * q),
        radius * p.z + 4.5 * q,
        none,
        2.5 * q,
        pal.accent,
        BorderStyle::Solid,
    ));
}

/// A card's body: its background and border, and its status stripe.
pub(crate) fn body(
    out: &mut Vec<PaintQuad>,
    p: Place,
    bg: Hsla,
    border: Hsla,
    style: BorderStyle,
    stripe: Option<Hsla>,
) {
    let r = 8.0 * p.z;
    let Some(color) = stripe else {
        out.push(shape(p, r, bg, 1.0, border, style));
        return;
    };
    // The stripe is the card's left border, so it bends round the
    // corners at any zoom. The other three borders go on a second quad:
    // a quad has one border color.
    let w = (4.0 * p.z).max(1.5);
    let edges = |left: f32, rest: f32| Edges {
        top: px(rest),
        right: px(rest),
        bottom: px(rest),
        left: px(left),
    };
    out.push(quad(p.bounds(), px(r), bg, edges(w, 0.0), color, style));
    let none = gpui_kit::transparent_black();
    out.push(quad(
        p.bounds(),
        px(r),
        none,
        edges(0.0, 1.0),
        border,
        style,
    ));
}

/// The bar of added against removed lines, along the bottom.
fn change_bar(
    out: &mut Vec<PaintQuad>,
    p: Place,
    added: u32,
    removed: u32,
    dim: bool,
    pal: &Palette,
) {
    let total = added + removed;
    let width = p.w - 28.0 * p.z;
    if total == 0 || width < 2.0 {
        return;
    }
    let plus = width * added as f32 / total as f32;
    let h = (4.0 * p.z).max(1.5);
    let (x, y) = (p.x + 16.0 * p.z, p.y + p.h - 8.0 * p.z - h);
    let bar = |x: f32, w: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    if added > 0 {
        out.push(fill(bar(x, plus), fade(pal.added, dim)));
    }
    if removed > 0 {
        out.push(fill(bar(x + plus, width - plus), fade(pal.removed, dim)));
    }
}

pub(crate) fn pill(mark: &Mark, p: &Place) -> Div {
    div()
        .flex_none()
        .px(p.s(5.0))
        .rounded(p.s(9.0))
        .text_color(mark.color)
        .when_some(mark.fill, |el, fill| el.bg(fill))
        .when_some(mark.border, |el, b| el.border_1().border_color(b))
        .child(mark.text.clone())
}

/// A line of text in a card, cut short with "…" to fit: `top` and
/// `height` from the card's top, at `size`, all in canvas pixels.
fn line(p: &Place, top: f32, height: f32, size: f32) -> Div {
    div()
        .absolute()
        .left(px(p.x + 16.0 * p.z))
        .top(px(p.y + top * p.z))
        .w(px(p.w - 28.0 * p.z))
        .h(p.s(height))
        .text_size(p.s(size))
        .line_height(p.s(height))
        .truncate()
}

/// A changed file's card. Opened to show its functions, it is a box
/// around them, under the lines, with its header on top.
#[allow(clippy::too_many_arguments)]
pub fn file_card(
    out: &mut Sink,
    f: &FileFace,
    p: Place,
    look: Look,
    marks: &Marks,
    fonts: &Fonts,
    pal: &Palette,
) {
    let dim = look.dim;
    // An opened card holds function cards and the lines between them:
    // it goes under the lines.
    let shapes = if f.opened {
        &mut out.boxes
    } else {
        &mut out.cards
    };
    if look.selected {
        selection(shapes, p, 8.0, pal);
    }
    if let Some(color) = marks.ring {
        // A band 6 px wide around the card: a glow.
        let q = p.z.max(1.0);
        let none = gpui_kit::transparent_black();
        let r = 8.0 * p.z + 6.0 * q;
        shapes.push(shape(
            p.grown(6.0 * q),
            r,
            none,
            6.0 * q,
            color,
            BorderStyle::Solid,
        ));
    }
    let border = if look.hover {
        pal.accent
    } else {
        pal.card_edge()
    };
    let stripe = fade(pal.status(&f.status), dim);
    // `.file-node.opened`: the surface, a little toward the background.
    let bg = if f.opened {
        pal.surface.blend(pal.bg.opacity(0.3))
    } else {
        pal.surface
    };
    body(
        shapes,
        p,
        fade(bg, dim),
        fade(border, dim),
        BorderStyle::Solid,
        Some(stripe),
    );
    if !f.opened {
        change_bar(shapes, p, f.additions, f.deletions, dim, pal);
    }
    let name_color = if f.deleted || marks.muted {
        pal.muted
    } else {
        pal.text
    };
    let faded = |el: Div| el.when(dim, |el| el.opacity(0.3));
    out.texts.push(faded(file_top(f, &p, marks, fonts, pal)));
    let room = marks
        .after_name
        .as_ref()
        .map_or(0.0, |m| face::button_width(&m.text) + 8.0);
    out.texts.push(faded(file_name(f, &p, room, name_color)));
    if let Some(mark) = &marks.after_name {
        after_name(out, mark, &p, dim);
    }
    if let Some(below) = f.below.as_ref().filter(|_| !f.opened) {
        let el = line(&p, 48.5, 18.0, 12.0)
            .font_family(fonts.mono.clone())
            .text_color(pal.muted);
        let el = match below {
            Below::Symbols(names) => el.child(names.clone()),
            Below::Tests(name) => {
                let text: SharedString = format!("Tests {name}").into();
                let strong = HighlightStyle {
                    color: Some(name_color),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                };
                let range = 6..text.len();
                el.child(StyledText::new(text).with_highlights([(range, strong)]))
            }
        };
        out.texts.push(faded(el));
    }
}

/// The top row: marks, status and tag on the left; marks and stats on
/// the right.
fn file_top(f: &FileFace, p: &Place, marks: &Marks, fonts: &Fonts, pal: &Palette) -> Div {
    let stats = match &f.stats {
        Stats::Binary => div().child("binary"),
        Stats::Lines { plus, minus } => {
            let text: SharedString = format!("{plus} {minus}").into();
            let mut lit = Vec::new();
            if f.additions > 0 {
                lit.push((0..plus.len(), pal.added.into()));
            }
            if f.deletions > 0 {
                lit.push((plus.len() + 1..text.len(), pal.removed.into()));
            }
            div().child(StyledText::new(text).with_highlights(lit))
        }
    };
    line(p, 8.0, 18.0, 12.0)
        .flex()
        .items_center()
        .gap(p.s(6.0))
        .children(marks.lead.iter().map(|m| pill(m, p)))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(pal.status(&f.status))
                .child(f.status_label.clone()),
        )
        .child(div().flex_1())
        .children(marks.end.iter().map(|m| pill(m, p)))
        .child(
            stats
                .flex_none()
                .font_family(fonts.mono.clone())
                .text_color(pal.muted),
        )
}

/// The name, leaving `room` canvas pixels on its right for a button.
fn file_name(f: &FileFace, p: &Place, room: f32, color: Hsla) -> Div {
    line(p, face::NAME_TOP, face::NAME_HEIGHT, 15.0)
        .w(px(p.w - (28.0 + room) * p.z))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .when(f.deleted, |el| el.line_through())
        .child(f.name.clone())
}

/// The button right of the name, like the one that opens the functions:
/// its pill painted, its text one element. Where `face::button_at` says,
/// so a click finds it.
fn after_name(out: &mut Sink, mark: &Mark, p: &Place, dim: bool) {
    let (x, y, w, h) = face::button_at(p.w / p.z, &mark.text);
    let r = Place {
        x: p.x + x * p.z,
        y: p.y + y * p.z,
        w: w * p.z,
        h: h * p.z,
        z: p.z,
    };
    let none = gpui_kit::transparent_black();
    out.cards.push(shape(
        r,
        r.h / 2.0,
        fade(mark.fill.unwrap_or(none), dim),
        if mark.border.is_some() { 1.0 } else { 0.0 },
        fade(mark.border.unwrap_or(none), dim),
        BorderStyle::Solid,
    ));
    out.texts.push(
        div()
            .absolute()
            .left(px(r.x))
            .top(px(r.y))
            .w(px(r.w))
            .h(px(r.h))
            .text_size(p.s(face::BUTTON_TEXT))
            .line_height(px(r.h))
            .text_center()
            .text_color(mark.color)
            .when(dim, |el| el.opacity(0.3))
            .child(mark.text.clone()),
    );
}

/// A file outside the diff, or a controller outside it.
pub fn outside_card(
    out: &mut Sink,
    o: &OutsideFace,
    p: Place,
    look: Look,
    fonts: &Fonts,
    pal: &Palette,
) {
    if look.selected {
        selection(&mut out.cards, p, 8.0, pal);
    }
    let dim = look.dim;
    let border = if look.hover { pal.accent } else { pal.muted };
    body(
        &mut out.cards,
        p,
        fade(pal.surface.opacity(0.6), dim),
        fade(border, dim),
        BorderStyle::Dashed,
        None,
    );
    let faded = |el: Div| el.when(dim, |el| el.opacity(0.3));
    let label = line(&p, 8.0, 16.8, 12.0)
        .text_color(pal.muted)
        .child(o.label.clone());
    let name = line(&p, 24.8, 22.5, 15.0)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(pal.muted)
        .child(o.name.clone());
    let names = line(&p, 47.3, 16.8, 12.0)
        .font_family(fonts.mono.clone())
        .text_color(pal.muted)
        .child(o.names.clone());
    out.texts.extend([label, name, names].map(faded));
}

/// Files with the same edit, as one card: a stack, two edges peeking out
/// below.
pub fn batch_card(out: &mut Sink, b: &BatchFace, p: Place, look: Look, pal: &Palette) {
    let dim = look.dim;
    let (bg, edge) = (fade(pal.surface, dim), fade(pal.card_edge(), dim));
    for peek in [6.0, 3.0] {
        let under = Place {
            y: p.y + peek * p.z,
            ..p
        };
        body(&mut out.cards, under, bg, edge, BorderStyle::Solid, None);
    }
    let border = if look.hover { pal.accent } else { pal.border };
    body(
        &mut out.cards,
        p,
        bg,
        fade(border, dim),
        BorderStyle::Solid,
        None,
    );
    let text: SharedString = format!("{} in {}", b.label, b.files).into();
    let faded = |el: Div| el.when(dim, |el| el.opacity(0.3));
    let label = line(&p, 8.0, 18.0, 12.0)
        .left(px(p.x + 12.0 * p.z))
        .text_color(pal.muted)
        .child("Same edit");
    let text = div()
        .absolute()
        .left(px(p.x + 12.0 * p.z))
        .top(px(p.y + 28.0 * p.z))
        .w(px(p.w - 24.0 * p.z))
        .text_size(p.s(13.0))
        .line_height(p.s(18.0))
        .text_color(pal.text)
        .line_clamp(2)
        .child(text);
    out.texts.extend([label, text].map(faded));
}

/// A changed function inside an opened file: its sign, its name, and
/// its kind.
pub fn symbol_card(
    out: &mut Sink,
    s: &SymbolFace,
    p: Place,
    look: Look,
    fonts: &Fonts,
    pal: &Palette,
) {
    let dim = look.dim;
    let border = if look.hover { pal.accent } else { pal.border };
    out.cards.push(shape(
        p,
        6.0 * p.z,
        fade(pal.surface, dim),
        1.0,
        fade(border, dim),
        BorderStyle::Solid,
    ));
    let removed = s.change == SymbolChange::Removed;
    let sign_color = match s.change {
        SymbolChange::Added => pal.added,
        SymbolChange::Modified => pal.modified,
        SymbolChange::Removed => pal.removed,
    };
    let text: SharedString = format!("{} {}", s.sign, s.name).into();
    let sign = HighlightStyle {
        color: Some(sign_color),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let mut lit = vec![(0..s.sign.len(), sign)];
    if removed {
        lit.push((
            s.sign.len() + 1..text.len(),
            HighlightStyle {
                strikethrough: Some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(pal.muted),
                }),
                ..Default::default()
            },
        ));
    }
    let name = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .font_family(fonts.mono.clone())
        .text_size(p.s(12.0))
        .text_color(if removed { pal.muted } else { pal.text })
        .child(StyledText::new(text).with_highlights(lit));
    out.texts.push(
        div()
            .absolute()
            .left(px(p.x + 10.0 * p.z))
            .top(px(p.y))
            .w(px(p.w - 20.0 * p.z))
            .h(px(p.h))
            .flex()
            .items_center()
            .gap(p.s(8.0))
            .line_height(p.s(18.0))
            .child(name)
            .child(
                div()
                    .flex_none()
                    .text_size(p.s(11.0))
                    .text_color(pal.muted)
                    .child(s.kind.clone()),
            )
            .when(dim, |el| el.opacity(0.3)),
    );
}

/// A box's title: in the box, at the zoom's size, as the cards.
fn box_title(p: &Place) -> Div {
    div()
        .absolute()
        .left(px(p.x + 16.0 * p.z))
        .top(px(p.y + 10.0 * p.z))
        .w(px(p.w - 32.0 * p.z))
        .text_size(p.s(13.0))
        .line_height(p.s(19.5))
        .truncate()
}

/// A folder box, or the repo's root, with its title in it.
/// `dim` fades it with its files.
pub fn dir_box(out: &mut Sink, d: &DirFace, p: Place, dim: bool, fonts: &Fonts, pal: &Palette) {
    let root = d.kind == DirKind::Root;
    let none = gpui_kit::transparent_black();
    let border = fade(pal.border, dim);
    out.boxes.push(if root {
        shape(p, 12.0 * p.z, none, 1.0, border, BorderStyle::Solid)
    } else {
        let bg = fade(pal.surface_2.opacity(0.4), dim);
        shape(p, 12.0 * p.z, bg, 1.0, border, BorderStyle::Dashed)
    });
    let title = box_title(&p).when(dim, |el| el.opacity(0.3));
    out.texts.push(match d.kind {
        DirKind::Root => title
            .text_size(p.s(15.0))
            .font_weight(FontWeight::BOLD)
            .text_color(pal.text)
            .child(d.title.clone()),
        DirKind::Folder => title
            .font_family(fonts.mono.clone())
            .text_color(pal.muted)
            .child(d.title.clone()),
    });
}

/// An open group of files with the same edit: a box around their cards,
/// whose title closes it.
pub fn batch_box(out: &mut Sink, b: &BatchFace, p: Place, dim: bool, pal: &Palette) {
    let text: SharedString = format!("{} {} ▴", b.label, b.files).into();
    let bg = fade(pal.surface_2.opacity(0.4), dim);
    out.boxes.push(shape(
        p,
        12.0 * p.z,
        bg,
        1.0,
        fade(pal.border, dim),
        BorderStyle::Dashed,
    ));
    out.texts.push(
        box_title(&p)
            .when(dim, |el| el.opacity(0.3))
            .text_color(pal.muted)
            .child(text),
    );
}

/// A repo's box, when the canvas shows several, with its key and its
/// range on top. A click on the title picks the repo's range.
#[allow(clippy::too_many_arguments)]
pub fn repo_box(
    out: &mut Sink,
    name: &SharedString,
    range: Option<String>,
    color: Hsla,
    pal: &Palette,
    p: Place,
    dim: bool,
) {
    let none = gpui_kit::transparent_black();
    out.boxes.push(shape(
        p,
        16.0 * p.z,
        none,
        1.5,
        fade(color, dim),
        BorderStyle::Solid,
    ));
    out.texts.push(
        box_title(&p)
            .when(dim, |el| el.opacity(0.3))
            .flex()
            .items_baseline()
            .gap(p.s(10.0))
            .text_size(p.s(18.0))
            .line_height(p.s(24.0))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(name.clone()),
            )
            .children(range.map(|r| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(p.s(14.0))
                    .text_color(pal.muted)
                    .child(r)
            })),
    );
}

/// A note by the mouse with what a card or box is, like its path.
pub fn hover_note(text: SharedString, at: Point<Pixels>, pal: &Palette) -> Div {
    div()
        .absolute()
        .left(at.x + px(12.0))
        .top(at.y + px(18.0))
        .max_w(px(480.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(pal.border)
        .bg(pal.surface)
        .shadow_md()
        .text_size(px(12.0))
        .text_color(pal.text)
        .child(text)
}
