//! Open in editor, the parts with no GPUI: the button's words, the line
//! a hunk opens at, and which editor the picker shows picked.

use crate::api::editor::{CUSTOM, Editors};
use crate::graph::{Hunk, LineKind};

/// The open button's words: "Open in editor…" until an editor is
/// picked, then its name, or "Open in editor" for the user's own command.
pub fn button_label(editors: Option<&Editors>) -> String {
    match editors {
        Some(e) if e.chosen.is_some() => match &e.chosen_name {
            Some(name) => format!("Open in {name}"),
            None => "Open in editor".to_string(),
        },
        _ => "Open in editor…".to_string(),
    }
}

/// The button's note: where it opens, and its key's `hint`, like " (E)".
pub fn button_note(line: u32, hint: &str) -> String {
    format!("Open the file as it is on disk now, at line {line}{hint}")
}

/// Where a hunk opens: its first added line, else its start.
pub fn first_changed_line(hunk: &Hunk) -> u32 {
    hunk.lines
        .iter()
        .find(|l| l.kind == LineKind::Added)
        .and_then(|l| l.new_no)
        .unwrap_or(hunk.new_start.max(1))
}

/// The editor that shows picked: the one clicked, else the saved one,
/// else the first one found, else the user's own command.
pub fn shown_pick(editors: Option<&Editors>, clicked: Option<&str>) -> String {
    if let Some(id) = clicked {
        return id.to_string();
    }
    let Some(e) = editors else {
        return CUSTOM.to_string();
    };
    if let Some(chosen) = &e.chosen {
        return chosen.id.clone();
    }
    e.editors
        .iter()
        .find(|e| e.found)
        .map_or(CUSTOM.to_string(), |e| e.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::editor::{Choice, Editor};
    use crate::graph::Line;

    fn editors(chosen: Option<(&str, Option<&str>)>) -> Editors {
        let editor = |id: &str, found: bool| Editor {
            id: id.into(),
            name: id.to_uppercase(),
            found,
            terminal: false,
        };
        Editors {
            editors: vec![editor("zed", true), editor("vim", false)],
            chosen: chosen.map(|(id, _)| Choice {
                id: id.into(),
                command: None,
            }),
            chosen_name: chosen.and_then(|(_, name)| name.map(str::to_string)),
        }
    }

    #[test]
    fn the_button_names_the_picked_editor() {
        assert_eq!(button_label(None), "Open in editor…");
        assert_eq!(button_label(Some(&editors(None))), "Open in editor…");
        assert_eq!(
            button_label(Some(&editors(Some(("zed", Some("Zed")))))),
            "Open in Zed"
        );
        assert_eq!(
            button_label(Some(&editors(Some(("custom", None))))),
            "Open in editor"
        );
        assert_eq!(
            button_note(12, " (E)"),
            "Open the file as it is on disk now, at line 12 (E)"
        );
    }

    #[test]
    fn a_hunk_opens_at_its_first_added_line() {
        let line = |kind, new_no| Line {
            kind,
            old_no: None,
            new_no,
            content: String::new(),
        };
        let mut hunk = Hunk {
            old_start: 4,
            old_lines: 3,
            new_start: 4,
            new_lines: 3,
            lines: vec![
                line(LineKind::Context, Some(4)),
                line(LineKind::Removed, None),
                line(LineKind::Added, Some(5)),
            ],
        };
        assert_eq!(first_changed_line(&hunk), 5);
        hunk.lines.truncate(2);
        assert_eq!(first_changed_line(&hunk), 4);
        hunk.new_start = 0;
        assert_eq!(first_changed_line(&hunk), 1);
    }

    #[test]
    fn the_picker_shows_the_saved_editor_first() {
        assert_eq!(shown_pick(None, None), "custom");
        assert_eq!(shown_pick(Some(&editors(None)), None), "zed");
        assert_eq!(shown_pick(Some(&editors(Some(("vim", None)))), None), "vim");
        assert_eq!(
            shown_pick(Some(&editors(Some(("vim", None)))), Some("custom")),
            "custom"
        );
        let mut none_found = editors(None);
        none_found.editors[0].found = false;
        assert_eq!(shown_pick(Some(&none_found), None), "custom");
    }
}
