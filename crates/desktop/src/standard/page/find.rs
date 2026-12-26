//! Find across the page: **⌘F** (Ctrl+F elsewhere) finds in every file,
//! folded ones too. Going to a match in a folded file opens it, and it
//! folds again when you move on to another file.
//!
//! A file whose panel isn't made yet is searched in its diff. Its panel
//! has the same lines in the same order, so the matches count the same.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use super::{Block, Page};
use crate::diff::data::Row;
use crate::diff::find::{self, Ask, Hit, Lit};
use crate::graph::FileNode;
use crate::theme::Palette;

/// The bar, while it shows.
pub(super) struct Find {
    query: Entity<InputState>,
    text: String,
    at: Option<At>,
    /// Where a search starts: the top of the page as the bar opened, or
    /// the match last gone to.
    from: Option<(String, bool, usize)>,
    /// The folded file a match opened, and its fold by hand before.
    opened: Option<(String, Option<bool>)>,
    /// Gets the focus back when it closes.
    back: Option<FocusHandle>,
    _changes: Subscription,
}

/// The match you are on: its file, and which of the file's matches.
struct At {
    path: String,
    visit: bool,
    k: usize,
}

/// A file's matches, and what they were found in.
pub(super) struct Found {
    source: Source,
    hits: Vec<Hit>,
}

enum Source {
    /// The rows its panel shows.
    Rows(Rc<Vec<Row>>),
    /// Its diff, with no panel yet.
    File(Arc<FileNode>),
}

impl Source {
    fn is(&self, other: &Source) -> bool {
        match (self, other) {
            (Source::Rows(a), Source::Rows(b)) => Rc::ptr_eq(a, b),
            (Source::File(a), Source::File(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    fn hits(&self, query: &str) -> Vec<Hit> {
        match self {
            Source::Rows(rows) => find::hits(rows, query),
            Source::File(file) => find::hits_in_diff(file, query),
        }
    }
}

fn hits_of(b: &Block) -> &[Hit] {
    b.found.as_ref().map_or(&[], |f| &f.hits)
}

impl Page {
    /// Opens the bar with the cursor in its field, or puts the cursor
    /// back there with its text selected, to type anew.
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            find.query.update(cx, |q, cx| {
                q.focus(window, cx);
                q.select_all(window, cx);
            });
            return;
        }
        if self.blocks.is_empty() {
            return;
        }
        let back = window.focused(cx);
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find in all files"));
        query.update(cx, |q, cx| q.focus(window, cx));
        let changes = cx.subscribe_in(&query, window, |this, _, e: &InputEvent, _, cx| match e {
            InputEvent::Change => this.search(cx),
            InputEvent::PressEnter { shift, .. } => this.find_step(!shift, cx),
            _ => {}
        });
        let from = self.top_block().map(|b| {
            let b = &self.blocks[b];
            let row = b.panel.as_ref().map_or(0, |p| p.read(cx).top_row());
            (b.path.clone(), b.visit, row)
        });
        self.find = Some(Find {
            query,
            text: String::new(),
            at: None,
            from,
            opened: None,
            back,
            _changes: changes,
        });
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.take() else {
            return;
        };
        for b in &mut self.blocks {
            b.found = None;
            if let Some(p) = &b.panel {
                p.update(cx, |p, _| p.set_lit(None));
            }
        }
        if let Some(back) = find.back {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn block_at(&self, path: &str, visit: bool) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| b.path == path && b.visit == visit)
    }

    /// The match you are on, as its file and which of its matches.
    fn hit_at(&self) -> Option<(usize, usize)> {
        let at = self.find.as_ref()?.at.as_ref()?;
        let b = self.block_at(&at.path, at.visit)?;
        (at.k < hits_of(&self.blocks[b]).len()).then_some((b, at.k))
    }

    fn set_hit(&mut self, hit: Option<(usize, usize)>) {
        let at = hit.map(|(b, k)| At {
            path: self.blocks[b].path.clone(),
            visit: self.blocks[b].visit,
            k,
        });
        if let Some(find) = &mut self.find {
            find.at = at;
        }
    }

    /// The first match from where the search starts, or the first of all
    /// past the last.
    fn first_hit(&self) -> Option<(usize, usize)> {
        let from = self.find.as_ref()?.from.as_ref();
        let (b0, row) = from
            .and_then(|(path, visit, row)| Some((self.block_at(path, *visit)?, *row)))
            .unwrap_or((0, 0));
        let first = |b: usize, row: usize| {
            let k = hits_of(&self.blocks[b]).iter().position(|h| h.row >= row)?;
            Some((b, k))
        };
        first(b0, row)
            .or_else(|| (b0 + 1..self.blocks.len()).find_map(|b| first(b, 0)))
            .or_else(|| (0..=b0).find_map(|b| first(b, 0)))
    }

    /// Finds again in the files whose lines changed, like one whose panel
    /// was just made, without moving.
    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let mut changed = false;
        for b in &mut self.blocks {
            let source = match &b.panel {
                Some(p) => Source::Rows(p.read(cx).rows()),
                None => match self.model.read(cx).file(&b.path) {
                    Some(file) if !b.visit => Source::File(file.clone()),
                    _ => continue,
                },
            };
            if b.found.as_ref().is_some_and(|f| f.source.is(&source)) {
                continue;
            }
            let hits = source.hits(&find.text);
            b.found = Some(Found { source, hits });
            changed = true;
        }
        if self.hit_at().is_none() {
            let first = self.first_hit();
            changed |= first.is_some();
            self.set_hit(first);
        }
        if changed {
            self.light(cx);
        }
    }

    /// Gives each panel its marks.
    fn light(&mut self, cx: &mut Context<Self>) {
        let at = self.hit_at();
        for (i, b) in self.blocks.iter().enumerate() {
            if let Some(p) = &b.panel {
                let here = at.filter(|(b, _)| *b == i).map(|(_, k)| k);
                let lit = Rc::new(Lit::of(hits_of(b), here));
                p.update(cx, |p, _| p.set_lit(Some(lit)));
            }
        }
    }

    /// Finds what the field has, and goes to the first match.
    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        find.text = find.query.read(cx).value().to_string();
        find.at = None;
        for b in &mut self.blocks {
            b.found = None;
        }
        self.find_again(cx);
        self.show_hit(cx);
        cx.notify();
    }

    /// Goes to the next match, or the one before, round the ends.
    fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.find_again(cx);
        let (at, total, _) = self.tally();
        let mut n = find::step(at, total, forward);
        let next = self.blocks.iter().enumerate().find_map(|(b, block)| {
            let len = hits_of(block).len();
            if n < len {
                return Some((b, n));
            }
            n -= len;
            None
        });
        self.set_hit(next);
        self.show_hit(cx);
        if let Some((b, k)) = self.hit_at() {
            let block = &self.blocks[b];
            let from = (block.path.clone(), block.visit, hits_of(block)[k].row);
            if let Some(find) = &mut self.find {
                find.from = Some(from);
            }
        }
        cx.notify();
    }

    /// Which match you are on, how many there are, and in how many files.
    fn tally(&self) -> (usize, usize, usize) {
        let counts = self.blocks.iter().map(|b| hits_of(b).len());
        let total = counts.clone().sum();
        let files = counts.clone().filter(|&n| n > 0).count();
        let at = self
            .hit_at()
            .map_or(0, |(b, k)| counts.take(b).sum::<usize>() + k);
        (at, total, files)
    }

    /// Scrolls the match you are on to the middle, and opens its file.
    fn show_hit(&mut self, cx: &mut Context<Self>) {
        let hit = self.hit_at();
        let path = hit.map(|(b, _)| self.blocks[b].path.clone());
        self.fold_opened(path.as_deref());
        if let (Some((b, _)), Some(path)) = (hit, path) {
            if self.folded(&self.blocks[b], cx) {
                let before = self.folds.insert(path.clone(), false);
                if let Some(find) = &mut self.find {
                    find.opened = Some((path, before));
                }
            }
            // Its panel's rows, now that it has one.
            let panel = self.make_panel(b, cx);
            self.find_again(cx);
            self.relayout(false, cx);
            if let Some((b, k)) = self.hit_at() {
                let row = hits_of(&self.blocks[b])[k].row;
                panel.read(cx).show_row(row);
            }
        } else {
            self.relayout(true, cx);
        }
        self.light(cx);
    }

    /// Folds the file a match opened, unless it is `stay` or it was
    /// folded by hand since.
    fn fold_opened(&mut self, stay: Option<&str>) {
        let Some(find) = &mut self.find else {
            return;
        };
        let Some((path, before)) = find.opened.take_if(|(p, _)| Some(p.as_str()) != stay) else {
            return;
        };
        if self.folds.get(&path) == Some(&false) {
            match before {
                Some(folded) => self.folds.insert(path, folded),
                None => self.folds.remove(&path),
            };
        }
    }

    /// The bar, over the page, while it shows.
    pub(super) fn find_bar(&self, pal: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let find = self.find.as_ref()?;
        let (at, total, files) = self.tally();
        let mut label = find::count(at, total, &find.text);
        if files > 0 {
            let s = if files == 1 { "" } else { "s" };
            label = format!("{label} in {files} file{s}");
        }
        let none = !find.text.is_empty() && total == 0;
        let page = cx.entity().downgrade();
        Some(find::bar(
            &find.query,
            label,
            none,
            pal,
            Rc::new(move |ask, window, cx| {
                let _ = page.update(cx, |p, cx| match ask {
                    Ask::Next => p.find_step(true, cx),
                    Ask::Previous => p.find_step(false, cx),
                    Ask::Close => p.close_find(window, cx),
                });
            }),
        ))
    }

    /// The bar's label, for tests.
    #[cfg(all(test, feature = "shot"))]
    pub(super) fn find_label(&self) -> (usize, usize, usize) {
        self.tally()
    }
}
