//! Errors and warnings a language server reports on the lines the diff
//! added: a count on the card. The diff panel shows each under its line
//! (`diff/data.rs`).
//!
//! In the text color, not a status color: a warning is not "modified".
//! A card with an error has its count filled, like a "must check" flag.

use std::collections::HashMap;

use gpui_kit::Context;

use crate::api::view::SavedView;
use crate::cards::{Mark, Marks};
use crate::repo::model::Model;
use crate::theme::Palette;

/// Each file's count, worked out once per load, since cards ask each
/// frame.
#[derive(Default)]
pub struct State {
    counts: HashMap<String, Count>,
    /// They show: off until switched on under **Show** in the filter
    /// panel. Saved in the view, for every tab.
    pub on: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub errors: usize,
    pub warnings: usize,
}

impl Count {
    pub fn total(&self) -> usize {
        self.errors + self.warnings
    }
}

impl State {
    /// Shown when `on`, as saved.
    pub fn new(on: bool) -> Self {
        Self {
            on,
            ..Self::default()
        }
    }

    /// Counts the graph's findings again.
    pub fn loaded(&mut self, graph: Option<&crate::graph::Graph>) {
        self.counts.clear();
        for file in graph.into_iter().flat_map(|g| &g.files) {
            if file.findings.is_empty() {
                continue;
            }
            let errors = file.findings.iter().filter(|f| f.is_error()).count();
            self.counts.insert(
                file.path().to_string(),
                Count {
                    errors,
                    warnings: file.findings.len() - errors,
                },
            );
        }
    }

    pub fn count(&self, path: &str) -> Option<Count> {
        self.counts.get(path).copied()
    }

    /// How many there are in all, shown or not, for the switch.
    pub fn total(&self) -> usize {
        self.counts.values().map(Count::total).sum()
    }
}

impl Model {
    /// **Show › Findings**: shows them or hides them, and saves that.
    /// Diff cards change height, so the canvas lays out again.
    pub fn toggle_findings(&mut self, cx: &mut Context<Self>) {
        let on = !self.findings.on;
        self.findings.on = on;
        crate::saved_view::save_flag(
            &self.server,
            SavedView {
                findings: Some(on),
                ..SavedView::default()
            },
            cx,
        );
        self.lay_out(cx);
        cx.notify();
    }
}

/// The count on a file's card.
pub fn mark(model: &Model, path: &str, pal: &Palette, marks: &mut Marks) {
    if !model.findings.on {
        return;
    }
    let Some(count) = model.findings.count(path) else {
        return;
    };
    let text = format!("⚠ {}", count.total()).into();
    marks.end.push(if count.errors > 0 {
        Mark {
            text,
            color: pal.surface,
            fill: Some(pal.text),
            border: Some(pal.text),
        }
    } else {
        Mark {
            text,
            color: pal.text,
            fill: None,
            border: Some(pal.border),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_errors_and_warnings() {
        let graph: crate::graph::Graph = serde_json::from_value(serde_json::json!({
            "repo_root": "/r",
            "range": { "kind": "uncommitted" },
            "files": [
                file("a.rs", serde_json::json!([finding("error"), finding("warning"), finding("warning")])),
                file("b.rs", serde_json::json!([])),
            ],
            "edges": [], "lsp": [],
            "contracts": [], "endpoints": [], "same_edits": [],
        }))
        .unwrap();
        let mut state = State::default();
        state.loaded(Some(&graph));
        assert_eq!(
            state.count("a.rs"),
            Some(Count {
                errors: 1,
                warnings: 2
            })
        );
        assert_eq!(state.count("b.rs"), None);
        state.loaded(None);
        assert_eq!(state.count("a.rs"), None);
    }

    fn finding(severity: &str) -> serde_json::Value {
        serde_json::json!({
            "line": 1, "end_line": 1, "severity": severity,
            "message": "m", "source": null, "code": null,
        })
    }

    fn file(path: &str, findings: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "status": "modified", "old_path": path, "new_path": path,
            "binary": false, "additions": 1, "deletions": 0, "hunks": [],
            "language": null, "generated": false, "symbols": [],
            "highlights": [], "hunk_notes": [], "test": false, "tests": null,
            "routes": [], "contract": null, "names": null, "calls": [],
            "findings": findings,
        })
    }
}
