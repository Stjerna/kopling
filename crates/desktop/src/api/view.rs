//! The saved view: live mode, grouping, lock and panel widths, kept in
//! the settings file by `/api/view`, so every tab opens the same way.
//! See `crates/server/src/view.rs`.

use std::collections::BTreeMap;

use anyhow::Result;
use kopling_canvas::{Direction, Grouping};
use serde::{Deserialize, Serialize};

use crate::server::Server;

/// What the viewer last picked. `None` takes the default.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct SavedView {
    /// Reload when the repo changes. On by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    /// Flow by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<Grouping>,
    /// Keep the boxes in place. On by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    /// Dots flowing along the links. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving_links: Option<bool>,
    /// The filter panel starts open. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters_open: Option<bool>,
    /// The range picker shows remote branches. On by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_branches: Option<bool>,
    /// The range picker shows the names of branches already merged into
    /// the default base. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_branches: Option<bool>,
    /// Errors and warnings from language servers show. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub findings: Option<bool>,
    /// A big change shows its parts. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<bool>,
    /// Files outside the diff that use changed code show. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside: Option<bool>,
    /// Links where none of the names used changed show. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unchanged_links: Option<bool>,
    /// Which lines show their names: `always`, `focus` or `off`. On
    /// focus by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_names: Option<String>,
    /// Which way links run on the canvas: `right` or `down`. Right by
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    /// The Standard view: the change as one long page. Off when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<bool>,
    /// The Standard view's file order: `folders` or `reading`. Folders
    /// by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_order: Option<String>,
    /// The Standard view shows old and new code side by side. Off by
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_by_side: Option<bool>,
    /// Panel widths in pixels, by panel: `files` (the diff), `filters`,
    /// `history`, `comments`, `summary`, `drawer`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub widths: BTreeMap<String, u32>,
}

/// The saved view. A server from before the app asked for it has none
/// to give: then it's all defaults.
pub fn get(server: &Server) -> Result<SavedView> {
    server.get("/api/view", None, "")
}

/// Saves the fields set in `change`, and puts the widths in `reset` back
/// to their defaults. What isn't set stays as it was.
pub fn save(server: &Server, change: &SavedView, reset: &[&str]) -> Result<()> {
    let mut body = serde_json::to_value(change)?;
    body["reset_widths"] = serde_json::json!(reset);
    server.post("/api/view", &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_set_is_sent() {
        let change = SavedView {
            widths: BTreeMap::from([("files".into(), 700)]),
            ..SavedView::default()
        };
        assert_eq!(
            serde_json::to_string(&change).unwrap(),
            r#"{"widths":{"files":700}}"#
        );
        let saved: SavedView =
            serde_json::from_str(r#"{"live":false,"group_by":"role","widths":{"files":640}}"#)
                .unwrap();
        // Roles is gone: a view saved in it opens in Flow.
        assert_eq!(saved.group_by, Some(Grouping::Flow));
        assert_eq!(saved.widths["files"], 640);
        // Saved before the Standard view: the canvas, in folder order.
        assert_eq!(saved.standard, None);
        assert_eq!(saved.file_order, None);
    }
}
