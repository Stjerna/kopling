//! How the page looks: live mode, grouping, panel widths and the like.
//! Kept in the settings file, since the page's own storage is lost when
//! the port changes.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::settings;

/// What the viewer last picked. Unset fields take the page's default.
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    /// Reload the canvas when a repo changes. On by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    /// What the boxes on the canvas stand for. Flow by default.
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
    /// Errors and warnings from language servers show on the cards and
    /// under their lines. Off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub findings: Option<bool>,
    /// A big change shows its parts, to review one at a time. Off by
    /// default.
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
    /// The Standard view: the change as one long page, no canvas. Off
    /// when unset, so users from before it keep the canvas; the first-run
    /// setup turns it on.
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
    /// Panel widths in pixels, by panel: `files`, `drawer`, `filters`,
    /// `history`, `comments`, `summary`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub widths: BTreeMap<String, u32>,
}

/// The canvas crate's, so the page and the layout name them alike.
pub use kopling_canvas::{Direction, Grouping};

/// What the page changed: set fields replace the saved ones, and
/// `reset_widths` go back to their default.
#[derive(Default, Deserialize)]
pub struct Change {
    #[serde(flatten)]
    set: View,
    #[serde(default)]
    reset_widths: Vec<String>,
}

impl View {
    pub fn is_empty(&self) -> bool {
        *self == View::default()
    }

    fn apply(&mut self, change: Change) {
        let Change { set, reset_widths } = change;
        pick(&mut self.live, set.live);
        pick(&mut self.locked, set.locked);
        pick(&mut self.moving_links, set.moving_links);
        pick(&mut self.filters_open, set.filters_open);
        pick(&mut self.remote_branches, set.remote_branches);
        pick(&mut self.merged_branches, set.merged_branches);
        pick(&mut self.findings, set.findings);
        pick(&mut self.parts, set.parts);
        pick(&mut self.outside, set.outside);
        pick(&mut self.unchanged_links, set.unchanged_links);
        pick(&mut self.line_names, set.line_names);
        pick(&mut self.direction, set.direction);
        pick(&mut self.group_by, set.group_by);
        pick(&mut self.standard, set.standard);
        pick(&mut self.file_order, set.file_order);
        pick(&mut self.side_by_side, set.side_by_side);
        self.widths.extend(set.widths);
        for key in reset_widths {
            self.widths.remove(&key);
        }
    }
}

fn pick<T>(old: &mut Option<T>, new: Option<T>) {
    if new.is_some() {
        *old = new;
    }
}

/// Saves what the page changed. Other tabs' changes stay.
pub fn change(change: Change) -> Result<()> {
    settings::update(|settings| settings.view.apply(change))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_keeps_what_it_does_not_set() {
        let mut view = View {
            live: Some(false),
            widths: BTreeMap::from([("files".into(), 700), ("filters".into(), 300)]),
            ..View::default()
        };
        view.apply(Change {
            set: View {
                group_by: Some(Grouping::Folder),
                widths: BTreeMap::from([("history".into(), 400)]),
                ..View::default()
            },
            reset_widths: vec!["filters".into()],
        });
        assert_eq!(view.live, Some(false));
        assert_eq!(view.group_by, Some(Grouping::Folder));
        assert_eq!(
            view.widths,
            BTreeMap::from([("files".into(), 700), ("history".into(), 400)])
        );
    }

    #[test]
    fn the_standard_view_and_its_order_are_kept() {
        let mut view = View::default();
        view.apply(Change {
            set: View {
                standard: Some(true),
                file_order: Some("reading".into()),
                ..View::default()
            },
            reset_widths: vec![],
        });
        assert_eq!(view.standard, Some(true));
        assert_eq!(view.file_order.as_deref(), Some("reading"));
        // A change that doesn't name them leaves them.
        view.apply(Change {
            set: View {
                live: Some(true),
                ..View::default()
            },
            reset_widths: vec![],
        });
        assert_eq!(view.standard, Some(true));
        assert_eq!(view.file_order.as_deref(), Some("reading"));
        // Turned off, it stays off: not the same as never set.
        view.apply(Change {
            set: View {
                standard: Some(false),
                ..View::default()
            },
            reset_widths: vec![],
        });
        assert_eq!(view.standard, Some(false));
    }

    #[test]
    fn the_show_switches_are_kept() {
        let mut view = View::default();
        view.apply(Change {
            set: View {
                findings: Some(true),
                parts: Some(true),
                outside: Some(true),
                unchanged_links: Some(true),
                line_names: Some("always".into()),
                direction: Some(Direction::Down),
                ..View::default()
            },
            ..Change::default()
        });
        view.apply(Change {
            set: View {
                parts: Some(false),
                ..View::default()
            },
            ..Change::default()
        });
        assert_eq!(view.findings, Some(true));
        assert_eq!(view.parts, Some(false));
        assert_eq!(view.outside, Some(true));
        assert_eq!(view.unchanged_links, Some(true));
        assert_eq!(view.line_names.as_deref(), Some("always"));
        assert_eq!(view.direction, Some(Direction::Down));
    }
}
