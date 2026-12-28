//! Start, restart and stop kopling's background server from the app.
//!
//! - **Start server**: on "Canvas stopped", and on the first page when
//!   no server could be found.
//! - **Restart Server** and **Stop Server…**: in Settings › About, under
//!   the port the server listens on. Stop asks first: other windows and
//!   agents use the same server.
//! - **Open Logs**: in Settings › About too. Shows the app's and the server's
//!   logs in a dialog: see `logs`.
//! - **Check for Updates…**: in the Mac's kopling menu. Runs `kopling
//!   update`; the new version starts when you open kopling again.
//!
//! Each runs off the main thread, as `kopling`, `kopling restart`,
//! `kopling stop` and `kopling update` would in a terminal. A note at
//! the bottom says what runs, what it found, or what went wrong.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::Kopling;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::{self, spot};

actions!(
    kopling,
    [
        StartServer,
        RestartServer,
        StopServer,
        OpenLogs,
        UpdateKopling
    ]
);

/// What runs now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Starting,
    Restarting,
    Stopping,
    Updating,
}

impl Job {
    /// What the note says while it runs.
    pub fn doing(self) -> &'static str {
        match self {
            Job::Starting => "Starting kopling's server…",
            Job::Restarting => "Restarting kopling's server…",
            Job::Stopping => "Stopping kopling's server…",
            Job::Updating => "Checking for a new kopling…",
        }
    }

    /// What the note says when it fails, before the reason.
    fn failed(self) -> &'static str {
        match self {
            Job::Starting => "Couldn't start the server",
            Job::Restarting => "Couldn't restart the server",
            Job::Stopping => "Couldn't stop the server",
            Job::Updating => "Couldn't update kopling",
        }
    }
}

/// The app's part: what runs, whether Stop asks, the last error, and
/// what the last job had to say.
#[derive(Default)]
pub struct State {
    pub job: Option<Job>,
    pub asking_stop: bool,
    pub error: Option<String>,
    pub said: Option<String>,
}

/// How a job ended.
struct Done {
    /// The server that runs now, if any.
    server: Option<Server>,
    error: Option<String>,
    /// What it had to say, when it went well.
    said: Option<String>,
}

/// What the app says after `kopling update` said `out`. The new version
/// starts next time: the app says so, as the terminal doesn't.
fn updated(out: &str) -> String {
    if out.starts_with("Updated") {
        format!("{out} Quit kopling and open it again to use it.")
    } else {
        out.to_string()
    }
}

/// Runs `job`, and blocks. Off the main thread.
fn work(job: Job) -> Done {
    if job == Job::Updating {
        let (said, error) = match Server::update() {
            Ok(out) => (Some(updated(&out)), None),
            Err(e) => (None, Some(format!("{}: {e:#}", job.failed()))),
        };
        return Done {
            server: None,
            error,
            said,
        };
    }
    let ended = match job {
        Job::Starting => Server::connect().map(Some),
        Job::Restarting => Server::restart().and_then(|()| Server::connect()).map(Some),
        Job::Stopping => Server::stop().map(|()| None),
        Job::Updating => unreachable!("handled above"),
    };
    match ended {
        Ok(server) => Done {
            server,
            error: None,
            said: None,
        },
        // Whatever runs now, if anything: a failed stop may leave it on.
        Err(e) => Done {
            server: Server::find(),
            error: Some(format!("{}: {e:#}", job.failed())),
            said: None,
        },
    }
}

impl Kopling {
    /// Starts `job`, unless one runs.
    pub fn run_job(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.control.job.is_some() {
            return;
        }
        self.control = State {
            job: Some(job),
            ..State::default()
        };
        cx.notify();
        let task = cx.background_spawn(async move { work(job) });
        cx.spawn_in(window, async move |this, cx| {
            let done = task.await;
            let _ = this.update_in(cx, |this, window, cx| this.job_done(job, done, window, cx));
        })
        .detach();
    }

    fn job_done(&mut self, job: Job, done: Done, window: &mut Window, cx: &mut Context<Self>) {
        self.control.job = None;
        self.control.error = done.error;
        self.control.said = done.said;
        // An update leaves the server as it is.
        if job == Job::Updating {
            cx.notify();
            return;
        }
        match done.server {
            Some(server) => {
                // A restart leaves "Canvas stopped" off: its tabs load
                // again here, as they would after a stop.
                let reload = job == Job::Restarting && !self.stopped && self.server().is_some();
                self.use_server(server, window, cx);
                if reload {
                    for tab in self.tabs.iter().filter_map(|p| p.repo()) {
                        tab.update(cx, |t, cx| t.reload(cx));
                    }
                }
            }
            None if self.server().is_some() => self.server_stopped(cx),
            None => {}
        }
        cx.notify();
    }

    /// While a restart or start runs, the old server going away isn't
    /// news: the job says how it ends.
    pub fn quiet_while_busy(&self) -> bool {
        matches!(self.control.job, Some(Job::Starting | Job::Restarting))
    }

    fn ask_stop(&mut self, cx: &mut Context<Self>) {
        if self.control.job.is_none() {
            self.control.asking_stop = true;
            cx.notify();
        }
    }

    fn cancel_stop(&mut self, cx: &mut Context<Self>) {
        self.control.asking_stop = false;
        cx.notify();
    }

    fn close_error(&mut self, cx: &mut Context<Self>) {
        self.control.error = None;
        self.control.said = None;
        cx.notify();
    }
}

/// The actions, on the window's root. `asking`: Stop asks now.
pub fn actions(el: Div, asking: bool, cx: &mut Context<Kopling>) -> Div {
    el.on_action(
        cx.listener(|this, _: &StartServer, window, cx| this.run_job(Job::Starting, window, cx)),
    )
    .on_action(
        cx.listener(|this, _: &RestartServer, window, cx| {
            this.run_job(Job::Restarting, window, cx)
        }),
    )
    .on_action(cx.listener(|this, _: &StopServer, _, cx| this.ask_stop(cx)))
    .on_action(cx.listener(|this, _: &OpenLogs, _, cx| this.open_logs(cx)))
    .on_action(
        cx.listener(|this, _: &UpdateKopling, window, cx| this.run_job(Job::Updating, window, cx)),
    )
    // Esc says no to Stop before anything else.
    .when(asking, |el| {
        el.capture_action(cx.listener(|this, _: &crate::keys::Close, _, cx| {
            this.cancel_stop(cx);
            cx.stop_propagation();
        }))
    })
}

/// A button. `primary` in the accent, `danger` in red. Grayed out and
/// still when not `on`.
pub fn button(
    name: &'static str,
    label: impl IntoElement,
    look: Look,
    on: bool,
    pal: Palette,
) -> Stateful<Div> {
    let (bg, border, text) = match look {
        Look::Plain => (pal.surface_2, pal.border, pal.text),
        Look::Primary => (pal.accent, pal.accent, gpui_kit::white()),
        Look::Danger => (pal.removed, pal.removed, gpui_kit::white()),
    };
    spot(
        div()
            .id(name)
            .flex_none()
            .px(px(14.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(text)
            .text_size(px(14.0))
            .when(!on, |el| el.opacity(0.5))
            .when(on, |el| {
                el.cursor_pointer().hover(|el| match look {
                    Look::Plain => el.border_color(pal.accent),
                    _ => el.opacity(0.9),
                })
            })
            .child(label),
        name,
    )
}

#[derive(Clone, Copy)]
pub enum Look {
    Plain,
    Primary,
    Danger,
}

/// **Start server**, or what runs instead (`job`). For "Canvas
/// stopped" and the first page.
pub fn start_button(app: &Entity<Kopling>, job: Option<Job>, pal: Palette) -> Stateful<Div> {
    let label = match job {
        Some(Job::Starting | Job::Restarting) => "Starting…",
        _ => "Start server",
    };
    let label = widgets::steady(label, &["Start server"]);
    let app = app.clone();
    button("start-server", label, Look::Primary, job.is_none(), pal).when(job.is_none(), |el| {
        el.on_click(move |_, window, cx| {
            app.update(cx, |a, cx| a.run_job(Job::Starting, window, cx))
        })
    })
}

/// "Stop the server?", while it asks.
pub fn stop_dialog(app: &Entity<Kopling>, control: &State, pal: Palette) -> Option<AnyElement> {
    if !control.asking_stop {
        return None;
    }
    let close = {
        let app = app.clone();
        Box::new(move |_: &mut Window, cx: &mut App| app.update(cx, |a, cx| a.cancel_stop(cx)))
    };
    let stop = app.clone();
    let cancel = app.clone();
    let body = div()
        .px_4()
        .pt_2()
        .flex()
        .flex_col()
        .gap_3()
        .child("The tabs here wait for it, and agents can't reach kopling until it starts again.")
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("cancel-stop", "Cancel", Look::Plain, true, pal)
                        .on_click(move |_, _, cx| cancel.update(cx, |a, cx| a.cancel_stop(cx))),
                )
                .child(
                    button("confirm-stop", "Stop server", Look::Danger, true, pal).on_click(
                        move |_, window, cx| {
                            stop.update(cx, |a, cx| a.run_job(Job::Stopping, window, cx))
                        },
                    ),
                ),
        );
    Some(widgets::dialog("Stop the server?", 440.0, pal, close, body).into_any_element())
}

/// The note at the bottom: what runs, what it found, or what went wrong.
pub fn note(app: &Entity<Kopling>, control: &State, pal: Palette) -> Option<AnyElement> {
    let (text, dot) = match (&control.job, &control.error, &control.said) {
        (Some(job), _, _) => (job.doing().to_string(), pal.accent),
        (None, Some(e), _) => (e.clone(), pal.removed),
        (None, None, Some(said)) => (said.clone(), pal.added),
        (None, None, None) => return None,
    };
    let close = {
        let app = app.clone();
        Box::new(move |_: &mut Window, cx: &mut App| app.update(cx, |a, cx| a.close_error(cx)))
    };
    Some(
        div()
            .absolute()
            .bottom_4()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(widgets::toast("close-server-note", dot, pal, close, text))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::updated;

    #[test]
    fn says_to_open_kopling_again_after_an_update() {
        assert_eq!(
            updated("Updated kopling from v0.35.0 to v0.36.0."),
            "Updated kopling from v0.35.0 to v0.36.0. Quit kopling and open it again to use it."
        );
        assert_eq!(
            updated("kopling v0.35.0 is up to date."),
            "kopling v0.35.0 is up to date."
        );
    }
}
