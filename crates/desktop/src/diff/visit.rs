//! Going elsewhere from the open file: a visit to another file, the
//! types it uses, code outside the diff, and back again.

use super::*;
use crate::standard::Go;

/// The way back from a jump: the file it left, and where.
#[derive(Clone, Debug)]
pub(super) struct Back {
    pub(super) path: String,
    pub(super) anchor: Option<Anchor>,
}

/// Jumps from file to file, and Back and Forward.
#[derive(Default)]
pub(super) struct Jumps {
    /// Lines to show once the rows are there.
    pub(super) pending: Option<Jump>,
    /// The file a jump or Back is on its way to.
    pub(super) arriving: Option<String>,
    /// Where to go once Back has arrived.
    pub(super) return_to: Option<Anchor>,
    /// Shows as "← Back to…" while the file a jump opened shows.
    pub(super) back: Option<Back>,
    /// The file ⌘+click opened that Back left, for Forward: until another
    /// file shows.
    pub(super) ahead: Option<Definition>,
}

impl Jumps {
    /// On the way to `jump`'s file, with `back` as the way back.
    fn go(&mut self, jump: Jump, back: Option<Back>) {
        self.back = back;
        self.arriving = Some(jump.path.clone());
        self.pending = Some(jump);
    }

    /// Another file shows now, the one at `path`. A jump or Back that was
    /// on its way there keeps its way back and its lines; for any other
    /// they go. Gives the line to bring to the top, after Back.
    pub(super) fn arrive(&mut self, path: &str) -> Option<Anchor> {
        if self.arriving.take().as_deref() != Some(path) {
            self.forget();
            self.return_to = None;
        }
        self.ahead = None;
        self.return_to.take()
    }

    /// Drops the way back and the lines to show.
    pub(super) fn forget(&mut self) {
        self.back = None;
        self.pending = None;
    }
}

/// A file outside the diff, while one shows.
#[derive(Default)]
pub(super) struct OutsideFile {
    /// Set when the file is outside the diff: then `DiffPanel::file` is a
    /// stand-in with its path, and the rows are excerpts of it.
    pub(super) file: Option<Rc<Outside>>,
    /// The excerpts' headers and marked lines, once they loaded.
    pub(super) excerpts: Option<Rc<Excerpts>>,
    /// The commit stepped to, when the excerpts were read.
    pub(super) step: Option<String>,
}

impl DiffPanel {
    /// Whether the file shows because ⌘+click opened it.
    pub(super) fn visiting(&self) -> bool {
        self.outside
            .file
            .as_ref()
            .is_some_and(|o| o.kind == outside::Kind::Visit)
    }

    /// Asks the language server where the types the file mentions are
    /// defined, when the graph didn't link them: in files the diff
    /// didn't touch. ⌘+click follows them once it answers.
    pub(super) fn ask_types(&mut self, cx: &mut Context<Self>) {
        self.asking = None;
        let Some(file) = self.file.clone().filter(|_| self.outside.file.is_none()) else {
            return;
        };
        let names = links::unlinked_types(&file, &self.links.defs);
        if names.is_empty() {
            return;
        }
        let (server, repo, range) = (self.server.clone(), self.repo.clone(), self.range.clone());
        let own = self.own(file.path()).to_string();
        let key = self.key.clone();
        let work = cx.background_spawn(async move {
            api::graph::definitions(&server, &repo, &range, &own, &names)
        });
        self.asking = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.asking = None;
                let answer = match answer {
                    Ok(answer) => answer,
                    Err(e) => {
                        kopling_log::warn!("couldn't ask where types are defined: {e:#}");
                        return;
                    }
                };
                // Another file shows by now.
                if this.outside.file.is_some() || this.path() != Some(file.path()) {
                    return;
                }
                let found: Vec<(String, String, u32)> = answer
                    .found
                    .into_iter()
                    .map(|d| {
                        (
                            d.name,
                            crate::repos::workspace::prefixed(&key, &d.path),
                            d.line,
                        )
                    })
                    .collect();
                if found.is_empty() {
                    return;
                }
                links::add_found(Rc::make_mut(&mut this.links.defs), &file, &found);
                cx.notify();
            });
        }));
    }

    /// Opens the file outside the diff where ⌘+click found a name is
    /// defined: the whole of it, at that line, with a way back. The
    /// canvas stays as it is.
    pub(super) fn visit(&mut self, def: Definition, cx: &mut Context<Self>) {
        // On the Standard view's page it opens as a file of its own.
        if let Some(go) = self.route(cx) {
            go(
                Go::Visit {
                    def,
                    repo: self.repo.clone(),
                    key: self.key.clone(),
                    range: self.range.clone(),
                },
                cx,
            );
            return;
        }
        let anchor = self.anchor();
        let back = self.path().map(|path| Back {
            path: path.to_string(),
            anchor,
        });
        let jump = Jump {
            path: def.path.clone(),
            lines: def.line.into_iter().collect(),
            side: Some(Side::New),
        };
        self.jumps.go(jump, back);
        let model = self.model.read(cx);
        let step = model.step_id();
        let mut range = self.range.clone();
        // The file may be in another repo, like the code that serves an
        // API call: it loads from there.
        if let Some(at) = model.at(&def.path) {
            self.key = model.repo_at(at.index).key.clone();
            self.repo = at.repo;
            range = at.range;
        }
        self.show_outside(Outside::visit(&def.path, def.line), range, step, cx);
        cx.notify();
    }

    /// Where a jump to another file goes while the Standard view shows:
    /// to its page. `None` on the canvas.
    fn route(&self, cx: &App) -> Option<crate::standard::Router> {
        let m = self.model.read(cx);
        if self.embed.is_some() || m.standard.on {
            m.standard.router.clone()
        } else {
            None
        }
    }

    /// Shows the file outside the diff that ⌘+click found `def` in, as
    /// a file of the Standard view's page: whole, at that line. `repo`,
    /// `key` and `range` are those of the file it came from.
    pub fn show_visit(
        &mut self,
        def: Definition,
        repo: String,
        key: String,
        range: DiffRange,
        cx: &mut Context<Self>,
    ) {
        self.jumps.pending = Some(Jump {
            path: def.path.clone(),
            lines: def.line.into_iter().collect(),
            side: Some(Side::New),
        });
        self.jumps.arriving = Some(def.path.clone());
        let model = self.model.read(cx);
        let step = model.step_id();
        let (mut repo, mut key, mut range) = (repo, key, range);
        if let Some(at) = model.at(&def.path) {
            key = model.repo_at(at.index).key.clone();
            repo = at.repo;
            range = at.range;
        }
        self.repo = repo;
        self.key = key;
        self.show_outside(Outside::visit(&def.path, def.line), range, step, cx);
        cx.notify();
    }

    /// Loads the whole file ⌘+click opened, as it is at the end of the
    /// range, with the line it went to marked.
    pub(super) fn load_visit(&mut self, o: Rc<Outside>, keep: bool, cx: &mut Context<Self>) {
        if !keep {
            self.body = Body::note("Loading…");
        }
        let (server, repo, range) = (self.server.clone(), self.repo.clone(), self.range.clone());
        let step = self.outside.step.clone();
        let own = self.own(&o.path).to_string();
        let file = self.file.clone().unwrap_or_default();
        let work = cx.background_spawn(async move {
            let lines = api::graph::whole_file(&server, &repo, &range, step.as_deref(), &own)?;
            anyhow::Ok(data::whole_rows(&lines, &file))
        });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                this.outside.excerpts = Some(Rc::new(Excerpts {
                    hits: o.lines.keys().copied().collect(),
                    ..Excerpts::default()
                }));
                this.body = match result {
                    Ok(rows) if rows.is_empty() => Body::note("The file is empty."),
                    Ok(rows) => Body::of(rows),
                    Err(e) => Body::note(format!("Couldn't load the file: {e:#}")),
                };
                this.show_pending(cx);
                cx.notify();
            });
        }));
    }

    /// Shows a file outside the diff: what it links to, then the code
    /// around each line that uses changed code, or serves a called
    /// endpoint.
    pub(super) fn show_outside(
        &mut self,
        o: Outside,
        range: DiffRange,
        step: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.outside.file.as_deref() == Some(&o)
            && self.range == range
            && self.outside.step == step
        {
            return;
        }
        self.uses = None;
        let same = self.path() == Some(o.path.as_str());
        if !same {
            // Its own lines show, not where Back was.
            let _ = self.jumps.arrive(&o.path);
            self.peek = false;
            self.open = Rc::default();
            self.flash.rows = None;
            self.fresh_scroll();
            self.reset_comments();
            self.outside.excerpts = None;
        }
        self.file = Some(Arc::new(FileNode {
            status: "outside".into(),
            new_path: Some(o.path.clone()),
            ..Default::default()
        }));
        self.range = range;
        self.outside.step = step;
        self.links = Links::default();
        self.flags = Vec::new();
        self.outside.file = Some(Rc::new(o));
        self.lay_out_sections();
        self.refresh(same, None, cx);
    }

    /// Asks the server for the excerpts of the file outside the diff:
    /// a controller as it is at the end of the range, like the diff; a
    /// file that uses changed code from disk, as language servers read it.
    pub(super) fn load_excerpts(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(o) = self.outside.file.clone() else {
            return;
        };
        if o.kind == outside::Kind::Visit {
            self.load_visit(o, keep, cx);
            return;
        }
        let wanted = o.wanted();
        if wanted.is_empty() {
            self.outside.excerpts = Some(Rc::default());
            self.body = Body::note("");
            return;
        }
        if !keep {
            self.body = Body::note("Loading…");
        }
        let (server, repo) = (self.server.clone(), self.repo.clone());
        let path = self.own(&o.path).to_string();
        let at = (o.kind == outside::Kind::Provides)
            .then(|| (self.range.clone(), self.outside.step.clone()));
        let work = cx.background_spawn(async move {
            let at = at.as_ref().map(|(range, step)| (range, step.as_deref()));
            api::graph::snippets(&server, &repo, at, &path, &wanted)
        });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                match result {
                    Ok(snippets) => {
                        this.outside.excerpts = Some(Rc::new(o.excerpts(&snippets.blocks)));
                        let rows = data::snippet_rows(&snippets.blocks);
                        this.body = if rows.is_empty() {
                            Body::note("The lines are gone from the file.")
                        } else {
                            Body::of(rows)
                        };
                    }
                    Err(e) => this.body = Body::note(format!("Could not load the code: {e:#}")),
                }
                this.show_pending(cx);
                cx.notify();
            });
        }));
    }

    /// Scrolls to a changed symbol in the diff, and flashes it.
    pub(super) fn show_symbol(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(s) = self.file.as_ref().and_then(|f| f.symbols.get(i)) else {
            return;
        };
        let side = Side::of_symbol(s);
        if let Some(at) = data::find_span(&self.body.rows, side, s.start_line, s.end_line) {
            self.flash_rows(vec![at], cx);
        }
    }

    pub(super) fn toggle_elsewhere(&mut self, i: usize, cx: &mut Context<Self>) {
        let open = Rc::make_mut(&mut self.open);
        if !open.remove(&i) {
            open.insert(i);
        }
        self.lay_out_sections();
        cx.notify();
    }

    /// Whether `path` can show in the panel: a changed file, or a file
    /// outside the diff that shows on the canvas.
    pub(super) fn can_show(&self, path: &str, cx: &App) -> bool {
        let m = self.model.read(cx);
        m.file(path).is_some()
            || m.view.as_ref().is_some_and(|v| {
                v.ghosts.iter().any(|g| g.path == path) || v.servers.iter().any(|s| s.path == path)
            })
    }

    /// Opens a file in the diff, or outside it on the canvas.
    pub(super) fn open_file(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some(go) = self.route(cx) {
            let jump = Jump {
                path: path.to_string(),
                lines: Vec::new(),
                side: None,
            };
            go(Go::Jump(jump), cx);
            return;
        }
        if self.can_show(path, cx) {
            let path = path.to_string();
            self.model.update(cx, |m, cx| m.select(Some(path), cx));
        }
    }

    /// Opens `jump.path` at its lines, flashed, with a way back. Within
    /// the file it keeps the way back it had.
    pub fn jump_to(&mut self, jump: Jump, cx: &mut Context<Self>) {
        let here = self.path().map(str::to_string);
        if here.as_deref() == Some(jump.path.as_str()) {
            self.jumps.pending = Some(jump);
            self.show_pending(cx);
            return;
        }
        if let Some(go) = self.route(cx) {
            go(Go::Jump(jump), cx);
            return;
        }
        if !self.can_show(&jump.path, cx) {
            return;
        }
        let anchor = self.anchor();
        let path = jump.path.clone();
        self.jumps.go(jump, here.map(|path| Back { path, anchor }));
        self.model.update(cx, |m, cx| m.select(Some(path), cx));
    }

    /// Opens `jump` once its file shows, with no way back: for a list
    /// clicked while stepping, which first goes back to the whole range.
    pub fn open_when_shown(&mut self, jump: Jump, cx: &mut Context<Self>) {
        if let Some(go) = self.route(cx) {
            go(Go::Jump(jump), cx);
            return;
        }
        self.jumps.go(jump, None);
    }

    /// Opens `path` at `line`, flashed, with no way back: from a list,
    /// like the Comments panel's.
    pub fn open_at(&mut self, path: String, line: u32, side: Side, cx: &mut Context<Self>) {
        let jump = Jump {
            path: path.clone(),
            lines: vec![line],
            side: Some(side),
        };
        if self.path() == Some(path.as_str()) {
            self.jumps.pending = Some(jump);
            self.show_pending(cx);
            return;
        }
        if let Some(go) = self.route(cx) {
            go(Go::Jump(jump), cx);
            return;
        }
        if !self.can_show(&path, cx) {
            return;
        }
        self.jumps.go(jump, None);
        self.model.update(cx, |m, cx| m.select(Some(path), cx));
    }

    /// Back from a file ⌘+click opened outside the diff, as the mouse's
    /// Back button does. False when none shows.
    pub fn leave_visit(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.visiting() || self.jumps.back.is_none() {
            return false;
        }
        self.go_back(cx);
        true
    }

    /// Opens again the file ⌘+click opened that Back left, as the
    /// mouse's Forward button does. False when there is none.
    pub fn revisit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(def) = self.jumps.ahead.take() else {
            return false;
        };
        self.visit(def, cx);
        true
    }

    /// Back to the file a jump came from, where it was.
    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        let Some(back) = self.jumps.back.take() else {
            return;
        };
        self.jumps.arriving = Some(back.path.clone());
        self.jumps.return_to = back.anchor;
        self.jumps.pending = None;
        if let Some(o) = self.outside.file.clone().filter(|_| self.visiting()) {
            // Its card is still picked: show it again.
            self.outside.file = None;
            self.file = None;
            self.outside.excerpts = None;
            self.sync(cx);
            // Forward goes there again.
            self.jumps.ahead = Some(Definition {
                path: o.path.clone(),
                name: String::new(),
                line: o.lines.keys().next().copied(),
                confirmed: true,
                operation: None,
            });
            cx.notify();
            return;
        }
        self.model.update(cx, |m, cx| m.select(Some(back.path), cx));
    }

    /// Ctrl+click on a name: to where it is defined. In this file when
    /// the line shows, else as a jump.
    ///
    /// An API call goes to the code that serves it, in any repo. When
    /// several places serve it, a list of them opens `at` instead.
    pub(super) fn follow(&mut self, def: Definition, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else {
            return;
        };
        if let Some(op) = &def.operation {
            let mut servers = links::servers(&self.links.outgoing, file.path(), op);
            if servers.len() > 1 {
                self.open_servers(&def.name, servers, at, cx);
                return;
            }
            if let Some(one) = servers.pop() {
                return self.go_to_def(one, &file, cx);
            }
        }
        self.go_to_def(def, &file, cx);
    }

    /// Goes to `def`, from `file`.
    pub(super) fn go_to_def(&mut self, def: Definition, file: &FileNode, cx: &mut Context<Self>) {
        if def.path == file.path()
            && let Some(line) = def.line
            && let Some(at) = data::find_span(&self.body.rows, Side::of(file), line, line)
        {
            self.flash_rows(vec![at], cx);
            return;
        }
        // Outside the diff, and not on the canvas: no card for it.
        if def.path != file.path() && !self.can_show(&def.path, cx) {
            self.visit(def, cx);
            return;
        }
        self.jump_to(
            Jump {
                path: def.path,
                lines: def.line.into_iter().collect(),
                side: None,
            },
            cx,
        );
    }

    /// Shows the lines a jump asked for, once the rows are there: in the
    /// diff when they all are, else in the whole file.
    pub(super) fn show_pending(&mut self, cx: &mut Context<Self>) {
        let (Some(jump), Some(file)) = (self.jumps.pending.clone(), self.file.clone()) else {
            return;
        };
        if self.loading.is_some() {
            return;
        }
        if jump.lines.is_empty() {
            self.jumps.pending = None;
            if self.embed.is_some() {
                // Its header in view: the slots above its rows.
                let at = self.above().saturating_sub(crate::standard::logic::HEAD);
                self.scroll.scroll_to_item_strict(at, ScrollStrategy::Top);
            } else {
                let top = self.scroll.0.borrow().base_handle.clone();
                top.set_offset(point(top.offset().x, px(0.0)));
            }
            cx.notify();
            return;
        }
        let side = jump.side.unwrap_or(Side::of(&file));
        if let Some(found) = data::find_lines(&self.body.rows, side, &jump.lines) {
            self.jumps.pending = None;
            self.flash_rows(found, cx);
            return;
        }
        if !self.shows_whole() && self.has_whole() {
            // The whole file, until another file shows. The jump waits
            // for it.
            self.peek = true;
            self.refresh(false, None, cx);
            return;
        }
        // A deleted file has no whole file: the lines the diff has.
        self.jumps.pending = None;
        let (from, to) = (
            jump.lines.iter().min().copied().unwrap_or(1),
            jump.lines.iter().max().copied().unwrap_or(1),
        );
        if let Some(at) = data::find_span(&self.body.rows, side, from, to) {
            self.flash_rows(vec![at], cx);
        }
    }
}
