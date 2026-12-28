//! The window: a tab per repo, and start tabs, to open one. It finds the
//! server in the background, so the window shows at once.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::base::TextSelection;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::api;
use crate::frames::Frames;
use crate::handoff::Pull;
use crate::home::{self, How, OnOpen, Picker};
use crate::hosts::HostKind;
use crate::keys::{self, OpenRepo};
use crate::repo::tab::Tab;
use crate::saved_view::Saved;
use crate::server::Server;
use crate::settings::dialog::SettingsDialog;
use crate::settings::{Host, Section};
use crate::tabs::{Page, Start, logic};
use crate::theme::Palette;

/// The background server, as the app knows it.
enum Connection {
    /// Being found, or started, in the background.
    Finding,
    Ready(Server),
    Failed(String),
}

pub struct Kopling {
    server: Connection,
    /// The tabs: never empty. A start tab when no repo is open.
    pub(crate) tabs: Vec<Page>,
    pub(crate) active: usize,
    /// Repos to open once the server is found: each set in a tab.
    waiting: Vec<Vec<String>>,
    /// Pull requests to open once the server is found, each with its
    /// repo's copy here, if it has one: see [`Kopling::open_pull`].
    waiting_pulls: Vec<(Pull, Option<String>)>,
    frames: Rc<Frames>,
    /// The server stopped: "Canvas stopped" shows until it is back.
    pub(crate) stopped: bool,
    /// Starting, restarting or stopping the server: see `control`.
    pub(crate) control: crate::control::State,
    pub(crate) logs: crate::logs::State,
    /// What's new since the last version seen, once after an update.
    whats_new: Vec<crate::whats_new::data::Section>,
    /// Settings, opened with no repo tab in front, as on a start tab or
    /// from the menu bar icon. A repo tab holds its own.
    settings: Option<Entity<SettingsDialog>>,
    /// "New to kopling?", in the corner, once the server is found.
    offer: Option<Entity<crate::tutorial::offer::Offer>>,
    /// The first-run setup, while it shows.
    pub(crate) onboarding: Option<Entity<crate::onboarding::Onboarding>>,
    /// **Set up your agent?**, for a user who updated.
    agent_card: Option<Entity<crate::onboarding::card::AgentCard>>,
    /// The tab bar, and the tabs closed: see `tabs`.
    pub(crate) tabs_ui: crate::tabs::State,
    _focus: Subscription,
}

/// The code hosts the server's build has. Blocks: call it off the main
/// thread.
fn code_hosts(server: &Server) -> Vec<HostKind> {
    let features = api::settings::features(server).unwrap_or_default();
    HostKind::ALL
        .into_iter()
        .filter(|h| features.iter().any(|f| f == h.feature()))
        .collect()
}

impl Kopling {
    /// The app in `window`: gpui-base's `Root` holds it, which draws the
    /// text selection and copies it.
    pub fn of(window: &Window, cx: &App) -> Option<Entity<Kopling>> {
        if let Some(Some(app)) = window.root::<Kopling>() {
            return Some(app);
        }
        let root = window.root::<gpui_kit::base::Root>().flatten()?;
        root.read(cx).view().clone().downcast::<Kopling>().ok()
    }

    /// The window's content. With no `server`, it finds or starts one in
    /// the background, and opens `repos` then, each set in a tab: the
    /// window shows at once.
    pub fn new(
        server: Option<Server>,
        repos: Vec<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        keys::bind(cx, &BTreeMap::new());
        let work = cx.background_spawn(async move {
            match server {
                Some(server) => Ok(server),
                None => Server::connect().map_err(|e| format!("{e:#}")),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = work.await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(server) => this.use_server(server, window, cx),
                Err(e) => {
                    this.server = Connection::Failed(e);
                    cx.notify();
                }
            });
        })
        .detach();
        // When what had the focus goes, like a dialog's field, the tab
        // takes it back, so its keys work again.
        let focus = cx.on_focus_lost(window, |this, window, cx| this.focus_tab(window, cx));
        // The system went light or dark: the tab bar and text fields follow.
        cx.observe_window_appearance(window, |_, _, cx| crate::themes::sync_component(cx))
            .detach();
        // A start tab, until the server is found: repos waiting for it
        // fill it then.
        let start = Page::Start(cx.new(|_| Start {
            picker: None,
            from: Vec::new(),
        }));
        Kopling {
            server: Connection::Finding,
            tabs: vec![start],
            active: 0,
            waiting: repos,
            waiting_pulls: Vec::new(),
            frames: Rc::new(Frames::new()),
            stopped: false,
            control: Default::default(),
            logs: Default::default(),
            whats_new: Vec::new(),
            settings: None,
            offer: None,
            onboarding: None,
            agent_card: None,
            tabs_ui: Default::default(),
            _focus: focus,
        }
    }

    /// Talks to `server` from now on: the one found at the start, or
    /// again after a restart. Open tabs move to it too.
    pub fn use_server(&mut self, server: Server, window: &mut Window, cx: &mut Context<Self>) {
        if let Connection::Ready(old) = &self.server {
            old.follow(&server);
            // Back after it stopped: every tab loads again.
            if std::mem::take(&mut self.stopped) {
                for tab in self.tabs.iter().filter_map(Page::repo) {
                    tab.update(cx, |t, cx| t.reload(cx));
                }
                cx.notify();
            }
            return;
        }
        let me = cx.entity().downgrade();
        self.offer = Some(crate::tutorial::offer::Offer::new(server.clone(), me, cx));
        self.start_onboarding(server.clone(), window, cx);
        self.show_whats_new(&server, window, cx);
        // The saved view first: tabs open the way it says.
        let work = cx.background_spawn({
            let server = server.clone();
            async move { api::view::get(&server).unwrap_or_default() }
        });
        self.server = Connection::Ready(server.clone());
        crate::settings::follow(server.clone(), cx);
        self.start_github(server.clone(), window, cx);
        // Start tabs made before it was found get their picker.
        for page in self.tabs.clone() {
            if let Page::Start(start) = page {
                let from = start.read(cx).from.clone();
                let picker = self.start_picker(server.clone(), from, window, cx);
                start.update(cx, |s, _| s.picker = Some(picker));
            }
        }
        cx.spawn_in(window, async move |this, cx| {
            let saved = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                cx.set_global(Saved(saved));
                for repos in std::mem::take(&mut this.waiting) {
                    this.open(repos, window, cx);
                }
                for (pull, local) in std::mem::take(&mut this.waiting_pulls) {
                    this.open_pull(pull, local, window, cx);
                }
                this.focus_tab(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The server stopped: "Canvas stopped" shows in place of the tabs.
    pub fn server_stopped(&mut self, cx: &mut Context<Self>) {
        if !self.stopped && !self.quiet_while_busy() {
            self.stopped = true;
            cx.notify();
        }
    }

    /// Shows what's new, if the server has something not seen yet.
    fn show_whats_new(&mut self, server: &Server, window: &mut Window, cx: &mut Context<Self>) {
        let work = crate::whats_new::unseen(server, cx);
        cx.spawn_in(window, async move |this, cx| {
            let sections = work.await;
            let _ = this.update(cx, |this, cx| {
                this.whats_new = sections;
                if this.whats_new.is_empty() {
                    this.tour_ready(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the server whether to show the first-run setup, or the
    /// agent card, and shows it.
    fn start_onboarding(&mut self, server: Server, window: &mut Window, cx: &mut Context<Self>) {
        let work = cx.background_spawn({
            let server = server.clone();
            async move {
                let status = api::onboarding::status(&server).unwrap_or_default();
                (status, code_hosts(&server))
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let (status, hosts) = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if status.show {
                    // New users start in the Standard view: the tabs
                    // open now, and the ones after.
                    for tab in &this.tabs {
                        if let Page::Repo(tab) = tab {
                            let model = tab.read(cx).model.clone();
                            model.update(cx, |m, cx| m.set_standard(true, cx));
                        }
                    }
                    let change = crate::api::view::SavedView {
                        standard: Some(true),
                        ..Default::default()
                    };
                    crate::saved_view::save_flag(&server, change, cx);
                    this.show_onboarding(server, hosts, window, cx);
                } else if status.offer_agents {
                    let me = cx.entity().downgrade();
                    this.agent_card = Some(crate::onboarding::card::AgentCard::new(
                        server.clone(),
                        me,
                        cx,
                    ));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// **Run setup again**: the first-run setup once more. The view stays
    /// as it is.
    fn run_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.server().cloned().filter(|_| !self.stopped) else {
            return;
        };
        let work = cx.background_spawn({
            let server = server.clone();
            async move { code_hosts(&server) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let hosts = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.onboarding.is_none() {
                    this.show_onboarding(server, hosts, window, cx);
                }
            });
        })
        .detach();
    }

    /// Shows the setup, and gives the focus back to the tab when it ends.
    fn show_onboarding(
        &mut self,
        server: Server,
        hosts: Vec<HostKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let me = cx.entity().downgrade();
        let on_end: crate::onboarding::OnEnd = std::rc::Rc::new(move |_, window, cx| {
            // After this update: Esc ends it from inside one of `Kopling`'s.
            let me = me.clone();
            window.defer(cx, move |window, cx| {
                let _ = me.update(cx, |this, cx| {
                    this.onboarding = None;
                    this.focus_tab(window, cx);
                    cx.notify();
                });
            });
        });
        let o = crate::onboarding::Onboarding::new(server, hosts, on_end, cx);
        let focus = o.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.onboarding = Some(o);
        cx.notify();
    }

    /// Closes What's new, and remembers it was seen.
    fn close_whats_new(&mut self, cx: &mut Context<Self>) {
        if self.whats_new.is_empty() {
            return;
        }
        self.whats_new.clear();
        if let Some(server) = self.server() {
            crate::whats_new::seen(server, cx);
        }
        self.tour_ready(cx);
        cx.notify();
    }

    /// What's new is out of the way: the tour's offer may show.
    fn tour_ready(&self, cx: &mut Context<Self>) {
        if let Some(offer) = &self.offer {
            offer.update(cx, |o, cx| o.ready(cx));
        }
    }

    /// The tour's offer, which also says while a demo is built.
    pub fn offer(&self) -> Option<Entity<crate::tutorial::offer::Offer>> {
        self.offer.clone()
    }

    /// Opens a tour's demo `repos` on `asked`, in a new tab or, `here`,
    /// in place of the tab in front. A tab on the same repos goes: the
    /// demo was built afresh.
    pub fn open_tour_tab(
        &mut self,
        repos: Vec<String>,
        asked: crate::graph::DiffRange,
        here: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Tab>> {
        let repo: Vec<String> = repos.into_iter().map(canonical).collect();
        let server = self.server().cloned()?;
        let frames = self.frames.clone();
        let tab = cx.new(|cx| Tab::new(server, repo.clone(), Some(asked), frames, cx));
        let slot = match here || logic::fills(&self.kinds(), self.active) {
            true => Some(self.active),
            false => self.find(&repo, cx),
        };
        match slot {
            Some(i) if i < self.tabs.len() => self.tabs[i] = Page::Repo(tab.clone()),
            _ => self.tabs.push(Page::Repo(tab.clone())),
        }
        let i = self.tabs.iter().position(|t| t.repo() == Some(&tab))?;
        self.select(i, window, cx);
        Some(tab)
    }

    /// A repo picker that opens what is picked in this window.
    fn picker(
        &self,
        server: Server,
        current: Vec<String>,
        prefer: How,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Picker> {
        let this = cx.entity().downgrade();
        let on_open: OnOpen = Rc::new(move |paths, how, window, cx| {
            let _ = this.update(cx, |this, cx| this.opened(paths, how, window, cx));
        });
        cx.new(|cx| Picker::new(server, current, prefer, on_open, window, cx))
    }

    /// A start tab's picker: a click opens a repo in this tab, and
    /// `from`, the repos of the tab it came from, top its recent list.
    fn start_picker(
        &self,
        server: Server,
        from: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Picker> {
        let picker = self.picker(server, Vec::new(), How::Here, window, cx);
        picker.update(cx, |p, cx| p.start_page(from, cx));
        picker
    }

    /// A start tab, with `from` on top of its recent list. Its picker
    /// waits for the server, if it isn't found yet.
    pub(crate) fn start_page(
        &mut self,
        from: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Page {
        crate::github::picker_opened(cx);
        let picker = self
            .server()
            .cloned()
            .map(|server| self.start_picker(server, from.clone(), window, cx));
        Page::Start(cx.new(|_| Start { picker, from }))
    }

    /// The start tab in front's picker.
    fn start_in_front(&self, cx: &App) -> Option<Entity<Picker>> {
        match self.tabs.get(self.active)? {
            Page::Start(start) => start.read(cx).picker.clone(),
            Page::Repo(_) => None,
        }
    }

    /// Shows the repo picker over the repo tab in front. On a start tab,
    /// its picker takes the focus. Enter opens what is picked as
    /// `prefer` says.
    pub(crate) fn show_picker(&mut self, prefer: How, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(server), Some(tab)) = (self.server().cloned(), self.active()) else {
            if let Some(picker) = self.start_in_front(cx) {
                Picker::focus(&picker, window, cx);
            }
            return;
        };
        let current = tab.read(cx).paths(cx);
        crate::github::picker_opened(cx);
        let picker = self.picker(server, current, prefer, window, cx);
        Picker::focus(&picker, window, cx);
        let model = tab.read(cx).model.clone();
        model.update(cx, |m, cx| m.show_picker(picker, cx));
    }

    /// Opens repos the picker checked, and closes the picker. Several
    /// open together on one canvas.
    fn opened(
        &mut self,
        paths: Vec<String>,
        how: How,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.active() {
            let model = tab.read(cx).model.clone();
            model.update(cx, |m, cx| m.close_top(cx));
        }
        match how {
            How::Here => self.open_here(paths, window, cx),
            How::NewTab => self.add(paths, window, cx),
            How::Add => match self.active() {
                Some(tab) => {
                    let model = tab.read(cx).model.clone();
                    let paths = paths.into_iter().map(canonical).collect();
                    model.update(cx, |m, cx| m.add_repos(paths, cx));
                    cx.notify();
                }
                None => self.add(paths, window, cx),
            },
        }
    }

    /// Opens `repo` here, on `range` when given, like a pull request
    /// from the GitHub lists, and closes the picker over the tab.
    pub fn open_range(
        &mut self,
        repo: String,
        range: Option<crate::graph::DiffRange>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(range) = range else {
            return self.opened(vec![repo], How::Here, window, cx);
        };
        if let Some(tab) = self.active() {
            let model = tab.read(cx).model.clone();
            model.update(cx, |m, cx| m.close_top(cx));
        }
        // A tab that shows it already picks the range; a new one loads
        // it first, not the repo's own range before it.
        let path = canonical(repo);
        match self.find(std::slice::from_ref(&path), cx) {
            Some(i) => {
                let i = self.show_found(i, window, cx);
                if let Some(tab) = self.tabs[i].repo() {
                    let model = tab.read(cx).model.clone();
                    model.update(cx, |m, cx| m.pick_range(range, cx));
                }
            }
            None => self.open_here_on(vec![path], Some(range), window, cx),
        }
    }

    /// GitHub for this window: its lists open repos and pull requests
    /// here, several picked together each in a tab of their own, and its dialogs show over everything.
    fn start_github(&mut self, server: Server, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let on_open: crate::github::OnOpen = Rc::new(move |path, range, window, cx| {
            let _ = this.update(cx, |this, cx| this.open_range(path, range, window, cx));
        });
        let this = cx.entity().downgrade();
        let on_new_tab: crate::github::OnNewTab = Rc::new(move |pulls, window, cx| {
            let _ = this.update(cx, |this, cx| {
                // The picker over the tab in front goes, as for one.
                if let Some(tab) = this.active() {
                    let model = tab.read(cx).model.clone();
                    model.update(cx, |m, cx| {
                        if m.dialog == Some(crate::repo::model::Dialog::OpenRepo) {
                            m.close_top(cx);
                        }
                    });
                }
                this.add_together(pulls, window, cx)
            });
        });
        let gitlab = crate::gitlab::start(server.clone(), cx);
        cx.observe(&gitlab, |_, _, cx| cx.notify()).detach();
        let hub = crate::github::start(server, on_open, on_new_tab, window, cx);
        cx.observe(&hub, |_, _, cx| cx.notify()).detach();
    }

    /// Opens Settings at `section`: in the repo tab in front, or over the
    /// window when there is none. It needs the server.
    pub fn open_settings(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Page::Repo(tab)) = self.tabs.get(self.active) {
            let model = tab.read(cx).model.clone();
            model.update(cx, |m, cx| m.open_settings(section, window, cx));
            return;
        }
        let Some(server) = self.server().cloned().filter(|_| !self.stopped) else {
            return;
        };
        let dialog = match &self.settings {
            Some(d) => {
                d.update(cx, |d, cx| d.pick(section, window, cx));
                d.clone()
            }
            None => {
                let host = Host::Window(cx.entity().downgrade());
                let d = cx.new(|cx| SettingsDialog::new(server, host, section, window, cx));
                self.settings = Some(d.clone());
                d
            }
        };
        dialog.update(cx, |d, cx| d.focus(window, cx));
        cx.notify();
    }

    /// Closes the window's Settings, and drops its sections: unsaved
    /// changes go.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings.take().is_some() {
            cx.notify();
        }
    }

    pub fn server(&self) -> Option<&Server> {
        match &self.server {
            Connection::Ready(server) => Some(server),
            _ => None,
        }
    }

    /// Opens `repos` in a tab, together on one canvas, or shows the tab
    /// that has them. Before the server is found, it waits. A folder that
    /// can't open says why, in the picker.
    pub fn open(&mut self, repos: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let repo: Vec<String> = repos.into_iter().map(canonical).collect();
        if let Some(i) = self.find(&repo, cx) {
            self.show_found(i, window, cx);
            return;
        }
        let server = match &self.server {
            Connection::Ready(server) => server.clone(),
            Connection::Finding => {
                self.waiting.push(repo);
                return;
            }
            Connection::Failed(_) => return,
        };
        let asked = repo.clone();
        let work = cx.background_spawn(async move {
            asked.iter().try_for_each(|path| home::check(&server, path))
        });
        cx.spawn_in(window, async move |this, cx| {
            let checked = work.await;
            let _ = this.update_in(cx, |this, window, cx| match checked {
                Ok(()) => this.add(repo, window, cx),
                Err(note) => this.say(note, window, cx),
            });
        })
        .detach();
    }

    /// Says why something didn't open, on a start tab: the one in front,
    /// or a new one.
    fn say(&mut self, note: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.start_in_front(cx).is_none() {
            self.new_tab(window, cx);
        }
        if let Some(picker) = self.start_in_front(cx) {
            picker.update(cx, |p, cx| p.show_note(note, cx));
        }
    }

    /// Opens `pull` in a new tab, for a click on the notification that
    /// asks for your review of it, even when a tab shows its repo
    /// already. It downloads it into the repo at `local` first, as the
    /// home lists do, or asks to clone the repo when it has no copy here.
    /// Before the server is found, it waits.
    pub fn open_pull(
        &mut self,
        pull: Pull,
        local: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = match &self.server {
            Connection::Ready(server) => server.clone(),
            Connection::Finding => {
                self.waiting_pulls.push((pull, local));
                return;
            }
            Connection::Failed(_) => return,
        };
        let Some(local) = local else {
            let me = cx.entity().downgrade();
            let (kind, host, repo) = (pull.kind, pull.host.clone(), pull.repo.clone());
            let then: crate::github::OnCloned = Rc::new(move |path, window, cx| {
                let pull = pull.clone();
                let _ = me.update(cx, |this, cx| this.open_pull(pull, Some(path), window, cx));
            });
            return crate::github::open::clone_then(kind, host, repo, then, window, cx);
        };
        let mark = pull.kind.mark(pull.number);
        kopling_log::info!("opening {}{mark} in {local}", pull.repo);
        let work = crate::github::open::download(&server, &local, pull.number, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(range) => this.add_new(local, range, window, cx),
                Err(e) => this.say(format!("{}{mark}: {e:#}", pull.repo), window, cx),
            });
        })
        .detach();
    }

    /// Opens `repo` on `range` in a new tab, even when a tab shows it
    /// already. A start tab in front fills with it.
    fn add_new(
        &mut self,
        repo: String,
        range: crate::graph::DiffRange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.server().cloned() else {
            return;
        };
        let frames = self.frames.clone();
        let repo = vec![canonical(repo)];
        let tab = cx.new(|cx| Tab::new(server, repo, Some(range), frames, cx));
        self.place(tab, window, cx);
    }

    /// Opens `repos` in a new tab, each on its own range, even when a tab
    /// shows them already: several pull requests on one canvas. A start
    /// tab in front fills with them.
    fn add_together(
        &mut self,
        repos: Vec<(String, crate::graph::DiffRange)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(server) = self.server().cloned() else {
            return;
        };
        if repos.is_empty() {
            return;
        }
        let frames = self.frames.clone();
        let sources = repos
            .into_iter()
            .map(|(path, range)| (canonical(path), Some(range)))
            .collect();
        let tab = cx.new(|cx| Tab::with_sources(server, sources, frames, cx));
        self.place(tab, window, cx);
    }

    /// The tab that shows `repos`, canonical paths, and no others.
    fn find(&self, repos: &[String], cx: &App) -> Option<usize> {
        let mut want: Vec<&str> = repos.iter().map(String::as_str).collect();
        want.sort();
        self.tabs.iter().position(|t| {
            let Some(t) = t.repo() else {
                return false;
            };
            let paths = t.read(cx).paths(cx);
            let mut has: Vec<&str> = paths.iter().map(String::as_str).collect();
            has.sort();
            has == want
        })
    }

    /// Shows tab `i`, which has the repos asked for. A start tab in
    /// front goes: it was there to open them. Where tab `i` is then.
    fn show_found(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let mut i = i;
        if i != self.active && logic::fills(&self.kinds(), self.active) {
            self.tabs.remove(self.active);
            if i > self.active {
                i -= 1;
            }
        }
        self.select(i, window, cx);
        i
    }

    /// Puts a new repo tab in the window: in place of a start tab in
    /// front, else after the last tab.
    fn place(&mut self, tab: Entity<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let i = match logic::fills(&self.kinds(), self.active) {
            true => self.active,
            false => {
                self.tabs.push(Page::Repo(tab.clone()));
                self.tabs.len() - 1
            }
        };
        self.tabs[i] = Page::Repo(tab);
        self.select(i, window, cx);
    }

    /// Opens `repos` in a new tab, or shows the tab that has them.
    fn add(&mut self, repos: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.add_on(repos, None, window, cx);
    }

    /// Opens `repos` in a new tab, the first one on `range` if given.
    pub(crate) fn add_on(
        &mut self,
        repos: Vec<String>,
        range: Option<crate::graph::DiffRange>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo: Vec<String> = repos.into_iter().map(canonical).collect();
        if repo.is_empty() {
            return;
        }
        if let Some(i) = self.find(&repo, cx) {
            self.show_found(i, window, cx);
            return;
        }
        let Some(server) = self.server().cloned() else {
            return;
        };
        let frames = self.frames.clone();
        let tab = cx.new(|cx| Tab::new(server, repo, range, frames, cx));
        self.place(tab, window, cx);
    }

    /// Opens `repos` in place of the tab in front. A tab that shows them
    /// already comes to the front instead.
    pub fn open_here(&mut self, repos: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_here_on(repos, None, window, cx);
    }

    /// Opens `repos` in place of the tab in front, the first one on
    /// `range` if given.
    fn open_here_on(
        &mut self,
        repos: Vec<String>,
        range: Option<crate::graph::DiffRange>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo: Vec<String> = repos.into_iter().map(canonical).collect();
        if repo.is_empty() {
            return;
        }
        if self.find(&repo, cx).is_some() {
            return self.add_on(repo, range, window, cx);
        }
        let Some(server) = self.server().cloned() else {
            return;
        };
        let frames = self.frames.clone();
        let tab = cx.new(|cx| Tab::new(server, repo, range, frames, cx));
        // The old tab goes, and its live mode stops. A start tab fills.
        match self.tabs.get_mut(self.active) {
            Some(page) => *page = Page::Repo(tab),
            None => self.tabs.push(Page::Repo(tab)),
        }
        self.select(self.active.min(self.tabs.len() - 1), window, cx);
    }

    /// Opens `repos` for a `kopling` run, together on one canvas. A tab
    /// that has them already reloads, to show the changes the run asked
    /// for. A start tab in front fills with them.
    pub fn open_for_run(
        &mut self,
        repos: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo: Vec<String> = repos.into_iter().map(canonical).collect();
        let had = self.find(&repo, cx).is_some();
        self.open(repo, window, cx);
        if had && let Some(tab) = self.active() {
            let model = tab.read(cx).model.clone();
            model.update(cx, |m, cx| m.take_run_range(cx));
        }
    }

    /// The repo tab in front. `None` on a start tab.
    pub fn active(&self) -> Option<Entity<Tab>> {
        self.tabs.get(self.active)?.repo().cloned()
    }

    pub(crate) fn select(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = i;
        self.focus_tab(window, cx);
        cx.notify();
    }

    /// Shows the repo picker, for a run outside a repo: the start tab in
    /// front, or a new one.
    pub fn picker_for_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.start_in_front(cx) {
            Some(picker) => Picker::focus(&picker, window, cx),
            None => self.new_tab(window, cx),
        }
    }

    /// Gives the focus to the tab in front: a repo tab, or a start tab's
    /// field.
    fn focus_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The first-run setup keeps the focus while it shows: Enter goes on.
        if let Some(o) = &self.onboarding {
            let focus = o.read(cx).focus.clone();
            window.focus(&focus, cx);
            return;
        }
        if let Some(tab) = self.active() {
            let handle = tab.read(cx).focus_handle();
            window.focus(&handle, cx);
        } else if let Some(picker) = self.start_in_front(cx) {
            Picker::focus(&picker, window, cx);
        }
    }

    /// The window's title, from the tab in front. Set when it changes.
    fn sync_title(&mut self, window: &mut Window, cx: &App) {
        let name = self.active().map(|t| t.read(cx).name(cx));
        let title = logic::window_title(name.as_deref());
        if self.tabs_ui.title != title {
            window.set_window_title(&title);
            self.tabs_ui.title = title;
        }
    }

    /// A start tab: the picker, under "On this computer", with your
    /// GitHub pull requests and repos on its left.
    fn first_page(
        &self,
        app: &Entity<Kopling>,
        picker: Option<Entity<Picker>>,
        pal: Palette,
        narrow: bool,
        cx: &App,
    ) -> impl IntoElement {
        let note = match &self.server {
            Connection::Failed(e) => Some(format!("No kopling server: {e}")),
            Connection::Finding => Some("Finding kopling's server…".to_string()),
            Connection::Ready(_) => None,
        };
        div()
            .id("home")
            .size_full()
            .overflow_y_scroll()
            .bg(pal.bg)
            .text_color(pal.text)
            .text_size(px(14.0))
            .child(
                div()
                    .max_w(px(1200.0))
                    .mx_auto()
                    .px_4()
                    .py_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(note.map(|e| div().text_color(pal.muted).child(e)))
                    .when(matches!(self.server, Connection::Failed(_)), |el| {
                        el.child(div().flex().child(crate::control::start_button(
                            app,
                            self.control.job,
                            pal,
                        )))
                    })
                    .children(picker.map(|picker| {
                        let card = div()
                            .w_full()
                            .max_w(px(640.0))
                            .max_h(px(760.0))
                            .flex()
                            .flex_col()
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(pal.border)
                            .bg(pal.surface)
                            .shadow_md()
                            .child(
                                div()
                                    .px_4()
                                    .pt_3()
                                    .pb_1()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("On this computer"),
                            )
                            .child(picker);
                        crate::github::on_page(card.into_any_element(), narrow, cx)
                    })),
            )
    }
}

/// `repo` as one path for each folder, so a repo shows in one tab.
fn canonical(repo: String) -> String {
    std::fs::canonicalize(&repo)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or(repo)
}

impl Render for Kopling {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        self.sync_title(window, cx);
        let bar = crate::tabs::bar(self, pal, window, cx);
        let body = match self.tabs.get(self.active).cloned() {
            _ if self.stopped => {
                let start = crate::control::start_button(&cx.entity(), self.control.job, pal);
                crate::stopped::page(pal, start, cx).into_any_element()
            }
            Some(Page::Repo(tab)) => tab.into_any_element(),
            Some(Page::Start(start)) => {
                // One column under 860 px.
                let narrow = window.viewport_size().width < px(860.0);
                let picker = start.read(cx).picker.clone();
                self.first_page(&cx.entity(), picker, pal, narrow, cx)
                    .into_any_element()
            }
            None => div().into_any_element(),
        };
        let whats_new = (!self.whats_new.is_empty()).then(|| {
            let this = cx.entity().downgrade();
            let close = Box::new(move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.close_whats_new(cx));
            });
            crate::whats_new::dialog_of(&self.whats_new, pal, close, window, cx)
        });
        let showing = whats_new.is_some();
        // The first-run setup: Esc ends it, as **Skip setup** does.
        // One dialog at a time: while Connect or Clone shows, the one it
        // came from waits, and is back when that closes.
        let covered = crate::github::showing(cx);
        let onboarding = self.onboarding.clone().filter(|_| !covered).map(|o| {
            let end = o.clone();
            div()
                .absolute()
                .inset_0()
                .capture_key_down(cx.listener(move |_, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        end.update(cx, |o, cx| {
                            o.end(crate::onboarding::End::Skipped, window, cx);
                        });
                        cx.stop_propagation();
                    }
                }))
                .child(AnyView::from(o))
                .into_any_element()
        });
        // Esc closes it. A start tab has no Close key, as a repo tab has,
        // so it takes Esc itself, before a text field in it does.
        let settings = self.settings.clone().filter(|_| !covered).map(|d| {
            div()
                .absolute()
                .inset_0()
                .capture_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "escape" {
                        this.close_settings(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(AnyView::from(d))
                .into_any_element()
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(pal.bg)
            // Keys for tabs, and the mouse's back and forward buttons.
            .map(|el| crate::tabs::keys(el, cx))
            // Ctrl+C (⌘C) copies the text you selected, and Esc lets
            // go of it before it closes anything.
            .on_action(cx.listener(|_, _: &keys::CopyText, window, cx| copy(window, cx)))
            // The menu bar's Copy, out of a text field, which copies its
            // own: see `menu_bar`.
            .on_action(
                cx.listener(|_, _: &gpui_kit::component::input::Copy, window, cx| copy(window, cx)),
            )
            .map(|el| crate::menu_bar::actions(el, cx))
            .capture_action(cx.listener(|_, _: &keys::Close, window, cx| {
                if crate::text::select::dragged(window, cx) {
                    TextSelection::clear(window, cx);
                    // Panels drawn from a cache show it gone too.
                    window.refresh();
                    cx.stop_propagation();
                }
            }))
            // Esc closes What's new first, before the tab's own Esc.
            .when(showing, |el| {
                el.capture_action(cx.listener(|this, _: &keys::Close, _, cx| {
                    this.close_whats_new(cx);
                    cx.stop_propagation();
                }))
                // On a start tab, Esc goes to its text field first.
                .capture_action(cx.listener(
                    |this, _: &gpui_kit::component::input::Escape, _, cx| {
                        this.close_whats_new(cx);
                        cx.stop_propagation();
                    },
                ))
            })
            // Settings from a start tab, or the menu bar icon. A repo tab
            // takes it first when the focus is in it.
            .on_action(cx.listener(|this, _: &keys::OpenSettings, window, cx| {
                this.open_settings(Section::General, window, cx)
            }))
            // About kopling, from the Mac's menu.
            .on_action(
                cx.listener(|this, _: &crate::menu_bar::OpenAbout, window, cx| {
                    this.open_settings(Section::About, window, cx)
                }),
            )
            // `o`, from a tab: the picker over it.
            .on_action(
                cx.listener(|this, _: &OpenRepo, window, cx| {
                    this.show_picker(How::Here, window, cx)
                }),
            )
            .when(!self.stopped, |el| el.child(bar))
            // No tabs, but a Mac's window buttons still need their row.
            .when(self.stopped, |el| {
                el.children(crate::titlebar::empty(&self.tabs_ui.moving))
            })
            .child(div().flex_1().min_h_0().child(body))
            .on_action(
                cx.listener(|this, _: &crate::onboarding::RunSetup, window, cx| {
                    this.run_setup(window, cx)
                }),
            )
            // The tour: a demo opens with it on.
            .on_action(
                cx.listener(|this, e: &crate::tutorial::StartTour, window, cx| {
                    crate::tutorial::start(this, e.0, window, cx)
                }),
            )
            .children(
                self.offer
                    .clone()
                    .filter(|_| !showing && self.onboarding.is_none()),
            )
            .children(
                self.agent_card
                    .clone()
                    .filter(|_| !showing && self.onboarding.is_none()),
            )
            .map(|el| crate::control::actions(el, self.control.asking_stop, cx))
            .children(onboarding)
            .children(crate::github::dialog(pal, cx))
            .children(crate::control::note(&cx.entity(), &self.control, pal))
            .children(crate::control::stop_dialog(
                &cx.entity(),
                &self.control,
                pal,
            ))
            .map(|el| crate::logs::actions(el, self.logs.open, cx))
            .children(crate::logs::dialog(
                &cx.entity(),
                &self.logs,
                pal,
                window,
                cx,
            ))
            .children(settings)
            .children(whats_new)
    }
}

/// Copies the text you selected, or hands the action on when there is
/// none.
fn copy(window: &mut Window, cx: &mut App) {
    let text = TextSelection::selected_text(window, cx);
    if text.is_empty() {
        cx.propagate();
        return;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}
