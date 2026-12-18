//! Settings › Agents › Default for comments: the agent and terminal a
//! canvas's comments and summary go to before you choose. A new session
//! of it opens with the first comment. You can still pick another in
//! the canvas.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::Value;

use super::Changed;
use super::look;
use crate::agents::data::{Host, Kind};
use crate::api;
use crate::server::Server;
use crate::theme::Palette;
use crate::widgets::spot;

const AGENT: &str = "default_agent.agent";
const TERMINAL: &str = "default_agent.terminal";

/// The terminals, in the order they show.
const HOSTS: [Host; 5] = [
    Host::Rex,
    Host::Herdr,
    Host::Tmux,
    Host::Wezterm,
    Host::Kitty,
];

pub struct DefaultPanel {
    server: Server,
    agent: Option<Kind>,
    terminal: Option<Host>,
    /// Why the last save failed.
    error: Option<String>,
}

impl DefaultPanel {
    pub fn new(server: Server, cx: &mut Context<Self>) -> Self {
        let mut panel = DefaultPanel {
            server,
            agent: None,
            terminal: None,
            error: None,
        };
        panel.load(cx);
        panel
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::settings::get(&server) });
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let Ok(status) = work.await else { return };
            let word = |key: &str| {
                status
                    .settings
                    .iter()
                    .find(|s| s.key == key)
                    .and_then(|s| s.value.clone())
            };
            let agent = word(AGENT).and_then(|v| serde_json::from_value(v).ok());
            let terminal = word(TERMINAL).and_then(|v| serde_json::from_value(v).ok());
            let _ = this.update(cx, |this, cx| {
                this.agent = agent;
                this.terminal = terminal;
                cx.notify();
            });
        })
        .detach();
    }

    /// Saves `key`, or takes it out with `None`.
    fn save(&mut self, key: &'static str, value: Option<Value>, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::settings::set(&server, key, value) });
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let saved = work.await;
            let _ = this.update(cx, |this, cx| {
                this.error = saved.err().map(|e| format!("{e:#}"));
                cx.notify();
            });
            cx.update(|cx| {
                let n = cx.try_global::<Changed>().map_or(0, |c| c.0);
                cx.set_global(Changed(n + 1));
            });
        })
        .detach();
    }

    fn pick_agent(&mut self, kind: Option<Kind>, cx: &mut Context<Self>) {
        self.agent = kind;
        let value = kind.and_then(|k| serde_json::to_value(k).ok());
        self.save(AGENT, value, cx);
        cx.notify();
    }

    fn pick_terminal(&mut self, host: Option<Host>, cx: &mut Context<Self>) {
        self.terminal = host;
        let value = host.and_then(|h| serde_json::to_value(h).ok());
        self.save(TERMINAL, value, cx);
        cx.notify();
    }
}

/// A choice in a row: lit when picked.
fn chip(id: String, label: &'static str, on: bool, pal: Palette) -> Stateful<Div> {
    spot(
        div()
            .id(SharedString::from(id.clone()))
            .px(px(10.0))
            .py(px(3.0))
            .rounded_full()
            .border_1()
            .border_color(if on { pal.accent } else { pal.border })
            .when(on, |el| el.bg(pal.accent.opacity(0.12)))
            .text_size(px(13.0))
            .cursor_pointer()
            .hover(move |el| el.border_color(pal.accent))
            .child(label),
        id,
    )
}

/// A row: its label, then its choices.
fn row(label: &'static str, chips: Vec<Stateful<Div>>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(div().w(px(80.0)).text_size(px(13.0)).child(label))
        .children(chips)
}

impl Render for DefaultPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mut agents = vec![
            chip(
                "default-agent:none".into(),
                "None",
                self.agent.is_none(),
                pal,
            )
            .on_click(cx.listener(|this, _, _, cx| this.pick_agent(None, cx))),
        ];
        for kind in Kind::ALL {
            agents.push(
                chip(
                    format!("default-agent:{kind:?}"),
                    kind.name(),
                    self.agent == Some(kind),
                    pal,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.pick_agent(Some(kind), cx))),
            );
        }
        let mut terminals = vec![
            chip(
                "default-terminal:none".into(),
                "None",
                self.terminal.is_none(),
                pal,
            )
            .on_click(cx.listener(|this, _, _, cx| this.pick_terminal(None, cx))),
        ];
        for host in HOSTS {
            terminals.push(
                chip(
                    format!("default-terminal:{host:?}"),
                    host.name(),
                    self.terminal == Some(host),
                    pal,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.pick_terminal(Some(host), cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(look::heading("Default for comments"))
            .child(look::hint(
                "Comments and the summary go to a new session of this agent in this terminal. It opens with your first comment. You can still pick another session in a canvas.",
                pal,
            ))
            .child(row("Agent", agents))
            .child(row("Terminal", terminals))
            .children(self.error.clone().map(|e| look::error(e, pal)))
    }
}
