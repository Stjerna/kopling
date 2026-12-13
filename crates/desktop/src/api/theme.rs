//! Themes and changed colors.

use anyhow::Result;
use serde_json::json;

use crate::server::Server;
use crate::themes::logic::{Choice, Colors, Scheme, Themes};

pub fn get(server: &Server) -> Result<Themes> {
    server.get("/api/theme", None, "")
}

/// Saves the picked theme and the changed colors.
pub fn choose(server: &Server, choice: &Choice) -> Result<Themes> {
    server.post("/api/theme", &serde_json::to_value(choice)?)
}

/// Saves a theme as a new theme file, and picks it.
pub fn save_as(server: &Server, name: &str, base: Scheme, colors: &Colors) -> Result<Themes> {
    server.post(
        "/api/theme/save",
        &json!({ "name": name, "base": base, "colors": colors }),
    )
}
