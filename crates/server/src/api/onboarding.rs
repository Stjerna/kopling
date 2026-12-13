//! The first-run setup, and setting up coding agents from the app.

use anyhow::{Result, bail};
use axum::Json;
use axum::http::StatusCode;
use axum::response::Response;
use kopling_agents::setup::{self, Tool, ToolState};
use serde::{Deserialize, Serialize};

use super::respond;
use crate::onboarding;

#[derive(Serialize)]
pub(super) struct Status {
    /// Show the first-run flow: it has not been seen.
    show: bool,
    /// Offer the agent card: the flow was seen, it has not been offered,
    /// and nothing is set up.
    offer_agents: bool,
}

pub(super) async fn status() -> Response {
    respond(
        tokio::task::spawn_blocking(|| -> Result<Status> {
            let Some(dir) = kopling_dirs::state_dir() else {
                return Ok(Status {
                    show: false,
                    offer_agents: false,
                });
            };
            let any = setup::tools().iter().any(|t| t.set_up);
            Ok(Status {
                show: !onboarding::seen(&dir),
                offer_agents: onboarding::offer_agents(&dir, any),
            })
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The user went through the flow: don't show it again.
pub(super) async fn seen() -> Response {
    respond(
        tokio::task::spawn_blocking(|| match kopling_dirs::state_dir() {
            Some(dir) => onboarding::mark_seen(&dir),
            None => Ok(()),
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// The agent card was shown: it does not come back.
pub(super) async fn agents_offered() -> Response {
    respond(
        tokio::task::spawn_blocking(|| match kopling_dirs::state_dir() {
            Some(dir) => onboarding::mark_agents_offered(&dir),
            None => Ok(()),
        })
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// Every tool kopling can set up, with whether it's installed and set up.
pub(super) async fn agent_tools() -> Response {
    respond(
        tokio::task::spawn_blocking(|| -> Result<Vec<ToolState>> { Ok(setup::tools()) }).await,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

#[derive(Deserialize)]
pub(super) struct SetupBody {
    tools: Vec<Tool>,
    /// Take the setup out instead of adding it.
    #[serde(default)]
    remove: bool,
}

fn picked(body: SetupBody) -> Result<(Vec<Tool>, bool)> {
    if body.tools.is_empty() {
        bail!("no tools picked");
    }
    Ok((body.tools, body.remove))
}

/// One tool's steps, in words.
#[derive(Serialize)]
struct PlanStep {
    tool: Tool,
    steps: Vec<String>,
}

#[derive(Serialize)]
struct Plan {
    steps: Vec<PlanStep>,
    /// The instructions kopling writes.
    rules: String,
}

/// What setup (or removal) would do for each tool, to show before asking.
pub(super) async fn agent_plan(Json(body): Json<SetupBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (tools, remove) = picked(body)?;
            let steps = setup::plan(&tools, remove)
                .into_iter()
                .map(|(tool, steps)| PlanStep { tool, steps })
                .collect();
            Ok(Plan {
                steps,
                rules: setup::RULES.to_string(),
            })
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}

/// Does it, and says what each tool's steps did.
pub(super) async fn agent_run(Json(body): Json<SetupBody>) -> Response {
    respond(
        tokio::task::spawn_blocking(move || {
            let (tools, remove) = picked(body)?;
            Ok(setup::run(&tools, remove))
        })
        .await,
        StatusCode::BAD_REQUEST,
    )
}
