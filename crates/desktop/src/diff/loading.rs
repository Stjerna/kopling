//! What the panel loads and shows around the diff: the whole file,
//! blame, notes, comments, and the sections above it.

use super::*;

/// Who last changed each line, left of the line numbers.
#[derive(Default)]
pub(super) struct BlameColumn {
    /// It shows. Stays on from file to file.
    pub(super) on: bool,
    /// The open file's blame, by its path, once loaded.
    loaded: Option<(String, Arc<api::blame::Blame>)>,
    /// Loads it. A newer one takes its place.
    loading: Option<Task<()>>,
}

/// The summary steps' notes on the open file's lines.
pub(super) struct Notes {
    /// They show under their lines. Stays from file to file.
    pub(super) on: bool,
    pub(super) all: Vec<crate::summary::steps::LineNote>,
    /// Folded to one row, by their label, like "2.3".
    folded: HashSet<String>,
    /// The ones that show, each with its rows: what `Row::Note` points at.
    pub(super) shown: Rc<Vec<draw::ShownNote>>,
}

impl Default for Notes {
    fn default() -> Self {
        Notes {
            on: true,
            all: Vec::new(),
            folded: HashSet::new(),
            shown: Rc::default(),
        }
    }
}

/// The lines around the hunks, past the diff's own.
#[derive(Default)]
pub(super) struct Around {
    /// How many show around each hunk.
    pub(super) expand: expand::Expand,
    /// The file's lines they come from, once loaded.
    lines: Option<AroundLines>,
    /// Loads them. A newer one takes its place.
    loading: Option<(Arc<FileNode>, Task<()>)>,
}

/// A file's lines, as they are at the end of `range` or of `step`.
struct AroundLines {
    file: Arc<FileNode>,
    range: DiffRange,
    step: Option<String>,
    lines: Arc<Vec<data::WholeLine>>,
}

impl DiffPanel {
    /// What links the open file to others, in `graph`.
    pub(super) fn links_of(&self, graph: Option<Arc<Graph>>) -> Links {
        let (Some(file), Some(g)) = (&self.file, graph) else {
            return Links::default();
        };
        let path = file.path();
        let outgoing: Vec<Edge> = g.edges.iter().filter(|e| e.from == path).cloned().collect();
        let incoming: Vec<Edge> = g.edges.iter().filter(|e| e.to == path).cloned().collect();
        Links {
            heads: links::head_callers(&g.files, &g.edges, path),
            defs: Rc::new(links::definitions(file, &outgoing)),
            // A deleted file's lines are on the old side, which the
            // graph's names aren't.
            defined: Rc::new(if file.new_path.is_some() {
                uses::defined_names(file)
            } else {
                HashMap::new()
            }),
            outgoing,
            incoming,
            graph: Some(g),
        }
    }

    /// Works out the rows above the diff again.
    pub(super) fn lay_out_sections(&mut self) {
        // The page has its own header for each file, and no sections.
        if self.embed.is_some() {
            self.sections = Rc::default();
            return;
        }
        if let Some(o) = &self.outside.file {
            self.sections = Rc::new(o.sections(self.columns));
            return;
        }
        let Some(file) = &self.file else {
            return;
        };
        self.sections = Rc::new(sections::sections(&sections::Input {
            file,
            outgoing: self.links.outgoing.iter().collect(),
            incoming: self.links.incoming.iter().collect(),
            heads: &self.links.heads,
            open: &self.open,
            columns: self.columns,
            flags: &self.flags,
            unchanged: self.unchanged_links,
        }));
    }

    /// Whether the file can show whole: a changed text file that still
    /// exists. A file outside the diff shows its excerpts only.
    pub(crate) fn has_whole(&self) -> bool {
        self.outside.file.is_none() && self.file.as_ref().is_some_and(|f| f.has_whole())
    }

    /// Whether the whole file shows, or will once it has loaded.
    pub(crate) fn shows_whole(&self) -> bool {
        (self.whole || self.peek) && self.has_whole()
    }

    /// Works out the rows again. With `keep`, what shows now stays until
    /// the whole file has loaded, so an edit doesn't flash. `anchor` is
    /// the line to bring back to the top.
    pub(super) fn refresh(&mut self, keep: bool, anchor: Option<Anchor>, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else {
            return;
        };
        self.loading = None;
        if self.blame.on {
            self.load_blame(cx);
        }
        if self.outside.file.is_some() {
            self.load_excerpts(keep, cx);
        } else if self.shows_whole() {
            if !keep {
                self.body = Body::note("Loading…");
            }
            self.load_whole(file, anchor, cx);
        } else {
            self.body = match file.note() {
                Some(note) => Body::note(note),
                None => {
                    let rows = match self.has_whole() {
                        true => {
                            let lines = self.around_lines(&file, cx);
                            expand::rows(
                                &file,
                                lines.as_deref().map(|l| &l[..]),
                                &self.around.expand,
                            )
                        }
                        false => data::rows(&file),
                    };
                    let rows = if self.findings {
                        rows
                    } else {
                        data::without_findings(rows)
                    };
                    let rows = self.with_notes(rows);
                    self.with_comments(Body::of(rows), cx)
                }
            };
            self.go_to(anchor);
            self.show_pending(cx);
        }
        cx.notify();
    }

    /// The open file's lines, for the lines around its hunks. Until they
    /// have loaded, `None`, and they load, and the rows are worked out
    /// again once they come.
    fn around_lines(
        &mut self,
        file: &Arc<FileNode>,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Vec<data::WholeLine>>> {
        let step = self.model.read(cx).step_id();
        if let Some(a) = &self.around.lines
            && Arc::ptr_eq(&a.file, file)
            && a.range == self.range
            && a.step == step
        {
            return Some(a.lines.clone());
        }
        if self
            .around
            .loading
            .as_ref()
            .is_some_and(|(f, _)| Arc::ptr_eq(f, file))
        {
            return None;
        }
        let (server, repo, range) = (self.server.clone(), self.repo.clone(), self.range.clone());
        let own = self.own(file.path()).to_string();
        let file = file.clone();
        let work = cx.background_spawn({
            let (range, step) = (range.clone(), step.clone());
            async move { api::graph::whole_file(&server, &repo, &range, step.as_deref(), &own) }
        });
        let task = cx.spawn({
            let file = file.clone();
            async move |this, cx| {
                let result = work.await;
                let _ = this.update(cx, |this, cx| {
                    this.around.loading = None;
                    match result {
                        Ok(lines) if this.file.as_ref().is_some_and(|f| Arc::ptr_eq(f, &file)) => {
                            this.around.lines = Some(AroundLines {
                                file,
                                range,
                                step,
                                lines: Arc::new(lines),
                            });
                            if !this.shows_whole() {
                                let anchor = this.anchor();
                                this.refresh(true, anchor, cx);
                            }
                        }
                        Ok(_) => {}
                        Err(e) => {
                            kopling_log::warn!("couldn't load the lines around the diff: {e:#}")
                        }
                    }
                });
            }
        });
        self.around.loading = Some((file, task));
        None
    }

    /// Shows more of the lines the diff hides between hunk `after` and
    /// hunk `before`.
    pub(super) fn show_hidden(
        &mut self,
        after: Option<usize>,
        before: Option<usize>,
        way: expand::Way,
        cx: &mut Context<Self>,
    ) {
        self.around.expand.more(after, before, way);
        // The scroll stays: the new lines show where the clicked row was.
        self.refresh(true, None, cx);
    }

    /// Asks the server for the whole file, and shows it when it comes.
    pub(super) fn load_whole(
        &mut self,
        file: Arc<FileNode>,
        anchor: Option<Anchor>,
        cx: &mut Context<Self>,
    ) {
        let (server, repo, range) = (self.server.clone(), self.repo.clone(), self.range.clone());
        let step = self.model.read(cx).step_id();
        let own = self.own(file.path()).to_string();
        let findings = self.findings;
        let work = cx.background_spawn(async move {
            let lines = api::graph::whole_file(&server, &repo, &range, step.as_deref(), &own)?;
            let rows = data::whole_rows(&lines, &file);
            anyhow::Ok(if findings {
                rows
            } else {
                data::without_findings(rows)
            })
        });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                this.body = match result {
                    Ok(rows) if rows.is_empty() => Body::note("The file is empty."),
                    Ok(rows) => {
                        let rows = this.with_notes(rows);
                        this.with_comments(Body::of(rows), cx)
                    }
                    Err(e) => Body::note(format!("Couldn't load the file: {e:#}")),
                };
                this.go_to(anchor);
                this.show_pending(cx);
                cx.notify();
            });
        }));
    }

    /// `rows` with the notes that show under their lines, and what
    /// their rows draw.
    pub(super) fn with_notes(&mut self, rows: Vec<Row>) -> Vec<Row> {
        let shown: Vec<draw::ShownNote> = if self.notes.on {
            self.notes
                .all
                .iter()
                .map(|n| draw::ShownNote {
                    parts: data::note_parts(
                        &n.text,
                        data::NOTE_CHARS,
                        self.notes.folded.contains(&n.label),
                    ),
                    note: n.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        let at: Vec<(u32, bool, usize)> = shown
            .iter()
            .map(|s| (s.note.line, s.note.old, s.parts.len()))
            .collect();
        self.notes.shown = Rc::new(shown);
        data::with_notes(rows, &at)
    }

    /// Whether the open file has notes, for the Notes button.
    pub(crate) fn has_notes(&self) -> bool {
        !self.notes.all.is_empty()
    }

    /// Shows or hides the steps' notes.
    pub fn toggle_notes(&mut self, cx: &mut Context<Self>) {
        self.notes.on = !self.notes.on;
        let anchor = self.anchor();
        self.refresh(true, anchor, cx);
    }

    /// Folds the note `label` to one row, or opens it again.
    pub fn toggle_fold(&mut self, label: &str, cx: &mut Context<Self>) {
        if !self.notes.folded.remove(label) {
            self.notes.folded.insert(label.to_string());
        }
        let anchor = self.anchor();
        self.refresh(true, anchor, cx);
    }

    /// Shows or hides who last changed each line.
    pub fn toggle_blame(&mut self, cx: &mut Context<Self>) {
        self.blame.on = !self.blame.on;
        if self.blame.on {
            self.load_blame(cx);
        }
        cx.notify();
    }

    /// Asks the server who last changed each line of the open file. What
    /// shows now stays until it comes.
    pub(super) fn load_blame(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone().filter(|_| self.has_whole()) else {
            return;
        };
        let (server, repo, range) = (self.server.clone(), self.repo.clone(), self.range.clone());
        let step = self.model.read(cx).step_id();
        let own = self.own(file.path()).to_string();
        let path = file.path().to_string();
        if self.blame.loaded.as_ref().is_some_and(|(p, _)| *p != path) {
            self.blame.loaded = None;
        }
        let work = cx.background_spawn(async move {
            api::blame::blame(&server, &repo, &range, step.as_deref(), &own)
        });
        self.blame.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.blame.loading = None;
                match result {
                    Ok(blame) if this.path() == Some(path.as_str()) => {
                        this.blame.loaded = Some((path, Arc::new(blame)));
                    }
                    Ok(_) => {}
                    Err(e) => kopling_log::warn!("couldn't load the blame of {path}: {e:#}"),
                }
                cx.notify();
            });
        }));
    }

    /// The blame column, when it shows and has loaded: and which rows
    /// start a run of lines from one commit, so they name it.
    pub(super) fn blame_shown(&self) -> Option<Rc<draw::BlameShown>> {
        if !self.blame.on || !self.has_whole() {
            return None;
        }
        let (path, blame) = self.blame.loaded.as_ref()?;
        if self.path() != Some(path.as_str()) {
            return None;
        }
        let above = self.above();
        let mut firsts = HashSet::new();
        let mut last = None;
        for (i, row) in self.body.rows.iter().enumerate() {
            let line = match row {
                Row::Code(c) if c.kind != data::LineKind::Removed => c.new_no,
                _ => None,
            };
            let run = line.and_then(|l| blame.at(l)).map(|(run, _)| run);
            if run.is_some() && run != last {
                firsts.insert(above + i);
            }
            last = run;
        }
        Some(Rc::new(draw::BlameShown {
            blame: blame.clone(),
            firsts,
            now: crate::comments::time::now(),
        }))
    }

    /// `body` with the line comments in.
    pub(super) fn with_comments(&self, mut body: Body, cx: &App) -> Body {
        let (rows, shown) = self.weave(&body.base, cx);
        body.set_rows(rows, shown);
        body
    }

    /// Switches between the diff and the whole file, keeping the line at
    /// the top where it is.
    pub fn toggle_whole(&mut self, cx: &mut Context<Self>) {
        if !self.has_whole() {
            return;
        }
        let anchor = self.anchor();
        self.whole = !self.shows_whole();
        self.peek = false;
        self.refresh(false, anchor, cx);
    }
}
