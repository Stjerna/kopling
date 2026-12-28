//! **Connect to GitHub** or **Connect to GitLab**: logs in to GitHub.com
//! or a GitHub Enterprise server through `gh`, or to GitLab.com or your
//! own GitLab server through `glab`, with a code entered on the website.
//!
//! Pick where, then **Connect**: the server starts `gh auth login` (or
//! `glab auth login`) and gives a code. Copy it, enter it on the website, and the dialog asks
//! the server every 1.5 s until `gh` is done. Closing it stops a login
//! that still waits. Enter connects, Esc closes.

use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data::{Account, LoginCode, LoginState, Status};
use super::logic;
use super::{Hub, look};
use crate::api;
use crate::hosts::HostKind;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::spot;

/// How often to ask whether the user finished on the website.
const POLL: Duration = Duration::from_millis(1500);

/// Where the login is.
enum Step {
    Pick,
    Starting,
    Code {
        login: LoginCode,
        copied: bool,
    },
    Done {
        account: Option<Account>,
        host: String,
    },
    Error(String),
}

pub struct ConnectDialog {
    server: Server,
    /// Which host to log in to.
    pub kind: HostKind,
    hub: WeakEntity<Hub>,
    /// The prompt on the first run, rather than from Settings.
    pub first: bool,
    status: Status,
    enterprise: bool,
    /// The Enterprise host.
    host: Entity<InputState>,
    step: Step,
    focus: FocusHandle,
    /// Asks how the login goes, while it waits.
    poll: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ConnectDialog {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        server: Server,
        kind: HostKind,
        hub: WeakEntity<Hub>,
        first: bool,
        status: Status,
        suggested: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let connected: Vec<&str> = status.accounts.iter().map(|a| a.host.as_str()).collect();
        let guess = logic::enterprise_guess(dotcom(kind), suggested, &connected);
        let host = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(match kind {
                HostKind::GitHub => "github.example.com",
                HostKind::GitLab => "gitlab.example.com",
            });
            if let Some(g) = &guess {
                s.set_value(g.clone(), window, cx);
            }
            s
        });
        let subscriptions = vec![cx.subscribe_in(
            &host,
            window,
            |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.start(window, cx),
                _ => {}
            },
        )];
        ConnectDialog {
            server,
            kind,
            hub,
            first,
            status,
            enterprise: guess.is_some(),
            host,
            step: Step::Pick,
            focus: cx.focus_handle(),
            poll: None,
            _subscriptions: subscriptions,
        }
    }

    /// Takes the focus: the host field when it shows, else the dialog.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.enterprise && matches!(self.step, Step::Pick) {
            self.host.update(cx, |h, cx| h.focus(window, cx));
        } else {
            window.focus(&self.focus, cx);
        }
    }

    /// A login runs and waits for the website.
    pub fn waiting(&self) -> bool {
        matches!(self.step, Step::Code { .. })
    }

    /// The host to log in to; empty when none was typed.
    fn target(&self, cx: &App) -> String {
        logic::login_host(
            dotcom(self.kind),
            self.enterprise,
            &self.host.read(cx).value(),
        )
    }

    /// Closes the dialog, once this view is done with its update: the
    /// hub reads it as it lets it go.
    fn close(&self, window: &mut Window, cx: &mut App) {
        let hub = self.hub.clone();
        window.defer(cx, move |window, cx| {
            let _ = hub.update(cx, |h, cx| h.close_dialog(window, cx));
        });
    }

    fn pick_where(&mut self, enterprise: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.enterprise = enterprise;
        self.focus(window, cx);
        cx.notify();
    }

    /// **Connect**: asks the server for a code.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.target(cx);
        if target.is_empty() || !matches!(self.step, Step::Pick) {
            return;
        }
        self.step = Step::Starting;
        window.focus(&self.focus, cx);
        cx.notify();
        let (server, kind) = (self.server.clone(), self.kind);
        let work = cx.background_spawn(async move { start_login(kind, &server, &target) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(login) => {
                        this.step = Step::Code {
                            login,
                            copied: false,
                        };
                        this.poll = Some(this.wait_for_login(cx));
                    }
                    Err(e) => this.step = Step::Error(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks until the user is done on the website.
    fn wait_for_login(&self, cx: &mut Context<Self>) -> Task<()> {
        let (server, kind) = (self.server.clone(), self.kind);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let server = server.clone();
                let now = cx
                    .background_spawn(async move { login_state(kind, &server) })
                    .await;
                let next = match now {
                    Ok(LoginState::Waiting) => continue,
                    Ok(LoginState::Failed { message }) => Step::Error(message),
                    Err(e) => Step::Error(format!("{e:#}")),
                    Ok(LoginState::Done) => {
                        let Ok(Some(refresh)) = this.update(cx, |this, cx| match kind {
                            HostKind::GitHub => this
                                .hub
                                .upgrade()
                                .map(|hub| hub.update(cx, |h, cx| h.refresh(cx))),
                            HostKind::GitLab => crate::gitlab::hub(cx).map(|hub| {
                                let task = hub.update(cx, |h, cx| h.refresh(cx));
                                cx.spawn(async move |_, _| task.await.map(gitlab_status))
                            }),
                        }) else {
                            return;
                        };
                        let fresh = refresh.await;
                        let host = this
                            .update(cx, |this, _| match &this.step {
                                Step::Code { login, .. } => login.host.clone(),
                                _ => String::new(),
                            })
                            .unwrap_or_default();
                        let account = fresh.and_then(|s| s.account_on(&host).cloned());
                        Step::Done { account, host }
                    }
                };
                let _ = this.update(cx, |this, cx| {
                    this.step = next;
                    cx.notify();
                });
                return;
            }
        })
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Step::Code { login, copied } = &mut self.step {
            cx.write_to_clipboard(ClipboardItem::new_string(login.code.clone()));
            *copied = true;
            cx.notify();
        }
    }

    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Pick;
        self.focus(window, cx);
        cx.notify();
    }

    /// Enter: what the dialog's main button does.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step {
            Step::Pick => self.start(window, cx),
            Step::Done { .. } => self.close(window, cx),
            Step::Error(_) => self.try_again(window, cx),
            _ => {}
        }
    }

    fn not_installed(&self, pal: Palette, cx: &mut Context<Self>) -> Div {
        let (text, link, url) = match self.kind {
            HostKind::GitHub => (
                "Pull requests and reviews use the GitHub CLI, `gh`. It is not installed.",
                "Get the GitHub CLI ↗",
                "https://cli.github.com",
            ),
            HostKind::GitLab => (
                "Merge requests and reviews use GitLab's CLI, `glab`. It is not installed.",
                "Get GitLab's CLI ↗",
                "https://gitlab.com/gitlab-org/cli#installation",
            ),
        };
        look::form()
            .child(div().child(look::rich(text, pal, cx)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        spot(
                            div()
                                .id("get-gh")
                                .text_color(pal.accent)
                                .cursor_pointer()
                                .hover(|el| el.underline())
                                .child(link),
                            "get-gh",
                        )
                        .on_click(move |_, _, cx| cx.open_url(url)),
                    )
                    .child(look::hint(
                        "Then open Settings, and connect under Accounts.",
                        pal,
                    )),
            )
            .child(
                look::actions().child(
                    look::button("github-ok", "OK", true, true, pal)
                        .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                ),
            )
    }

    fn pick(&self, pal: Palette, cx: &mut Context<Self>) -> Div {
        let mono = cx.theme().mono_font_family.clone();
        let target = self.target(cx);
        let again = self.status.account_on(&target).is_some();
        let lead = if self.first {
            "Log in to see pull requests, and to approve or comment on them. "
        } else {
            ""
        };
        let (uses, dotcom_label, own_label) = match self.kind {
            HostKind::GitHub => (
                "This uses the GitHub CLI, `gh`. Without it, nothing is sent to GitHub.",
                "GitHub.com",
                "GitHub Enterprise",
            ),
            HostKind::GitLab => (
                "This uses GitLab's CLI, `glab`. Without it, nothing is sent to GitLab.",
                "GitLab.com",
                "Your own server",
            ),
        };
        let radio = |name: &'static str, label: &'static str, on: bool, enterprise: bool| {
            spot(
                div()
                    .id(name)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(14.0))
                            .rounded_full()
                            .border_1()
                            .border_color(if on { pal.accent } else { pal.muted })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(on, |el| {
                                el.child(div().size(px(8.0)).rounded_full().bg(pal.accent))
                            }),
                    )
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_where(enterprise, window, cx)
                    })),
                name,
            )
        };
        look::form()
            .child(div().child(look::rich(&format!("{lead}{uses}"), pal, cx)))
            .children((!self.status.accounts.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .children(self.status.accounts.iter().map(|a| {
                        div()
                            .flex()
                            .gap_1()
                            .child(look::tick(pal))
                            .child(format!("{} on", a.login))
                            .child(div().font_family(mono.clone()).child(a.host.clone()))
                    }))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(look::label("Where"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x_4()
                            .gap_y(px(6.0))
                            .child(radio(
                                "github-dotcom",
                                dotcom_label,
                                !self.enterprise,
                                false,
                            ))
                            .child(radio("github-enterprise", own_label, self.enterprise, true)),
                    )
                    .when(self.enterprise, |el| {
                        el.child(
                            look::field(pal)
                                .font_family(mono.clone())
                                .child(Input::new(&self.host).appearance(false)),
                        )
                        .when(self.kind == HostKind::GitLab, |el| {
                            el.child(look::hint("Needs GitLab 17.9 or newer.", pal))
                        })
                    }),
            )
            .child(
                look::actions()
                    .child(
                        look::button(
                            "github-cancel",
                            if self.first { "Not now" } else { "Cancel" },
                            false,
                            true,
                            pal,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    )
                    .child(
                        look::button(
                            "github-connect",
                            if again { "Log in again" } else { "Connect" },
                            true,
                            !target.is_empty(),
                            pal,
                        )
                        .when(!target.is_empty(), |el| {
                            el.on_click(cx.listener(|this, _, window, cx| this.start(window, cx)))
                        }),
                    ),
            )
            .when(self.first, |el| {
                el.child(look::hint("You can connect later from the menu.", pal))
            })
    }

    fn code(&self, login: &LoginCode, copied: bool, pal: Palette, cx: &mut Context<Self>) -> Div {
        let mono = cx.theme().mono_font_family.clone();
        let url = login.url.clone();
        let step = |n: &'static str, body: Div| {
            div()
                .flex()
                .gap_2()
                .child(div().flex_none().w(px(14.0)).child(n))
                .child(body.flex_1().min_w_0())
        };
        look::form()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(step(
                        "1.",
                        div().child("Copy this code:").child(
                            div()
                                .mt(px(6.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(spot(
                                    div()
                                        .px(px(12.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(pal.border)
                                        .bg(pal.surface_2)
                                        .font_family(mono)
                                        .text_size(px(24.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(login.code.clone()),
                                    "github-code",
                                ))
                                .child(
                                    look::small_button(
                                        "github-copy",
                                        crate::widgets::steady(
                                            if copied { "Copied" } else { "Copy" },
                                            &["Copied", "Copy"],
                                        ),
                                        pal,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                                ),
                        ),
                    ))
                    .child(step(
                        "2.",
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(format!("Enter it on {}:", login.host))
                            .child(
                                look::button(
                                    "github-open",
                                    format!("Open {} ↗", login.host),
                                    true,
                                    true,
                                    pal,
                                )
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                            ),
                    )),
            )
            .child(look::hint(
                format!("Waiting for you to finish on {}…", login.host),
                pal,
            ))
            .child(
                look::actions().child(
                    look::button("github-cancel", "Cancel", false, true, pal)
                        .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                ),
            )
    }
}

/// Where the host is when it isn't your own server.
fn dotcom(kind: HostKind) -> &'static str {
    match kind {
        HostKind::GitHub => logic::DEFAULT_HOST,
        HostKind::GitLab => "gitlab.com",
    }
}

fn start_login(kind: HostKind, server: &Server, host: &str) -> anyhow::Result<LoginCode> {
    match kind {
        HostKind::GitHub => api::github::start_login(server, host),
        HostKind::GitLab => api::gitlab::start_login(server, host),
    }
}

fn login_state(kind: HostKind, server: &Server) -> anyhow::Result<LoginState> {
    match kind {
        HostKind::GitHub => api::github::login_state(server),
        HostKind::GitLab => api::gitlab::login_state(server),
    }
}

/// Stops a login that still waits for the website.
pub fn cancel_login(kind: HostKind, server: &Server) -> anyhow::Result<()> {
    match kind {
        HostKind::GitHub => api::github::cancel_login(server),
        HostKind::GitLab => api::gitlab::cancel_login(server),
    }
}

/// GitLab's logins, as the dialog shows them.
pub fn gitlab_status(s: crate::gitlab::Status) -> Status {
    Status {
        installed: s.installed,
        accounts: s
            .accounts
            .into_iter()
            .map(|a| Account {
                host: a.host,
                login: a.login,
            })
            .collect(),
        asked: true,
    }
}

impl Render for ConnectDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let body = if !self.status.installed {
            self.not_installed(pal, cx)
        } else {
            match &self.step {
                Step::Pick => self.pick(pal, cx),
                Step::Starting => look::form().child(look::hint(
                    format!("Asking {} for a code…", self.target(cx)),
                    pal,
                )),
                Step::Code { login, copied } => {
                    let (login, copied) = (login.clone(), *copied);
                    self.code(&login, copied, pal, cx)
                }
                Step::Done { account, host } => {
                    look::form()
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(look::tick(pal))
                                .child(look::rich(
                                    &match account {
                                        Some(a) => {
                                            format!("Connected to `{host}` as {}.", a.login)
                                        }
                                        None => format!("Connected to `{host}`."),
                                    },
                                    pal,
                                    cx,
                                )),
                        )
                        .child(look::actions().child(
                            look::button("github-done", "Done", true, true, pal).on_click(
                                cx.listener(|this, _, window, cx| this.close(window, cx)),
                            ),
                        ))
                }
                Step::Error(message) => {
                    look::form().child(look::error(message.clone(), pal)).child(
                        look::actions()
                            .child(
                                look::button("github-close", "Close", false, true, pal).on_click(
                                    cx.listener(|this, _, window, cx| this.close(window, cx)),
                                ),
                            )
                            .child(
                                look::button("github-again", "Try again", true, true, pal)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.try_again(window, cx)
                                    })),
                            ),
                    )
                }
            }
        };
        div()
            .track_focus(&self.focus)
            .key_context(crate::keys::DIALOG)
            .text_size(px(14.0))
            // Esc closes; Enter does what the main button does. Before a
            // text field sees them.
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => this.close(window, cx),
                    "enter" if !this.host.focus_handle(cx).is_focused(window) => {
                        this.enter(window, cx)
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(body)
    }
}
