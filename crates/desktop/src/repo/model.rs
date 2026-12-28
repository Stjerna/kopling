//! One tab's state, shared by all its views: what is loaded and what is
//! picked. The canvas, the side panels, the top bar and the dialogs are
//! views of it. They read its fields, and change it through its methods,
//! which call `cx.notify()`: every view that observes it draws again.
//!
//! It holds a list of repos, each with its range and graph. With several,
//! paths have the repo's key in front: see `crate::repos`.

use std::sync::Arc;

use anyhow::Result;
use gpui_kit::*;
use kopling_canvas::{Grouping, Options, View, Workspace, build_view};

use crate::api;
use crate::api::repo::RepoInfo;
use crate::graph::{DiffRange, FileNode, Graph};
use crate::server::Server;
use crate::world::{World, lay_out};

/// One repo in the tab.
pub struct Source {
    /// The repo's folder, as it was opened.
    pub path: String,
    /// Its folder's name, for the tab and the top bar.
    pub name: SharedString,
    /// The range picked for it. `None` takes the one `/api/repo` gives.
    pub asked: Option<DiffRange>,
    /// What `/api/repo` said, once loaded.
    pub info: Option<RepoInfo>,
    /// The range of the graph that shows.
    pub range: Option<DiffRange>,
    /// Its graph, with `key` in front of its paths.
    pub graph: Option<Arc<Graph>>,
    /// Put before its paths on the canvas, like `web`. Empty with one
    /// repo.
    pub key: String,
}

impl Source {
    /// A repo at `path`, not loaded yet.
    pub fn new(path: String, asked: Option<DiffRange>) -> Self {
        let name = crate::repos::workspace::base_name(&path).to_string();
        Source {
            path,
            name: name.into(),
            asked,
            info: None,
            range: None,
            graph: None,
            key: String::new(),
        }
    }
}

/// A dialog over the tab. One shows at a time. A feature adds a kind
/// here, and a line in `Tab::dialog`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialog {
    /// The repo picker, on `o`: `home.picker`.
    OpenRepo,
    /// What an agent was sent: `comments.sent`.
    Sent,
    /// Commit or discard: `git.dialog`.
    Git,
    /// Pick an editor: `editor.picker`.
    Editor,
    /// Settings: `settings.dialog`.
    Settings,
    /// Review a pull request: `github_review.dialog`.
    Review,
    /// Choose where comments go: `agents.picker`.
    Agents,
}

/// Something over the canvas that isn't a dialog, like find-a-file. A
/// feature adds a kind here, and a line in `Tab::overlay`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Overlay {
    /// The range drawer, on `g`.
    Range,
    /// Find a file, on `/`: `find.search`.
    Find,
}

pub struct Model {
    pub server: Server,
    pub repos: Vec<Source>,
    /// Every repo's graph in one, with API calls linked: the canvas's
    /// paths. The diff panel and the counts read it.
    pub graph: Option<Arc<Graph>>,
    /// What shows: grouping, outside files, generated files.
    pub options: Options,
    /// The repos' graphs in one, in the canvas crate's types.
    pub workspace: Option<Arc<Workspace>>,
    /// What the canvas shows, after `options`.
    pub view: Option<Arc<View>>,
    /// `view`, laid out. A new one each layout, so a view can tell.
    pub world: Option<Arc<World>>,
    /// The selected card: a file's path, or a closed group's key.
    pub selected: Option<String>,
    /// Files opened to show their changed functions.
    pub opened: Vec<String>,
    /// Groups of files with the same edit opened to show their files.
    pub expanded: Vec<String>,
    /// Why the last load failed. Cleared when one works, or by hand.
    pub error: Option<String>,
    pub dialog: Option<Dialog>,
    pub overlay: Option<Overlay>,
    loading: Option<Task<()>>,
    /// The repo changed while it was loading: load again after.
    again: bool,
    laying: Option<Task<()>>,
    /// `KOPLING_OPEN=NAME`: the file to select once loaded.
    open_first: Option<String>,
    pub home: crate::home::State,
    pub range: crate::range::State,
    pub find: crate::find::State,
    pub comments: crate::comments::State,
    /// Where the tab's comments go: `agents`.
    pub agents: crate::agents::State,
    pub filters: crate::filters::State,
    pub functions: crate::functions::State,
    pub live: crate::live::State,
    pub summary: crate::summary::State,
    pub findings: crate::findings::State,
    pub steps: crate::steps::State,
    pub reading: crate::reading::State,
    /// **Show › Unchanged dependencies**: lines and Imports / Exports where none
    /// of the names used changed. Off by default.
    pub unchanged_links: bool,
    /// **Names on lines**: which lines show their names.
    pub line_names: crate::link_names::Shown,
    /// **Direction**: which way links run in Flow and Folders.
    pub direction: kopling_canvas::Direction,
    pub git: crate::git::State,
    pub editor: crate::editor::State,
    pub lsp: crate::lsp::State,
    pub menu: crate::menu::State,
    pub settings: crate::settings::State,
    pub moving: crate::moving::State,
    pub tutorial: crate::tutorial::State,
    pub github_review: crate::github::review::State,
    pub progress: crate::progress::State,
    pub viewed: crate::viewed::State,
    pub diff_view: crate::diff_view::State,
    pub standard: crate::standard::State,
}

/// What a load brings.
pub(crate) struct Loaded {
    /// Each repo's part, in the tab's order.
    parts: Vec<Part>,
    /// The first repo's range.
    range: DiffRange,
    /// Every repo's graph in one.
    pub(crate) graph: Graph,
    workspace: Workspace,
    view: View,
    show_outside: bool,
    /// Checked by language servers or not, and whether a second load
    /// follows: see `lsp`.
    how: crate::lsp::How,
}

/// One repo's part of a load.
struct Part {
    path: String,
    info: RepoInfo,
    range: DiffRange,
    key: String,
    graph: Graph,
}

impl Model {
    /// A tab on `sources`: one repo, or several on one canvas. Each has
    /// its path and range, or `None` for the one `/api/repo` gives.
    pub fn new(
        server: Server,
        sources: Vec<(String, Option<DiffRange>)>,
        grouping: Grouping,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = sources.first().map(|s| s.0.clone()).unwrap_or_default();
        // For trying it on a bigger change: the last N commits.
        let last = std::env::var("KOPLING_LAST")
            .ok()
            .and_then(|n| n.parse().ok())
            .map(|n| DiffRange::LastCommits { n });
        let live = crate::live::State::new(server.clone(), path.clone(), cx);
        let mut this = Model {
            server,
            repos: sources
                .into_iter()
                .map(|(p, asked)| Source::new(p, asked.or_else(|| last.clone())))
                .collect(),
            graph: None,
            options: Options {
                grouping,
                ..Options::default()
            },
            workspace: None,
            view: None,
            world: None,
            selected: None,
            opened: Vec::new(),
            expanded: Vec::new(),
            error: None,
            dialog: None,
            overlay: None,
            loading: None,
            again: false,
            laying: None,
            open_first: std::env::var("KOPLING_OPEN").ok(),
            home: Default::default(),
            range: Default::default(),
            find: Default::default(),
            comments: Default::default(),
            agents: Default::default(),
            filters: Default::default(),
            functions: Default::default(),
            live,
            summary: Default::default(),
            findings: crate::findings::State::new(crate::saved_view::findings(cx)),
            steps: Default::default(),
            reading: Default::default(),
            unchanged_links: crate::saved_view::unchanged_links(cx),
            line_names: crate::saved_view::line_names(cx),
            direction: crate::saved_view::direction(cx),
            git: Default::default(),
            editor: Default::default(),
            lsp: Default::default(),
            menu: Default::default(),
            settings: Default::default(),
            moving: crate::moving::State::new(cx),
            tutorial: Default::default(),
            github_review: Default::default(),
            progress: Default::default(),
            viewed: crate::viewed::State::new(cx),
            diff_view: Default::default(),
            standard: crate::standard::State::new(cx),
        };
        this.reload(cx);
        this.follow_settings(cx);
        this.remember_canvas(cx);
        // Its pull requests leave the server's list with it.
        let id = cx.entity_id();
        cx.on_release(move |m: &mut Model, cx| {
            crate::github::open_pulls::forget(id, m.server.clone(), cx)
        })
        .detach();
        this
    }

    /// Follows Settings while the tab is open: loads the changes again
    /// when tabs or whitespace show another way, and lays the canvas out
    /// again when its direction turned.
    fn follow_settings(&self, cx: &mut Context<Self>) {
        let how = |cx: &App| {
            let code = crate::code::of(cx);
            (code.tab, code.ignore_whitespace)
        };
        let mut was = how(cx);
        cx.observe_global::<crate::code::Code>(move |m, cx| {
            let now = how(cx);
            if now != was {
                was = now;
                // The same change: the view stays where it is.
                m.git.quiet = true;
                m.reload(cx);
            }
        })
        .detach();
        cx.observe_global::<crate::saved_view::Saved>(|m, cx| {
            let direction = crate::saved_view::direction(cx);
            if direction != m.direction {
                m.direction = direction;
                m.lay_out(cx);
                cx.notify();
            }
        })
        .detach();
    }

    /// Puts this canvas's repos on top of the start page's Recent list.
    pub(crate) fn remember_canvas(&self, cx: &mut Context<Self>) {
        let repos: Vec<String> = self.repos.iter().map(|r| r.path.clone()).collect();
        let server = self.server.clone();
        cx.background_spawn(async move {
            crate::home::canvases::remember(&repos, || {
                crate::api::repo::recent(&server).unwrap_or_default()
            });
        })
        .detach();
    }

    /// The first repo: the only one, for now.
    pub fn repo(&self) -> &Source {
        &self.repos[0]
    }

    /// Whether a load runs.
    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// The changed file at `path`, in any repo.
    pub fn file(&self, path: &str) -> Option<&Arc<FileNode>> {
        self.graph.as_ref()?.file(path)
    }

    /// The selected card's file, when it is a changed file.
    pub fn selected_file(&self) -> Option<&Arc<FileNode>> {
        self.file(self.selected.as_deref()?)
    }

    /// Loads the changes again, off the main thread.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.loading.is_some() {
            self.again = true;
            return;
        }
        let server = self.server.clone();
        let sources = self.sources();
        let options = self.options;
        let outside = crate::saved_view::outside(cx);
        let step = self.step_load();
        let how = self.load_how();
        self.load_started(how == crate::lsp::How::Checked || self.steps.stepped());
        let work = cx
            .background_spawn(async move { load(&server, &sources, step, options, outside, how) });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = None;
                match result {
                    Ok(loaded) => this.loaded(loaded, cx),
                    Err(e) => this.error = Some(format!("{e:#}")),
                }
                if std::mem::take(&mut this.again) {
                    this.reload(cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn loaded(&mut self, loaded: Loaded, cx: &mut Context<Self>) {
        // The checked graph after the quick one is the same load.
        let again = loaded.how == crate::lsp::How::Upgrade;
        if again {
            self.moving.carry();
        }
        if !again {
            crate::live::loaded(self, &loaded.range, &loaded.graph, cx);
            crate::steps::loaded(self, &loaded.range, &loaded.graph, cx);
        }
        // Repos added or taken off while it loaded: the next load shows
        // them.
        let paths: Vec<&str> = loaded.parts.iter().map(|p| p.path.as_str()).collect();
        if paths
            != self
                .repos
                .iter()
                .map(|r| r.path.as_str())
                .collect::<Vec<_>>()
        {
            self.reload(cx);
            return;
        }
        for (source, part) in self.repos.iter_mut().zip(loaded.parts) {
            source.info = Some(part.info);
            source.range = Some(part.range);
            source.key = part.key;
            source.graph = Some(Arc::new(part.graph));
        }
        self.graph = Some(Arc::new(loaded.graph));
        self.findings.loaded(self.graph.as_deref());
        // Another tab may have switched these.
        self.findings.on = crate::saved_view::findings(cx);
        self.unchanged_links = crate::saved_view::unchanged_links(cx);
        self.line_names = crate::saved_view::line_names(cx);
        self.direction = crate::saved_view::direction(cx);
        self.options.show_outside = loaded.show_outside;
        self.workspace = Some(Arc::new(loaded.workspace));
        self.view = Some(Arc::new(loaded.view));
        self.error = None;
        if let Some(name) = self.open_first.take() {
            let graph = self.graph.as_ref();
            self.selected = graph
                .and_then(|g| g.files.iter().find(|f| f.path().ends_with(&name)))
                .map(|f| f.path().to_string());
        }
        if let Some(view) = &self.view {
            self.functions.loaded(view);
        }
        if !again {
            self.connect_openers(cx);
            self.refresh_summary(cx);
            self.load_marks(cx);
            crate::diff_view::loaded(self, cx);
        }
        crate::github::open_pulls::tell(self, cx);
        // Comments' paths take the repos' keys, which may be new.
        self.place_comments(false, cx);
        self.sync_review(cx);
        // A load that isn't live or a step fits the canvas again: a new
        // range, Refresh. Not after a git action, which loads quietly
        // there.
        let quiet = std::mem::take(&mut self.git.quiet);
        if loaded.how == crate::lsp::How::Quick && !self.stepping() && !quiet {
            self.filters.refits += 1;
        }
        crate::lsp::loaded(self, loaded.how, cx);
        self.lay_out(cx);
    }

    /// The summary steps' notes, by the canvas path of their file, each on
    /// the line it shows on now: what the Diff view's cards show.
    fn card_notes(
        &self,
    ) -> std::collections::HashMap<String, Vec<crate::summary::steps::LineNote>> {
        if self.options.grouping != kopling_canvas::Grouping::Diff {
            return std::collections::HashMap::new();
        }
        let paths: std::collections::HashSet<&str> = self
            .steps()
            .iter()
            .flat_map(|s| s.notes.iter().map(|n| n.path.as_str()))
            .collect();
        paths
            .into_iter()
            .map(|p| {
                let file = self.file(p).map(|f| f.as_ref());
                let notes = crate::summary::steps::notes_on(self.steps(), None, p, file);
                (p.to_string(), notes)
            })
            .collect()
    }

    /// Lays out the view it has, off the main thread, and shows it.
    pub(crate) fn lay_out(&mut self, cx: &mut Context<Self>) {
        // With only what passes the filters, when they hide the rest.
        let Some(view) = self.view_to_lay_out() else {
            return;
        };
        let (opened, expanded) = (self.opened.clone(), self.expanded.clone());
        let whole = self.diff_view.loaded.clone();
        let wide = self.diff_view.wide();
        let graphs: Vec<_> = self.repos.iter().map(|r| r.graph.clone()).collect();
        let keep = self.moving.keep(self.world.as_deref());
        let findings = self.findings.on;
        let unchanged = self.unchanged_links;
        let notes = self.card_notes();
        let direction = self.direction;
        let work = cx.background_spawn(async move {
            let world = lay_out(
                &view, &graphs, &opened, &expanded, &whole, &wide, findings, unchanged, &notes,
                direction,
            );
            crate::moving::kept(world, keep)
        });
        self.laying = Some(cx.spawn(async move |this, cx| {
            let (world, shape) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.laying = None;
                this.moving.laid(shape);
                if let Some(sel) = &this.selected
                    && !world.nodes.iter().any(|n| n.end() == Some(sel.as_str()))
                {
                    this.selected = None;
                }
                this.world = Some(Arc::new(world));
                cx.notify();
            });
        }));
    }

    /// Selects the card of the file at `path`, or of a closed group, or
    /// none.
    pub fn select(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        if self.selected != path {
            self.selected = path;
            // In close-up the canvas shows the new file's links.
            if self.close_up() {
                self.refilter(cx);
            }
            cx.notify();
        }
    }

    /// Opens a group of files with the same edit to show its files, or
    /// closes it into one card again.
    pub fn toggle_group(&mut self, key: String, cx: &mut Context<Self>) {
        match self.expanded.iter().position(|k| *k == key) {
            Some(i) => {
                self.expanded.remove(i);
            }
            None => self.expanded.push(key),
        }
        self.lay_out(cx);
    }

    pub fn open_dialog(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        self.dialog = Some(dialog);
        cx.notify();
    }

    /// Closes what is on top: the dialog, the overlay, or the selection.
    pub fn close_top(&mut self, cx: &mut Context<Self>) {
        if self.dialog.take().is_none() && self.overlay.take().is_none() {
            self.selected = None;
        }
        cx.notify();
    }

    pub fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }
}

/// Loads the repos' changes from the server, each on its own thread,
/// and builds what the canvas shows. `sources` are each repo's path and
/// the range to show, or `None` for the repo's own; `step` the commit to
/// stop at, when stepping, and whether to show only its own changes.
/// `outside` is whether outside users show, if switched by hand: see
/// `filters`. `how` asks language servers to check it, or not: see `lsp`.
pub(crate) fn load(
    server: &Server,
    sources: &[(String, Option<DiffRange>)],
    step: Option<(String, bool)>,
    options: Options,
    outside: bool,
    how: crate::lsp::How,
) -> Result<Loaded> {
    use crate::repos::workspace as ws;
    let several = sources.len() > 1;
    let fetched: Vec<Result<_>> = std::thread::scope(|scope| {
        let threads: Vec<_> = sources
            .iter()
            .map(|(path, asked)| {
                let step = step.as_ref().map(|(id, alone)| (id.as_str(), *alone));
                scope.spawn(move || {
                    let info = api::repo::info(server, path)?;
                    let range = asked.clone().unwrap_or_else(|| info.range.clone());
                    let (workspace, graph) = crate::lsp::fetch(server, path, &range, step, how)?;
                    Ok((info, range, workspace, graph))
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|t| {
                t.join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("a load failed")))
            })
            .collect()
    });
    let mut each = Vec::new();
    for ((path, _), got) in sources.iter().zip(fetched) {
        // With several repos, it says which one failed.
        each.push(got.map_err(|e| match several {
            true => anyhow::anyhow!("{}: {e:#}", ws::base_name(path)),
            false => e,
        })?);
    }
    let roots: Vec<&str> = each.iter().map(|(i, ..)| i.repo_root.as_str()).collect();
    let keys = ws::repo_keys(&roots);
    let mut parts = Vec::new();
    let mut workspaces = Vec::new();
    let mut repos = Vec::new();
    for (((path, _), (info, range, workspace, graph)), key) in sources.iter().zip(each).zip(&keys) {
        repos.push(kopling_canvas::Repo {
            repo: path.clone(),
            root: info.repo_root.clone(),
            key: key.clone(),
        });
        workspaces.push(ws::prefix_workspace(key, workspace));
        parts.push(Part {
            path: path.clone(),
            info,
            range,
            key: key.clone(),
            graph: ws::prefix_graph(key, graph),
        });
    }
    let graphs: Vec<&Graph> = parts.iter().map(|p| &p.graph).collect();
    let links = ws::api_links(&graphs, &keys);
    let graph = ws::merge_graphs(&graphs, &links);
    let workspace = ws::merge_workspaces(workspaces, repos, &links);
    let range = parts.first().map(|p| p.range.clone()).unwrap_or_default();
    let show_outside = outside;
    let view = build_view(
        &workspace,
        Options {
            show_outside,
            ..options
        },
    );
    Ok(Loaded {
        parts,
        range,
        graph,
        workspace,
        view,
        show_outside,
        how,
    })
}
