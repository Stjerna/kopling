//! What is under the pointer: cards, titles, rows, links, labels and
//! spots.

use super::*;

impl CanvasView {
    /// The topmost card at a point in the window.
    pub(super) fn card_at(&self, at: Point<Pixels>) -> Option<String> {
        let (x, y) = self.to_world(at);
        let world = self.world.as_ref()?;
        world
            .nodes
            .iter()
            .rev()
            .filter(|n| {
                matches!(
                    n.kind,
                    NodeKind::File { .. } | NodeKind::Ghost { .. } | NodeKind::Server { .. }
                )
            })
            .find(|n| n.at.contains(x, y))
            .and_then(|n| n.kind.path().map(str::to_string))
    }

    /// The right-click menu of what is under a point in the window: a
    /// card, a group of files with the same edit, a repo's box title or
    /// a folder's. Empty over nothing, so no menu opens.
    pub(super) fn menu_at(&self, menu: PopupMenu, at: Point<Pixels>, cx: &App) -> PopupMenu {
        if let Some(path) = self.card_at(at) {
            return right_click::file_menu(menu, &self.model, &path, cx);
        }
        if let Some(key) = self.group_at(at) {
            let open = self.model.read(cx).expanded.contains(&key);
            let label = if open {
                "Show as one card"
            } else {
                "Show each file"
            };
            return menu.item(right_click::act(label, &self.model, move |m, cx| {
                m.toggle_group(key.clone(), cx)
            }));
        }
        let (x, y) = self.to_world(at);
        if let Some(i) = self
            .world
            .as_ref()
            .and_then(|w| crate::repos::title_at(w, x, y))
        {
            return crate::repos::strip::repo_menu(menu, &self.model, i, cx);
        }
        let Some(dir) = self.dir_title_at(at) else {
            return menu;
        };
        let model = self.model.read(cx);
        let hide = right_click::folders_under(model, &dir);
        let menu = match hide.is_empty() {
            true => menu,
            false => menu
                .item(right_click::hide_folders(
                    &format!("Hide {}/", right_click::last_name(&dir)),
                    &self.model,
                    hide,
                ))
                .separator(),
        };
        right_click::copy_paths(menu, model, &dir)
    }

    /// The folder whose box title is at a point in the window, not a
    /// repo's root folder.
    pub(super) fn dir_title_at(&self, at: Point<Pixels>) -> Option<String> {
        let (x, y) = self.to_world(at);
        let world = self.world.as_ref()?;
        world.nodes.iter().rev().find_map(|n| match &n.kind {
            NodeKind::Dir {
                dir, root: false, ..
            } => {
                let title = Rect {
                    h: BOX_TITLE,
                    ..n.at
                };
                title.contains(x, y).then(|| dir.clone())
            }
            _ => None,
        })
    }

    pub(super) fn group_at(&self, at: Point<Pixels>) -> Option<String> {
        let (x, y) = self.to_world(at);
        let world = self.world.as_ref()?;
        world.nodes.iter().rev().find_map(|n| match &n.kind {
            NodeKind::Batch { key, open, .. } => {
                let hit = if *open {
                    Rect {
                        h: BOX_TITLE,
                        ..n.at
                    }
                } else {
                    n.at
                };
                hit.contains(x, y).then(|| key.clone())
            }
            _ => None,
        })
    }

    /// Where the card of the file whose path ends in `name` shows in the
    /// window, or the group of files with `name` in its label: the spot
    /// to click. For `shot`. A card out of view, like one behind the
    /// panel, is panned into view first, as a person would.
    pub fn spot(&mut self, name: &str, cx: &App) -> Option<Point<Pixels>> {
        self.sync_world(cx);
        if let Some(name) = name.strip_prefix("open:") {
            return self.button_spot(name, cx);
        }
        if let Some(name) = name.strip_prefix("fn:") {
            return self.symbol_spot(name);
        }
        let bounds = self.bounds.get()?;
        let world = self.world.as_ref()?;
        let node = world.nodes.iter().find(|n| match &n.kind {
            NodeKind::Batch { .. } => n.title.contains(name),
            NodeKind::Symbol { .. } => false,
            kind => kind.path().is_some_and(|p| p.ends_with(name)),
        })?;
        let (id, open) = (
            node.id.clone(),
            matches!(node.kind, NodeKind::Batch { open: true, .. }),
        );
        // An open group's title is its spot: no need to show all of it.
        if !open {
            let ends = world.nodes.iter().find(|n| n.id == id)?.end()?.to_string();
            let (dx, dy) = self.shift_to_show(&ends, bounds.size)?;
            self.pan += point(px(dx), px(dy));
        }
        let node = self.world.as_ref()?.nodes.iter().find(|n| n.id == id)?;
        let origin = bounds.origin;
        let at = match node.kind {
            NodeKind::Batch { open: true, .. } => Rect {
                h: BOX_TITLE,
                ..node.at
            },
            _ => node.at,
        };
        Some(origin + self.to_screen(at.x + at.w / 2.0, at.y + at.h / 2.0))
    }

    /// Where the functions button of the card whose path ends in `name`
    /// shows, zoomed in to show it if need be. For `shot`'s `open:`.
    pub(super) fn button_spot(&mut self, name: &str, cx: &App) -> Option<Point<Pixels>> {
        let bounds = self.bounds.get()?;
        if self.zoom < BUTTON_ZOOM {
            self.zoom_at(BUTTON_ZOOM / self.zoom, bounds.center());
        }
        let world = self.world.clone()?;
        let node = world
            .nodes
            .iter()
            .find(|n| matches!(&n.kind, NodeKind::File { path, .. } if path.ends_with(name)))?;
        let (dx, dy) = self.shift_to_show(node.end()?, bounds.size)?;
        self.pan += point(px(dx), px(dy));
        let (x, y) = functions::button_center(self.model.read(cx), node)?;
        Some(bounds.origin + self.to_screen(x, y))
    }

    /// Where the function card called `name` shows. For `shot`'s `fn:`.
    pub(super) fn symbol_spot(&mut self, name: &str) -> Option<Point<Pixels>> {
        let bounds = self.bounds.get()?;
        let world = self.world.clone()?;
        let node = world
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Symbol { .. }) && n.title == name)?;
        let r = node.at;
        let p = self.to_screen(r.x, r.y);
        let (x, y) = (p.x.as_f32(), p.y.as_f32());
        let (w, h) = (r.w * self.zoom, r.h * self.zoom);
        let size = bounds.size;
        let dx = reveal::shift(x, x + w, size.width.as_f32(), reveal::MARGIN);
        let dy = reveal::shift(y, y + h, size.height.as_f32(), reveal::MARGIN);
        self.pan += point(px(dx), px(dy));
        Some(bounds.origin + self.to_screen(r.x + r.w / 2.0, r.y + r.h / 2.0))
    }

    /// What is under a point in the window, for its note: the topmost
    /// card, or a box's title. Its id and its note.
    pub(super) fn note_at(&self, at: Point<Pixels>, cx: &App) -> Option<(String, SharedString)> {
        let world = self.world.as_ref()?;
        // On a line's names there is no note: the line shows them all.
        if self.label_at(at).is_some() {
            return None;
        }
        let (x, y) = self.to_world(at);
        let model = self.model.read(cx);
        if let Some((path, note)) = functions::button_under(model, world, x, y) {
            return Some((functions::hover_id(&path), note));
        }
        let title = |r: Rect| Rect { h: BOX_TITLE, ..r };
        let card = world.nodes.iter().rev().find_map(|n| {
            let note = match (&n.face, &n.kind) {
                (Face::Symbol(s), _) => s.note.clone(),
                (Face::File(f), _) => file_note(model, &f.path),
                (Face::Outside(o), _) => o.path.clone(),
                (Face::Batch(b), NodeKind::Batch { open: false, .. }) => b.hover.clone(),
                _ => return None,
            };
            n.at.contains(x, y).then(|| (n.id.clone(), note))
        });
        card.or_else(|| {
            world.nodes.iter().rev().find_map(|n| {
                let note: SharedString = match &n.face {
                    Face::Dir(d) => d.hover.clone(),
                    Face::Batch(_) => "Show these files as one card again".into(),
                    _ => return None,
                };
                title(n.at).contains(x, y).then(|| (n.id.clone(), note))
            })
        })
    }

    /// In Diff, the row under a point that lines meet, by path.
    pub(super) fn row_at(&self, at: Point<Pixels>) -> Option<(String, usize)> {
        let world = self.world.as_ref()?;
        if world.grouping != Grouping::Diff {
            return None;
        }
        let (x, y) = self.to_world(at);
        let n = world.nodes.iter().rev().find(|n| n.at.contains(x, y))?;
        let Face::File(f) = &n.face else { return None };
        let rows = world.code.get(&*f.path)?;
        let row = diff_view::row_under(n.at, rows.len(), y)?;
        world
            .row_lines
            .iter()
            .any(|l| l.meets(&world.links, &f.path, row))
            .then(|| (f.path.to_string(), row))
    }

    /// Whether a point is on a dotted line, in Diff, which a click opens.
    pub(super) fn on_dotted_line(&self, at: Point<Pixels>) -> bool {
        let Some(world) = &self.world else {
            return false;
        };
        if world.grouping != Grouping::Diff {
            return false;
        }
        let (x, y) = self.to_world(at);
        // Lines rest under the cards: on a card, the card has the click.
        !world
            .nodes
            .iter()
            .any(|n| n.kind.path().is_some() && n.at.contains(x, y))
            && diff_view::hidden_line_at(world, x, y, 6.0 / self.zoom).is_some()
    }

    /// The names label under a point in the window: its link's index.
    pub(super) fn label_at(&self, at: Point<Pixels>) -> Option<usize> {
        let origin = self.bounds.get()?.origin;
        let local = at - origin;
        self.labels
            .iter()
            .rev()
            .find(|(b, _)| b.contains(&local))
            .map(|&(_, i)| i)
    }

    /// In Flow and Folders, the link whose line or label is under a
    /// point, by id. Lines rest under the cards: on a card, none.
    pub(super) fn link_at(&self, at: Point<Pixels>) -> Option<String> {
        let world = self.world.as_ref()?;
        if world.grouping == Grouping::Diff {
            return None;
        }
        if let Some(i) = self.label_at(at) {
            return Some(world.links[i].id.clone());
        }
        let (x, y) = self.to_world(at);
        if world
            .nodes
            .iter()
            .any(|n| n.kind.path().is_some() && n.at.contains(x, y))
        {
            return None;
        }
        let rect = |id: &str| world.nodes.iter().find(|n| n.id == id).map(|n| n.at);
        let slack = LINE_SLACK / self.zoom;
        world
            .links
            .iter()
            .filter_map(|l| {
                let points = match world.routes.get(&l.id) {
                    Some(r) => r.points.clone(),
                    None => {
                        let (s, t) = (rect(&l.source)?, rect(&l.target)?);
                        let (a, b) = lines::ends(way(world.direction, l), s, t);
                        vec![a, b]
                    }
                };
                let d = link_names::distance(&points, x, y);
                (d <= slack).then_some((d, l))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, l)| l.id.clone())
    }

    /// A Ctrl+click (⌘+click on a Mac) on a name in a Diff card: the view
    /// glides to the row that defines it, if a card shows that file. A
    /// card that doesn't show the row shows its whole file first. True
    /// when it was a name to follow.
    /// The definition of the name under a point on a Diff card, if a
    /// Ctrl+click there follows it to a card.
    pub(super) fn definition_at(
        &self,
        at: Point<Pixels>,
        cx: &App,
    ) -> Option<crate::diff::links::Definition> {
        let world = self.world.as_ref()?;
        if world.grouping != Grouping::Diff {
            return None;
        }
        let (x, y) = self.to_world(at);
        let n = world.nodes.iter().rev().find(|n| n.at.contains(x, y))?;
        let Face::File(f) = &n.face else { return None };
        let rows = world.code.get(&*f.path)?;
        let i = diff_view::row_under(n.at, rows.len(), y)?;
        let diff_view::rows::CardRow::Code(c) = &rows[i] else {
            return None;
        };
        let col = (x - n.at.x - diff_view::code_x(self.model.read(cx), &f.path)) / self.char_w;
        if col < 0.0 {
            return None;
        }
        let (_, name) = diff_view::name_at(&c.text, col as usize)?;
        let model = self.model.read(cx);
        let file = model.file(&f.path)?;
        let line = if file.new_path.is_none() {
            c.old_no
        } else if c.kind == crate::diff::data::LineKind::Removed {
            None
        } else {
            c.new_no
        }?;
        let graph = model.graph.as_ref()?;
        let out = graph.edges.iter().filter(|e| e.from == *f.path);
        let d = crate::diff::links::definitions(file, out)
            .get(&line)?
            .get(&name)?
            .clone();
        // A file outside the diff has no card with code to go to.
        world.code.contains_key(&d.path).then_some(d)
    }
}

/// A file card's note: its path, its place in the reading order, and
/// what the summary flags in it.
pub(super) fn file_note(model: &Model, path: &SharedString) -> SharedString {
    let mut lines = vec![path.to_string()];
    lines.extend(model.reading_note(path));
    let flags = model.summary_flags(path);
    if !flags.is_empty() {
        let must = flags
            .iter()
            .any(|f| f.level == crate::summary::data::Level::Must);
        lines.push(if must {
            "The summary says: must check".into()
        } else {
            "The summary says: worth a look".into()
        });
        lines.extend(flags.iter().map(|f| f.reason.replace('`', "")));
    }
    if lines.len() == 1 {
        return path.clone();
    }
    lines.join("\n").into()
}
