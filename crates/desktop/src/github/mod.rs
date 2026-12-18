//! GitHub, as seen from home: who is logged in, the login dialog, your
//! pull requests and repos next to the repo picker, and cloning a repo
//! that has no copy here.
//!
//! - [`data`]: the server's answers (no GPUI).
//! - [`logic`]: the filter, the review marks, the host to log in to, pull
//!   request ranges (no GPUI).
//! - [`connect`]: **Connect to GitHub**, the login dialog.
//! - [`clone`]: **Clone repo**, for a repo with no copy here.
//! - [`lists`]: your pull requests and repos, with a filter.
//! - [`open`]: where a picked pull request goes to open on the canvas.
//!
//! One [`Hub`] per window holds what the parts share: the build has
//! GitHub, who is logged in, and the dialog that shows. Its dialogs are
//! the window's, not a tab's, so they show on the first page too. Get it
//! with [`hub`]. Builds without GitHub show none of this.

pub mod clone;
pub mod connect;
pub mod data;
pub mod lists;
pub mod logic;
pub mod look;
pub mod open;
pub mod open_pulls;
pub mod review;

use std::rc::Rc;

use gpui_kit::*;

use crate::api;
use crate::graph::DiffRange;
use crate::hosts::HostKind;
use crate::server::Server;
use crate::theme::Palette;
use clone::CloneDialog;
use connect::ConnectDialog;
use data::Status;
use lists::Lists;

/// Opens a repo in the window: its path, and the range to show, like a
/// pull request's. `None` shows what a repo shows when it opens.
pub type OnOpen = Rc<dyn Fn(String, Option<DiffRange>, &mut Window, &mut App)>;

/// Opens repos together in a new tab, each on its range: one pull
/// request, or several from different repos on one canvas.
pub type OnNewTab = Rc<dyn Fn(Vec<(String, DiffRange)>, &mut Window, &mut App)>;

/// Gets the folder a clone made.
pub type OnCloned = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// The dialog that shows over the window.
pub enum Shown {
    Connect(Entity<ConnectDialog>),
    Clone(Entity<CloneDialog>),
}

/// GitHub for the window: whether the build has it, who is logged in,
/// the dialog that shows, and the lists.
pub struct Hub {
    pub server: Server,
    /// `None` until `/api/features` answers; false in a build without
    /// GitHub.
    pub enabled: Option<bool>,
    /// `None` until `/api/github` answers.
    pub status: Option<Status>,
    pub dialog: Option<Shown>,
    /// What had the focus before the dialog: it gets it back.
    back: Option<FocusHandle>,
    /// Your pull requests and repos, made once GitHub is known to be in
    /// the build. One for the window: the first page or the picker shows
    /// it.
    pub lists: Option<Entity<Lists>>,
    on_open: OnOpen,
    on_new_tab: OnNewTab,
}

struct Global_(Entity<Hub>);

impl Global for Global_ {}

/// The window's GitHub, once the server is found.
pub fn hub(cx: &App) -> Option<Entity<Hub>> {
    cx.try_global::<Global_>().map(|g| g.0.clone())
}

/// Starts GitHub for the window, once the server is found: asks whether
/// the build has it and who is logged in. `on_open` opens what the lists
/// pick, and `on_new_tab` the ones picked together. The first time, with nobody logged in, it asks to connect.
pub fn start(
    server: Server,
    on_open: OnOpen,
    on_new_tab: OnNewTab,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Hub> {
    let hub = cx.new(|_| Hub {
        server: server.clone(),
        enabled: None,
        status: None,
        dialog: None,
        back: None,
        lists: None,
        on_open,
        on_new_tab,
    });
    cx.set_global(Global_(hub.clone()));
    let started = hub.clone();
    let work = cx.background_spawn(async move {
        let on = api::settings::features(&server)
            .map(|f| f.iter().any(|f| f == "github"))
            .unwrap_or(false);
        let status = on.then(|| api::github::status(&server).ok()).flatten();
        (on, status)
    });
    window
        .spawn(cx, async move |cx| {
            let (on, status) = work.await;
            let _ = cx.update(|window, cx| {
                hub.update(cx, |h, cx| {
                    h.enabled = Some(on);
                    if on {
                        let weak = cx.entity().downgrade();
                        let server = h.server.clone();
                        h.lists = Some(cx.new(|cx| Lists::new(server, weak, window, cx)));
                    }
                    h.set_status(status, cx);
                    // Ask once, unless logged in already.
                    if h.status
                        .as_ref()
                        .is_some_and(|s| !s.asked && s.accounts.is_empty())
                    {
                        h.show_connect(true, None, window, cx);
                    }
                });
            });
        })
        .detach();
    started
}

impl Hub {
    fn set_status(&mut self, status: Option<Status>, cx: &mut Context<Self>) {
        if status.is_some() && self.status != status {
            self.status = status;
            cx.notify();
        }
    }

    /// Asks who is logged in again, and tells the views that show it.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Task<Option<Status>> {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::github::status(&server).ok() });
        cx.spawn(async move |this, cx| {
            let status = work.await;
            let _ = this.update(cx, |h, cx| h.set_status(status.clone(), cx));
            status
        })
    }

    /// Whether `gh` is logged in somewhere.
    pub fn connected(&self) -> bool {
        self.status.as_ref().is_some_and(|s| !s.accounts.is_empty())
    }

    /// The login name on `host`, to say "you" in review marks.
    pub fn viewer_on(&self, host: &str) -> Option<String> {
        let status = self.status.as_ref()?;
        Some(status.account_on(host)?.login.clone())
    }

    /// Shows GitHub's login dialog. `first` is the prompt on the first
    /// run. `suggested` is the open repo's host, filled in for an
    /// Enterprise server.
    pub fn show_connect(
        &mut self,
        first: bool,
        suggested: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let status = self.status.clone().unwrap_or_default();
        self.show_login(HostKind::GitHub, first, status, suggested, window, cx);
    }

    /// Shows the login dialog for `kind`, with who is logged in there.
    pub fn show_login(
        &mut self,
        kind: HostKind,
        first: bool,
        status: Status,
        suggested: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = self.server.clone();
        let hub = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            ConnectDialog::new(
                server,
                kind,
                hub,
                first,
                status,
                suggested.as_deref(),
                window,
                cx,
            )
        });
        self.show(Shown::Connect(dialog), window, cx);
    }

    /// Asks where to clone `repo` from `host`, on code host `kind`, clones
    /// it, and gives `then` its folder.
    pub fn show_clone(
        &mut self,
        kind: crate::hosts::HostKind,
        host: String,
        repo: String,
        then: OnCloned,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = self.server.clone();
        let hub = cx.entity().downgrade();
        let dialog = cx.new(|cx| CloneDialog::new(server, hub, kind, host, repo, then, window, cx));
        self.show(Shown::Clone(dialog), window, cx);
    }

    fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            self.back = window.focused(cx);
        }
        self.drop_dialog(cx);
        match &shown {
            Shown::Connect(d) => d.update(cx, |d, cx| d.focus(window, cx)),
            Shown::Clone(d) => d.update(cx, |d, cx| d.focus(window, cx)),
        }
        self.dialog = Some(shown);
        cx.notify();
    }

    /// Closes the dialog, and gives the focus back to what had it.
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            return;
        }
        self.drop_dialog(cx);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    /// Lets the dialog go: a login still running stops, and the first
    /// prompt doesn't come back.
    fn drop_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(Shown::Connect(d)) = self.dialog.take() else {
            return;
        };
        let d = d.read(cx);
        let (waiting, first, kind) = (d.waiting(), d.first, d.kind);
        let server = self.server.clone();
        if waiting {
            let server = server.clone();
            cx.background_spawn(async move { connect::cancel_login(kind, &server) })
                .detach();
        }
        if first {
            if let Some(s) = &mut self.status {
                s.asked = true;
            }
            cx.background_spawn(async move { api::github::mark_asked(&server) })
                .detach();
        }
    }
}

/// Opens a repo in the window, on `range` if given. Closes the picker
/// over a tab that picked it.
pub fn open_in_window(path: String, range: Option<DiffRange>, window: &mut Window, cx: &mut App) {
    let Some(on_open) = hub(cx).map(|h| h.read(cx).on_open.clone()) else {
        return;
    };
    window.defer(cx, move |window, cx| on_open(path, range, window, cx));
}

/// Opens `repos` together in a new tab, each on its range, even when a
/// tab shows them already.
pub fn open_in_new_tab(repos: Vec<(String, DiffRange)>, window: &mut Window, cx: &mut App) {
    let Some(on_new_tab) = hub(cx).map(|h| h.read(cx).on_new_tab.clone()) else {
        return;
    };
    window.defer(cx, move |window, cx| on_new_tab(repos, window, cx));
}

/// Opens the login dialog: **Connect to GitHub…** in Settings and on the
/// home page.
pub fn connect(window: &mut Window, cx: &mut App) {
    if let Some(hub) = hub(cx) {
        hub.update(cx, |h, cx| h.show_connect(false, None, window, cx));
    }
}

/// Opens the login dialog for GitLab: **Connect to GitLab…** in
/// Settings.
pub fn connect_gitlab(window: &mut Window, cx: &mut App) {
    let status = crate::gitlab::hub(cx)
        .and_then(|h| h.read(cx).status.clone())
        .unwrap_or_default();
    if let Some(hub) = hub(cx) {
        let status = connect::gitlab_status(status);
        hub.update(cx, |h, cx| {
            h.show_login(HostKind::GitLab, false, status, None, window, cx)
        });
    }
}

/// The dialog over the window, if one shows: one line in the window's
/// render, after the body.
pub fn dialog(pal: Palette, cx: &App) -> Option<AnyElement> {
    let hub = hub(cx)?;
    let (title, width, view): (&str, f32, AnyView) = match &hub.read(cx).dialog {
        None => return None,
        Some(Shown::Connect(d)) => (
            match d.read(cx).kind {
                HostKind::GitHub => "Connect to GitHub",
                HostKind::GitLab => "Connect to GitLab",
            },
            480.0,
            d.clone().into(),
        ),
        Some(Shown::Clone(d)) => ("Clone repo", 520.0, d.clone().into()),
    };
    let close = Box::new(move |window: &mut Window, cx: &mut App| {
        hub.update(cx, |h, cx| h.close_dialog(window, cx));
    });
    Some(crate::widgets::dialog(title, width, pal, close, view).into_any_element())
}

/// The GitHub lists next to `picker`, the repo picker's card on the
/// first page: GitHub on the left, this computer on the right. `picker`
/// alone in a build without GitHub, or before it is known. `narrow`
/// puts one over the other.
pub fn on_page(picker: AnyElement, narrow: bool, cx: &App) -> AnyElement {
    let Some(lists) = lists(cx) else {
        return picker;
    };
    if narrow {
        return div()
            .flex()
            .flex_col()
            .gap_4()
            .child(lists)
            .child(picker)
            .into_any_element();
    }
    div()
        .flex()
        .items_start()
        .gap_4()
        .child(div().w(relative(0.58)).flex_none().child(lists))
        .child(div().flex_1().min_w_0().child(picker))
        .into_any_element()
}

/// The **Open a repo** dialog's width and body: the lists next to the
/// picker. 640 wide with the picker alone.
pub fn in_dialog(picker: AnyElement, pal: Palette, cx: &App) -> (f32, AnyElement) {
    let Some(lists) = lists(cx) else {
        return (640.0, picker);
    };
    let body = div()
        .flex()
        .gap_4()
        .px_4()
        .pt_2()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .id("github-column")
                .w(relative(0.58))
                .flex_none()
                .overflow_y_scroll()
                .pb_2()
                .child(lists),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .rounded(px(10.0))
                .border_1()
                .border_color(pal.border)
                .overflow_hidden()
                .child(picker),
        );
    (1160.0, body.into_any_element())
}

fn lists(cx: &App) -> Option<Entity<Lists>> {
    hub(cx).and_then(|h| h.read(cx).lists.clone())
}

/// The repo picker opened over a tab: the lists ask GitHub again when
/// they are old.
pub fn picker_opened(cx: &mut App) {
    if let Some(lists) = lists(cx) {
        lists.update(cx, |l, cx| l.load_if_old(cx));
    }
}

/// Whether a GitHub dialog shows. The window's Esc closes it first.
pub fn showing(cx: &App) -> bool {
    hub(cx).is_some_and(|h| h.read(cx).dialog.is_some())
}
