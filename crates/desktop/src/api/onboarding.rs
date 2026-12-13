//! The first-run setup, and setting up coding agents: `/api/onboarding`
//! and `/api/agent-setup`.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::server::Server;

/// A coding agent kopling can set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    ClaudeCode,
    Codex,
    Opencode,
    Pi,
}

/// One agent, as the server lists it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ToolState {
    pub tool: Tool,
    pub name: String,
    /// Its command is on PATH.
    pub installed: bool,
    /// Its instructions file has kopling's part.
    pub set_up: bool,
    pub rules_file: Option<String>,
}

/// Whether to show the first-run setup, or the agent card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Status {
    pub show: bool,
    pub offer_agents: bool,
}

/// What setup would change, per agent, and the text it adds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Plan {
    pub steps: Vec<ToolSteps>,
    pub rules: String,
}

/// One agent's steps, in words.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ToolSteps {
    pub tool: Tool,
    pub steps: Vec<String>,
}

/// What setup did for one agent.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Outcome {
    pub tool: Tool,
    pub done: Vec<String>,
    pub error: Option<String>,
}

/// Whether the first-run setup should show.
pub fn status(server: &Server) -> Result<Status> {
    server.get::<Status>("/api/onboarding", None, "")
}

/// Don't show the first-run setup again.
pub fn seen(server: &Server) -> Result<()> {
    let _: Value = server.post("/api/onboarding/seen", &json!({}))?;
    Ok(())
}

/// The agent card was shown: it does not come back.
pub fn agents_offered(server: &Server) -> Result<()> {
    let _: Value = server.post("/api/onboarding/agents-offered", &json!({}))?;
    Ok(())
}

/// Every agent kopling can set up, with whether it's installed and set up.
pub fn tools(server: &Server) -> Result<Vec<ToolState>> {
    server.get("/api/agent-setup", None, "")
}

/// What setup (or removal) would do for `tools`, to show before asking.
pub fn plan(server: &Server, tools: &[Tool], remove: bool) -> Result<Plan> {
    server.post(
        "/api/agent-setup/plan",
        &json!({ "tools": tools, "remove": remove }),
    )
}

/// Sets up (or takes kopling out of) `tools`, and says what each did.
pub fn run(server: &Server, tools: &[Tool], remove: bool) -> Result<Vec<Outcome>> {
    server.post(
        "/api/agent-setup/run",
        &json!({ "tools": tools, "remove": remove }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_agents_the_server_lists() {
        assert_eq!(
            serde_json::to_string(&Tool::ClaudeCode).unwrap(),
            "\"claude_code\""
        );
        let state: ToolState = serde_json::from_str(
            r#"{"tool":"pi","name":"pi","installed":true,"set_up":false,"rules_file":null}"#,
        )
        .unwrap();
        assert_eq!(
            state,
            ToolState {
                tool: Tool::Pi,
                name: "pi".into(),
                installed: true,
                set_up: false,
                rules_file: None,
            }
        );
    }
}
