//! Drawing the canvas: boxes, cards, links and their notes.

use super::*;
use crate::themes::logic::Decor;

impl CanvasView {
    /// The canvas: every box, card and line that shows.
    pub(super) fn canvas_area(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let started = Instant::now();
        let pal = Palette::of(window);
        self.sync_world(cx);
        if self.fit && self.world.is_some() {
            if self.bounds.get().is_some() {
                self.fit_now();
            } else {
                window.request_animation_frame();
            }
        }
        if !self.fit && self.world.is_some() {
            self.bench_step(window, cx);
            self.follow_resize(window, cx);
            self.keep_selected_in_view(window, cx);
            self.step_follow(window, cx);
            self.step_pan_glide(window);
            self.step_key_pan(window);
            self.step_fit_glide(window);
        }
        // Where each node is this frame, mid-glide or not.
        let t = match &self.glide {
            Some(g) => (g.start.elapsed().as_secs_f32() / GLIDE.as_secs_f32()).min(1.0),
            None => 1.0,
        };
        // The view glides along, and lands where it goes even when no
        // frame came while it moved.
        let ease = 1.0 - (1.0 - t).powi(3);
        if let Some(((pan0, zoom0), (pan1, zoom1))) = self.glide.as_ref().and_then(|g| g.view) {
            self.pan = pan0 + (pan1 - pan0) * ease;
            self.zoom = zoom0 + (zoom1 - zoom0) * ease;
        }
        if t < 1.0 {
            window.request_animation_frame();
        } else {
            self.glide = None;
        }
        // A card that just changed glows, fading out frame by frame.
        if crate::live::glowing(self.model.read(cx)) {
            window.request_animation_frame();
        }

        let bounds = self.bounds.clone();
        let mut root = div()
            .id("canvas")
            .when(self.pointing, |el| el.cursor(CursorStyle::PointingHand))
            .size_full()
            .relative()
            .overflow_hidden()
            // No background: the window's is behind it, and one more layer
            // that fills the canvas costs the GPU time each frame.
            .on_scroll(cx.listener(Self::on_scroll))
            .on_pinch(cx.listener(Self::on_pinch))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_down))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_up))
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                if !inside {
                    this.mouse = None;
                    this.pointing = false;
                }
                if !inside
                    && (this.hover.take().is_some()
                        | this.hover_row.take().is_some()
                        | this.hover_link.take().is_some())
                {
                    cx.notify();
                }
            }));

        let model = self.model.read(cx);
        let selected = model.selected.clone();
        let line_names = model.line_names;
        let Some(world) = &self.world else {
            let repo = &model.repo().path;
            let note = match &model.error {
                Some(e) => format!("Couldn't load {repo}: {e}"),
                None => format!("Loading {repo}…"),
            };
            return root
                .child(
                    canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .child(div().p_4().text_color(pal.muted).child(note));
        };

        let size = self.bounds.get().map_or(window.viewport_size(), |b| b.size);
        let (vw, vh) = (size.width.as_f32(), size.height.as_f32());
        let z = self.zoom;
        let arrows = z >= ARROW_ZOOM;
        let fonts = Fonts {
            mono: cx.theme().mono_font_family.clone(),
        };
        // A character's width in a card's code, at zoom 1: a click finds
        // the name under it from this.
        let text = window.text_system();
        let mono = Font {
            family: fonts.mono.clone(),
            ..window.text_style().font()
        };
        if let Ok(w) = text.ch_advance(text.resolve_font(&mono), px(diff_view::CODE_SIZE)) {
            self.char_w = w.as_f32();
        }
        let pointed_link = self
            .hover_link
            .as_ref()
            .and_then(|id| world.links.iter().find(|l| l.id == *id));
        let hovered = self.hover.as_ref().map(|h| h.id.as_str());
        // A held card or box, and all it holds, moved by the mouse.
        let held = self
            .held
            .as_ref()
            .filter(|h| Arc::ptr_eq(&h.world, world))
            .map(|h| (&h.moving, h.delta));
        let place = |i: usize, n: &Drawn| {
            let at = match &self.glide {
                Some(g) => g.from.get(&n.id).map_or(n.at, |from| from.lerp(n.at, ease)),
                None => n.at,
            };
            match held {
                Some((moving, (dx, dy))) if moving[i] => Rect {
                    x: at.x + dx,
                    y: at.y + dy,
                    ..at
                },
                _ => at,
            }
        };
        let on_screen = |r: Rect| {
            let p = self.to_screen(r.x, r.y);
            let (x, y, w, h) = (p.x.as_f32(), p.y.as_f32(), r.w * z, r.h * z);
            (x + w >= 0.0 && y + h >= 0.0 && x <= vw && y <= vh).then_some(Place { x, y, w, h, z })
        };

        let selected = selected.as_deref();
        // Filtered-out cards and lines fade, as cards away from the
        // selection do.
        let filtered = model.filtered().clone();
        // The selected card and those linked to it, worked out once a
        // frame.
        let near_set: Option<std::collections::HashSet<&str>> = selected.map(|s| {
            let mut set: std::collections::HashSet<&str> = world
                .links
                .iter()
                .filter_map(|l| {
                    if l.from == s {
                        Some(l.to.as_str())
                    } else if l.to == s {
                        Some(l.from.as_str())
                    } else {
                        None
                    }
                })
                .collect();
            set.insert(s);
            set
        });
        // With a repo lit, the rest is away from it.
        let lit_repo = model.lit_repo();
        let away = |path: &str| {
            lit_repo
                .as_ref()
                .is_some_and(|(_, key)| !path.starts_with(key.as_str()))
        };
        let near = |path: &str| {
            near_set.as_ref().is_none_or(|set| set.contains(path))
                && (path.starts_with("batch:") || !away(path))
        };

        // Boxes that hold a card near the selection: the others fade, as
        // the cards do. Only worked out while a card is selected.
        let mut near_boxes = std::collections::HashSet::new();
        if selected.is_some() {
            for n in &world.nodes {
                let card = matches!(n.kind, NodeKind::Batch { .. }) || n.kind.path().is_some();
                let path = n.kind.path().unwrap_or(n.id.as_str());
                if card && near(path) {
                    let mut up = n.parent;
                    while let Some(i) = up {
                        if !near_boxes.insert(i) {
                            break;
                        }
                        up = world.nodes[i].parent;
                    }
                }
            }
        }
        let box_dim = |i: usize, n: &crate::world::Drawn| {
            let away = match &n.kind {
                NodeKind::Repo { index } => lit_repo.as_ref().is_some_and(|(l, _)| l != index),
                NodeKind::Dir { dir, .. } => away(&format!("{dir}/")),
                _ => false,
            };
            away || (selected.is_some() && !near_boxes.contains(&i))
                || filtered.fades(&n.id, &n.kind)
        };

        // In Diff: the lines lit by the selected card or by the row under
        // the mouse, and the rows at their ends.
        let hover_row = self.hover_row.as_ref();
        let over = |l: &RowLine| hover_row.is_some_and(|(p, r)| l.meets(&world.links, p, *r));
        let line_lit = |l: &RowLine| {
            let link = &world.links[l.link];
            over(l) || selected.is_some_and(|s| link.from == s || link.to == s)
        };
        let lit_rows = if world.grouping == Grouping::Diff {
            diff_view::rows::lit_rows(&world.row_lines, &world.links, line_lit)
        } else {
            HashMap::new()
        };

        let mut sink = Sink::default();
        // Snow on the cards, over them all.
        let mut caps = Vec::new();
        let mut rects: HashMap<&str, (Rect, bool)> = HashMap::new();
        // What is held draws over the rest.
        let order: Vec<usize> = match held {
            Some((moving, _)) => (0..moving.len())
                .filter(|&i| !moving[i])
                .chain((0..moving.len()).filter(|&i| moving[i]))
                .collect(),
            None => (0..world.nodes.len()).collect(),
        };
        for i in order {
            let n = &world.nodes[i];
            let r = place(i, n);
            let moves = held.is_some_and(|(moving, _)| moving[i]);
            rects.insert(n.id.as_str(), (r, moves));
            let Some(p) = on_screen(r) else {
                continue;
            };
            let hover = hovered == Some(n.id.as_str());
            if pal.decor == Decor::Christmas && matches!(n.face, Face::File(_) | Face::Outside(_)) {
                let path = n.kind.path().unwrap_or(n.id.as_str());
                let dim = !near(path) || filtered.fades(&n.id, &n.kind);
                crate::decor::snow_cap(&mut caps, p, dim);
            }
            match (&n.face, &n.kind) {
                (Face::Repo { name }, NodeKind::Repo { index }) => {
                    let color = pal.repos[index % pal.repos.len()];
                    let range = model.repos.get(*index).and_then(|r| r.range.as_ref());
                    let range = range.map(|r| r.label());
                    let dim = box_dim(i, n);
                    cards::repo_box(&mut sink, name, range, color, &pal, p, dim);
                }
                (Face::Dir(d), _) => cards::dir_box(&mut sink, d, p, box_dim(i, n), &fonts, &pal),
                (Face::Symbol(s), NodeKind::Symbol { path, index }) => {
                    // Top to bottom, lines end at the file: the one under
                    // the mouse lights the functions it joins.
                    let joined = world.direction == Direction::Down
                        && pointed_link.is_some_and(|l| {
                            let symbols = model.file(path).map(|f| &f.symbols);
                            symbols
                                .and_then(|s| s.get(*index))
                                .is_some_and(|s| l.touches(path, &s.name, s.start_line, s.end_line))
                        });
                    let look = Look {
                        selected: false,
                        dim: !joined && (!near(path) || filtered.fades(&n.id, &n.kind)),
                        hover: hover || joined,
                    };
                    cards::symbol_card(&mut sink, s, p, look, &fonts, &pal)
                }
                (Face::Batch(b), NodeKind::Batch { open: true, .. }) => {
                    cards::batch_box(&mut sink, b, p, box_dim(i, n), &pal)
                }
                (Face::Batch(b), _) => {
                    let look = Look {
                        selected: false,
                        dim: !near(&n.id) || filtered.fades(&n.id, &n.kind),
                        hover,
                    };
                    cards::batch_card(&mut sink, b, p, look, &pal)
                }
                (Face::File(f), _) => {
                    let look = Look {
                        selected: selected == Some(&*f.path),
                        dim: !near(&f.path) || filtered.fades(&n.id, &n.kind),
                        hover,
                    };
                    if let Some(rows) = world.code.get(&*f.path) {
                        let mut marks = cards::marks(model, &f.path, &pal);
                        // No function view in Diff: the card shows the code.
                        marks.after_name = None;
                        let lit = lit_rows.get(&*f.path).map_or(&[][..], |r| r.as_slice());
                        // While Ctrl is held, the names a click follows.
                        let defs = self
                            .following
                            .then(|| model.file(&f.path))
                            .flatten()
                            .zip(model.graph.as_ref())
                            .map(|(file, g)| {
                                let out = g.edges.iter().filter(|e| e.from == *f.path);
                                let mut defs = crate::diff::links::definitions(file, out);
                                // Only names a card shows the file of.
                                for names in defs.values_mut() {
                                    names.retain(|_, d| world.code.contains_key(&d.path));
                                }
                                (defs, file.new_path.is_none())
                            });
                        let flash = self.flash.as_ref().and_then(|(path, row, t)| {
                            let left = 1.0 - t.elapsed().as_secs_f32() / FLASH.as_secs_f32();
                            (path.as_str() == &*f.path && left > 0.0).then_some((*row, left))
                        });
                        let follow = diff_view::CardFollow {
                            names: defs.as_ref().map(|(d, old)| (d, *old)),
                            char_w: self.char_w,
                            flash,
                        };
                        crate::diff_view::card(
                            &mut sink, f, rows, p, vh, look, &marks, model, lit, &follow, &fonts,
                            &pal,
                        );
                        continue;
                    }
                    let mut marks = cards::marks(model, &f.path, &pal);
                    if functions::hovers(hovered, &f.path)
                        && let Some(button) = &mut marks.after_name
                    {
                        (button.color, button.border) = (pal.text, Some(pal.accent));
                    }
                    cards::file_card(&mut sink, f, p, look, &marks, &fonts, &pal);
                }
                (Face::Outside(o), _) => {
                    let look = Look {
                        selected: selected == Some(&*o.path),
                        dim: !near(&o.path) || filtered.fades(&n.id, &n.kind),
                        hover,
                    };
                    cards::outside_card(&mut sink, o, p, look, &fonts, &pal);
                }
                _ => {}
            }
        }
        sink.cards.append(&mut caps);
        let Sink {
            boxes,
            cards,
            mut texts,
        } = sink;
        let mut labels = Vec::new();
        let mut on_top_label = None;
        let note = self
            .hover
            .as_ref()
            .filter(|h| h.since.elapsed() >= HOVER_NOTE && self.drag.is_none())
            .map(|h| cards::hover_note(h.note.clone(), h.at, &pal));

        // Lines: the layout's, moved along with their cards mid-glide.
        let gliding = self.glide.is_some();
        let mut lines = Vec::new();
        // In Diff, a line runs from row to row, as a curve: one or more
        // for each link. Elsewhere, one for each link.
        let diff = world.grouping == Grouping::Diff;
        // In Diff, lit lines draw over the cards, and the rest under them,
        // so the code reads. A dot marks each row a line meets.
        let mut on_top = Vec::new();
        let mut dots: Vec<(Point<Pixels>, Hsla)> = Vec::new();
        let ends: Vec<(usize, Option<&RowLine>)> = if diff {
            world.row_lines.iter().map(|l| (l.link, Some(l))).collect()
        } else {
            (0..world.links.len()).map(|i| (i, None)).collect()
        };
        for (i, rows) in ends {
            let link = &world.links[i];
            let (Some(&(s, s_moves)), Some(&(t, t_moves))) = (
                rects.get(link.source.as_str()),
                rects.get(link.target.as_str()),
            ) else {
                continue;
            };
            // In Diff, the curve leaves and enters by the sides that face
            // each other.
            let run = way(world.direction, link);
            let row_curve = rows.map(|l| diff_view::row_curve(s, t, l));
            let (from, to) = match row_curve {
                Some([a, .., b]) => (a, b),
                None => lines::ends(run, s, t),
            };
            // A line of what is held is a curve until it's dropped; then
            // it finds a new way.
            let curve = s_moves != t_moves || rows.is_some();
            let routed = world
                .routes
                .get(&link.id)
                .filter(|_| !(gliding || curve || s_moves && t_moves));
            let points: Vec<(f32, f32)> = match routed {
                Some(route) => route.points.clone(),
                None if curve => row_curve
                    .unwrap_or_else(|| lines::curve(run, from, to))
                    .to_vec(),
                None if s_moves => {
                    // Both ends move: the line moves along with them.
                    let (dx, dy) = held.map_or((0.0, 0.0), |(_, d)| d);
                    match world.routes.get(&link.id) {
                        Some(route) => route
                            .points
                            .iter()
                            .map(|&(x, y)| (x + dx, y + dy))
                            .collect(),
                        None => vec![from, to],
                    }
                }
                None => vec![from, to],
            };
            let pointed = match rows {
                Some(l) => over(l),
                None => self.hover_link.as_deref() == Some(link.id.as_str()),
            };
            let lit = match rows {
                Some(l) => line_lit(l),
                None => selected.is_some_and(|sel| link.from == sel || link.to == sel),
            };
            // A line under the mouse is never dim.
            let dim = !pointed
                && ((selected.is_some() && !lit)
                    || filtered.fades_link(link)
                    || (away(&link.from) && away(&link.to)));
            // An API call across files is purple.
            let api = link.uses.iter().any(|u| u.operation.is_some());
            if let Some(l) = rows {
                let color = if lit { pal.accent } else { pal.muted };
                if let End::Row(_) = l.from {
                    dots.push((self.to_screen(from.0, from.1), color));
                }
                if let End::Row(_) = l.to {
                    dots.push((self.to_screen(to.0, to.1), color));
                }
            }
            // Names, as the filter panel says, at any zoom: they keep
            // their size on screen.
            if !diff && !curve && line_names.shows(lit || pointed) {
                let screen: Vec<(f32, f32)> = points
                    .iter()
                    .map(|&(x, y)| {
                        let p = self.to_screen(x, y);
                        (p.x.as_f32(), p.y.as_f32())
                    })
                    .collect();
                // The line under the mouse shows all its names, room or
                // not, over the rest.
                let room = if pointed { 0.0 } else { NAMES_ROOM };
                if let Some(label) = link_names::label(link)
                    && let Some(((x, y), level, long)) = link_names::spot(&screen, room)
                    // Off the canvas, like under the file panel: none.
                    && x >= 0.0
                    && y >= 0.0
                    && x <= vw
                    && y <= vh
                    // A level part holds its label; an upright one has
                    // room beside it.
                    && let Some(label) = match pointed {
                        true => Some(link_names::all(link)),
                        false => link_names::fit(
                            label,
                            if level { long - 8.0 } else { f32::INFINITY },
                            NAMES_SIZE,
                        ),
                    }
                {
                    let faded = dim && !(lit || pointed);
                    let (el, b) = names_label(&label, x, y, level, faded, &pal);
                    if pointed {
                        on_top_label = Some((el, (b, i)));
                    } else {
                        texts.push(el);
                        labels.push((b, i));
                    }
                }
            }
            let out = if diff && lit { &mut on_top } else { &mut lines };
            out.push(Line {
                points: points.iter().map(|&(x, y)| self.to_screen(x, y)).collect(),
                color: if lit {
                    pal.accent
                } else if dim {
                    pal.muted.opacity(0.15)
                } else if api {
                    pal.renamed.opacity(0.7)
                } else {
                    crate::decor::line(i, &pal).unwrap_or(pal.muted.opacity(0.6))
                },
                width: if pointed {
                    2.5
                } else if lit || api || pal.decor == Decor::Pride {
                    2.0
                } else {
                    1.25
                },
                two_way: link.two_way,
                curve,
                dotted: rows.is_some_and(|l| l.hidden.any()),
            });
        }

        if let Some((el, label)) = on_top_label {
            texts.push(el);
            labels.push(label);
        }
        self.labels = labels;
        let frames = self.frames.clone();
        frames.rendered(started.elapsed());
        let me = cx.entity_id();
        root = root
            .child(
                canvas(
                    move |b, window, _| {
                        // The canvas changed size, like when the panel
                        // opens: draw again, to keep the selected card in
                        // view. The canvas is a cached view: notify it by
                        // name, as this runs after its render.
                        if bounds.get().map(|old| old.size) != Some(b.size) {
                            window.on_next_frame(move |_, cx| cx.notify(me));
                        }
                        bounds.set(Some(b))
                    },
                    move |b, _, window, _| {
                        let shift = |lines: Vec<Line>| -> Vec<Line> {
                            lines
                                .into_iter()
                                .map(|mut l| {
                                    l.points.iter_mut().for_each(|p| *p += b.origin);
                                    l
                                })
                                .collect()
                        };
                        let (lines, on_top) = (shift(lines), shift(on_top));
                        // One layer: GPUI then orders its pieces as one,
                        // not each against every other, which is slow.
                        Sink::paint(boxes, b, window);
                        window.paint_layer(b, |window| paint_lines(lines, b, arrows, window));
                        Sink::paint(cards, b, window);
                        window.paint_layer(b, |window| {
                            paint_lines(on_top, b, arrows, window);
                            lines::paint_dots(&dots, b, z, &pal, window);
                        });
                        frames.painted();
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(texts)
            .children(note);
        root
    }
}

/// A lit line's names, or how many there are, on a pill at (`x`, `y`) on the canvas: just above
/// a level part, or beside an upright one. Added names are green. Its
/// place, roughly, for hovering it.
pub(super) fn names_label(
    label: &link_names::Label,
    x: f32,
    y: f32,
    level: bool,
    faded: bool,
    pal: &Palette,
) -> (Div, Bounds<Pixels>) {
    const H: f32 = 18.0;
    let w = link_names::width(label, NAMES_SIZE);
    let (left, top) = if level {
        (x - w / 2.0, y - H - 2.0)
    } else {
        (x + 6.0, y - H / 2.0)
    };
    let mut el = div()
        .h(px(H))
        .px(px(4.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .rounded(px(4.0))
        .bg(pal.bg.opacity(0.9))
        .text_size(px(NAMES_SIZE))
        .text_color(pal.text)
        .whitespace_nowrap()
        // A dim line's names fade with it.
        .when(faded, |el| el.opacity(0.4));
    let last = label.names.len().saturating_sub(1);
    for (i, (name, added)) in label.names.iter().enumerate() {
        let text = if i < last || label.more > 0 {
            format!("{name},")
        } else {
            name.clone()
        };
        el = el.child(div().when(*added, |d| d.text_color(pal.added)).child(text));
    }
    if let Some(more) = link_names::more_text(label) {
        el = el.child(div().text_color(pal.muted).child(more));
    }
    let b = Bounds::new(point(px(left), px(top)), size(px(w), px(H)));
    // The width is a guess: a level label sits in a wider box that
    // centres it on the line, whatever its real width.
    const SPARE: f32 = 200.0;
    let holder = div().absolute().top(px(top)).flex();
    let holder = if level {
        holder
            .left(px(x - (w + SPARE) / 2.0))
            .w(px(w + SPARE))
            .justify_center()
    } else {
        holder.left(px(left))
    };
    (holder.child(el), b)
}
