//! Settings › Agents: which coding agents tell kopling when work is
//! ready, and setting each up or taking kopling out. The first-run setup
//! shows the same view.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::data;
use super::look::{self, Look};
use super::{Changed, Slot};
use crate::api::{
    self,
    onboarding::{Outcome, Plan, Tool, ToolState},
};
use crate::server::Server;
use crate::theme::Palette;

pub fn view(slot: &Slot, window: &mut Window, cx: &mut App) -> AnyView {
    let agents = cx.new(|cx| AgentsPanel::new(slot.server.clone(), cx));
    let default = cx.new(|cx| super::default_agent::DefaultPanel::new(slot.server.clone(), cx));
    let commands = super::plain::view(slot, data::AGENT_COMMANDS, window, cx);
    cx.new(|_| AgentsSection {
        agents,
        default,
        commands,
        open: false,
    })
    .into()
}

/// The agents, and your own command for each below them: hidden until
/// you click **Your own commands**, since few people need them.
struct AgentsSection {
    agents: Entity<AgentsPanel>,
    /// The default agent and terminal for comments.
    default: Entity<super::default_agent::DefaultPanel>,
    /// Plain settings: `agent_commands.*`.
    commands: AnyView,
    /// The commands show.
    open: bool,
}

impl Render for AgentsSection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let open = self.open;
        let toggle = look::link(
            "agent-commands-toggle",
            if open {
                "Your own commands ▾"
            } else {
                "Your own commands ▸"
            },
            pal,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.open = !this.open;
            cx.notify();
        }));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(self.agents.clone()))
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(pal.border)
                    .child(self.default.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(pal.border)
                    .text_size(px(13.0))
                    .child(div().flex().child(toggle))
                    .when(open, |d| {
                        d.child(look::hint(
                            "If you start an agent with a command of your own, like a wrapper that passes its arguments through, type it here. kopling then finds the agent in Rex and opens new sessions with it.",
                            pal,
                        ))
                    }),
            )
            .when(open, |d| {
                d.child(div().flex_1().min_h_0().child(self.commands.clone()))
            })
    }
}

pub struct AgentsPanel {
    server: Server,
    /// The agents, `None` while they are being listed.
    tools: Option<Result<Vec<ToolState>, String>>,
    /// A setup or a removal runs.
    busy: bool,
    /// The run that goes on takes kopling out.
    removing: bool,
    /// What the last run did.
    outcomes: Vec<Outcome>,
    /// What setup would change, after **Show changes**.
    plan: Option<Result<Plan, String>>,
    /// The list's scroll, to bring the changes into view.
    scroll: ScrollHandle,
    /// Drawn inside the first-run setup: no padding of its own, and only
    /// as tall as it needs, up to 440 px.
    bare: bool,
    /// A command of your own changes which agents are found.
    _changed: Subscription,
}

impl AgentsPanel {
    pub fn new(server: Server, cx: &mut Context<Self>) -> Self {
        let mut panel = AgentsPanel {
            server,
            tools: None,
            busy: false,
            removing: false,
            outcomes: Vec::new(),
            plan: None,
            scroll: ScrollHandle::new(),
            bare: false,
            _changed: cx.observe_global::<Changed>(|this, cx| this.load(cx)),
        };
        panel.load(cx);
        panel
    }

    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Lists the agents again, off the main thread.
    fn load(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let work = cx.background_spawn(async move { api::onboarding::tools(&server) });
        cx.spawn(async move |this: WeakEntity<AgentsPanel>, cx| {
            let read = work.await.map_err(|e| format!("{e:#}"));
            let _ = this.update(cx, |this, cx| {
                this.tools = Some(read);
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets up one agent, or takes kopling out of it. `remove` is how it
    /// stands: set up, so the button asks to take it out.
    fn change(&mut self, tool: Tool, remove: bool, cx: &mut Context<Self>) {
        self.apply(vec![tool], remove, cx);
    }

    /// Sets up every agent that is installed and not set up. The
    /// first-run flow calls this.
    pub fn set_up_all(&mut self, cx: &mut Context<Self>) {
        self.apply(self.to_set_up(), false, cx);
    }

    /// Some agent is installed.
    pub fn any_installed(&self) -> bool {
        self.tools
            .as_ref()
            .and_then(|t| t.as_ref().ok())
            .is_some_and(|ts| ts.iter().any(|t| t.installed))
    }

    /// The agents that setup would change: installed, and not set up.
    fn to_set_up(&self) -> Vec<Tool> {
        self.tools
            .as_ref()
            .and_then(|t| t.as_ref().ok())
            .map(|ts| {
                ts.iter()
                    .filter(|t| t.installed && !t.set_up)
                    .map(|t| t.tool)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Sets up (or takes kopling out of) `picked`, and says what it did.
    /// Nothing while a run is going on.
    fn apply(&mut self, picked: Vec<Tool>, remove: bool, cx: &mut Context<Self>) {
        if self.busy || picked.is_empty() {
            return;
        }
        let first = picked[0];
        self.busy = true;
        self.removing = remove;
        self.plan = None;
        let server = self.server.clone();
        let work =
            cx.background_spawn(async move { api::onboarding::run(&server, &picked, remove) });
        cx.spawn(async move |this: WeakEntity<AgentsPanel>, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.outcomes = result.unwrap_or_else(|e| {
                    vec![Outcome {
                        tool: first,
                        done: Vec::new(),
                        error: Some(format!("{e:#}")),
                    }]
                });
                this.load(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows what setup would change. A second click hides it.
    fn show_plan(&mut self, cx: &mut Context<Self>) {
        if self.plan.is_some() {
            self.plan = None;
            cx.notify();
            return;
        }
        let picked = self.to_set_up();
        if picked.is_empty() {
            return;
        }
        let server = self.server.clone();
        let work =
            cx.background_spawn(async move { api::onboarding::plan(&server, &picked, false) });
        cx.spawn(async move |this: WeakEntity<AgentsPanel>, cx| {
            let read = work.await.map_err(|e| format!("{e:#}"));
            let _ = this.update(cx, |this, cx| {
                this.plan = Some(read);
                this.scroll.scroll_to_bottom();
                cx.notify();
            });
        })
        .detach();
    }
}

/// A tool's setup button, like `agent-setup-claude_code`.
fn id(tool: Tool) -> &'static str {
    match tool {
        Tool::ClaudeCode => "agent-setup-claude_code",
        Tool::Codex => "agent-setup-codex",
        Tool::Opencode => "agent-setup-opencode",
        Tool::Pi => "agent-setup-pi",
    }
}

impl Render for AgentsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::of(window);
        let mono = cx.theme().mono_font_family.clone();
        let busy = self.busy;
        let removing = self.removing;

        let rows = match &self.tools {
            None => look::hint("Looking for agents…", pal).into_any_element(),
            Some(Err(e)) => {
                look::error(format!("Could not list the agents: {e}"), pal).into_any_element()
            }
            Some(Ok(tools)) => div()
                .flex()
                .flex_col()
                .gap_3()
                .children(tools.iter().map(|t| {
                    let (tool, set_up) = (t.tool, t.set_up);
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .w(px(120.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t.name.clone()),
                        )
                        .child(if set_up {
                            look::good("✓ Set up", pal)
                        } else if t.installed {
                            look::hint("Not set up", pal)
                        } else {
                            look::hint("Not found", pal)
                        })
                        .when(t.installed, |row| {
                            row.child(
                                look::button(
                                    id(tool),
                                    if set_up { "Remove" } else { "Set up" },
                                    Look::Small,
                                    !busy,
                                    pal,
                                )
                                .when(!busy, |b| {
                                    b.on_click(cx.listener(move |this, _, _, cx| {
                                        this.change(tool, set_up, cx)
                                    }))
                                }),
                            )
                        })
                }))
                .when(!tools.iter().any(|t| t.installed), |rows| {
                    rows.child(look::hint(
                        "No agent found. Install one, then come back here, or run `kopling agent setup`.",
                        pal,
                    ))
                })
                .into_any_element(),
        };

        let done = self.outcomes.iter().flat_map(|o| {
            let hints = o.done.iter().map(move |l| look::hint(l.clone(), pal));
            let err = o.error.clone().map(|e| look::error(e, pal));
            hints.chain(err)
        });
        let restart = self
            .outcomes
            .iter()
            .any(|o| !o.done.is_empty() && o.error.is_none())
            .then(|| {
                look::hint(
                    "Start a new session in your agent, so it reads the instructions.",
                    pal,
                )
            });

        let show = (!self.to_set_up().is_empty()).then(|| {
            let label = if self.plan.is_some() {
                "Hide changes"
            } else {
                "Show changes"
            };
            look::link("agent-show-changes", label, pal)
                .on_click(cx.listener(|this, _, _, cx| this.show_plan(cx)))
        });

        let plan = self.plan.as_ref().map(|plan| match plan {
            Err(e) => look::error(format!("Could not plan the setup: {e}"), pal).into_any_element(),
            Ok(plan) => div()
                .flex()
                .flex_col()
                .gap_2()
                .children(
                    plan.steps
                        .iter()
                        .flat_map(|s| s.steps.iter().map(|l| look::hint(l.clone(), pal))),
                )
                .child(look::heading("The instructions it adds"))
                .child(
                    div()
                        .id("agent-rules")
                        .max_h(px(160.0))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(pal.border)
                        .font_family(mono.clone())
                        .text_size(px(12.0))
                        .child(unwrap(&plan.rules)),
                )
                .into_any_element(),
        });

        div()
            .id("agents-section")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pb_4()
            .flex()
            .flex_col()
            .gap_3()
            .text_size(px(14.0))
            .when(!self.bare, |d| d.size_full().px_4())
            .when(self.bare, |d| d.max_h(px(440.0)))
            .child(look::hint(
                "Your agent tells kopling when a change is ready for review, with a summary of what it did.",
                pal,
            ))
            .child(rows)
            .when(busy, |d| {
                d.child(look::hint(
                    if removing { "Removing…" } else { "Setting up…" },
                    pal,
                ))
            })
            .children(done)
            .children(restart)
            .children(show)
            .children(plan)
    }
}

/// `text` with its hard line breaks taken out: lines of one paragraph
/// or one list item join with a space. A blank line, or a line that
/// starts a numbered item like `2. `, starts a new one.
fn unwrap(text: &str) -> String {
    let (mut started, mut in_line) = (false, false);
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            in_line = false;
            if started && !out.ends_with("\n\n") {
                out.push_str("\n\n");
            }
            continue;
        }
        if started {
            // A paragraph keeps the empty line above it; a numbered item
            // starts on its own line; the rest is the same paragraph.
            if in_line && !numbered(line) {
                out.push(' ');
            } else if numbered(line) {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            } else if !out.ends_with("\n\n") {
                out.push_str("\n\n");
            }
        }
        out.push_str(line);
        started = true;
        in_line = true;
    }
    out.trim_end().to_string()
}

/// A line that starts a numbered item, like `2. ` or `12) `.
fn numbered(line: &str) -> bool {
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    let rest = &line[digits..];
    digits > 0 && (rest.starts_with(". ") || rest.starts_with(") "))
}

#[cfg(test)]
mod tests {
    use super::unwrap;

    #[test]
    fn joins_the_lines_of_a_paragraph() {
        assert_eq!(unwrap("a\nb\n\nc"), "a b\n\nc");
    }

    #[test]
    fn keeps_a_numbered_item_on_its_own_line() {
        assert_eq!(unwrap("1. one\n   more\n2. two"), "1. one more\n2. two");
    }
}
