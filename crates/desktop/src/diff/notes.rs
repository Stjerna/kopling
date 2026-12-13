//! What each hunk does, from `FileNode::hunk_notes`: a tag on its header,
//! and where its moved lines went or came from. No GPUI.

use crate::diff::links::{Jump, Side, file_name};
use crate::graph::{HunkKind, HunkNote, Move, MoveWay};

/// The tag's words.
pub fn label(kind: HunkKind) -> &'static str {
    match kind {
        HunkKind::Formatting => "Formatting",
        HunkKind::Moved => "Moved",
        HunkKind::Renamed => "Renamed",
        HunkKind::Deleted => "Deleted",
        HunkKind::NewLogic => "New logic",
    }
}

/// What the tag means, for a hover.
pub fn hint(kind: HunkKind) -> &'static str {
    match kind {
        HunkKind::Formatting => "Only whitespace or line breaks changed",
        HunkKind::Moved => "Every changed line moved, from or to another place",
        HunkKind::Renamed => "Only a name changed",
        HunkKind::Deleted => "Lines removed, and not moved anywhere",
        HunkKind::NewLogic => "New or changed code",
    }
}

/// Whether a hunk of `kind` gets a tag. New logic is the default, so it
/// has none. A move has none either: its row already says where the
/// lines went.
pub fn tagged(kind: HunkKind) -> bool {
    !matches!(kind, HunkKind::NewLogic | HunkKind::Moved)
}

/// Mechanical hunks, which fade so new logic stands out.
pub fn quiet(note: Option<&HunkNote>) -> bool {
    note.is_some_and(|n| n.kind != HunkKind::NewLogic)
}

/// "lines 4–7", or "line 4".
pub fn line_span(lines: &[u32]) -> String {
    let (Some(first), Some(last)) = (lines.iter().min(), lines.iter().max()) else {
        return String::new();
    };
    if first == last {
        format!("line {first}")
    } else {
        format!("lines {first}–{last}")
    }
}

/// Where a move went or came from, like "Moved to b.rs, lines 4–7".
/// `here` is the open file.
pub fn move_text(m: &Move, here: &str) -> String {
    let at = if m.path == here {
        String::new()
    } else {
        format!("{}, ", file_name(&m.path))
    };
    let span = line_span(&m.there);
    match m.way {
        MoveWay::To => format!("Moved to {at}{span}"),
        MoveWay::From => format!("Moved here from {at}{span}"),
    }
}

/// The jump to the other end of a move.
pub fn move_jump(m: &Move) -> Jump {
    // Lines that moved away are added there; lines that came here were
    // removed there.
    Jump {
        path: m.path.clone(),
        lines: m.there.clone(),
        side: Some(match m.way {
            MoveWay::To => Side::New,
            MoveWay::From => Side::Old,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away() -> Move {
        Move {
            way: MoveWay::To,
            lines: vec![10, 11, 12],
            path: "src/b.rs".into(),
            there: vec![4, 5, 6],
        }
    }

    fn here() -> Move {
        Move {
            way: MoveWay::From,
            lines: vec![4, 5, 6],
            path: "src/a.rs".into(),
            there: vec![10, 11, 12],
        }
    }

    fn note(kind: HunkKind) -> HunkNote {
        HunkNote {
            kind,
            rename: None,
            moves: vec![],
        }
    }

    #[test]
    fn new_logic_and_moves_get_no_tag() {
        assert!(!tagged(HunkKind::NewLogic));
        assert!(!tagged(HunkKind::Moved));
        assert!(tagged(HunkKind::Formatting));
        assert!(tagged(HunkKind::Renamed));
        assert!(tagged(HunkKind::Deleted));
    }

    #[test]
    fn every_kind_but_new_logic_fades() {
        assert!(!quiet(Some(&note(HunkKind::NewLogic))));
        assert!(quiet(Some(&note(HunkKind::Formatting))));
        assert!(quiet(Some(&note(HunkKind::Moved))));
        assert!(!quiet(None));
    }

    #[test]
    fn a_span_of_lines_has_a_name() {
        assert_eq!(line_span(&[4, 5, 6]), "lines 4–6");
        assert_eq!(line_span(&[9]), "line 9");
        assert_eq!(line_span(&[]), "");
    }

    #[test]
    fn moves_say_where_lines_went_and_where_they_came_from() {
        assert_eq!(move_text(&away(), "src/a.rs"), "Moved to b.rs, lines 4–6");
        assert_eq!(
            move_text(&here(), "src/b.rs"),
            "Moved here from a.rs, lines 10–12"
        );
        let inside = Move {
            path: "src/a.rs".into(),
            ..away()
        };
        assert_eq!(move_text(&inside, "src/a.rs"), "Moved to lines 4–6");
    }

    #[test]
    fn a_move_jumps_to_the_added_lines_there_or_the_removed_ones() {
        assert_eq!(
            move_jump(&away()),
            Jump {
                path: "src/b.rs".into(),
                lines: vec![4, 5, 6],
                side: Some(Side::New)
            }
        );
        assert_eq!(move_jump(&here()).side, Some(Side::Old));
        assert_eq!(move_jump(&here()).lines, [10, 11, 12]);
    }

    #[test]
    fn tags_have_the_web_uis_words() {
        assert_eq!(label(HunkKind::NewLogic), "New logic");
        assert_eq!(hint(HunkKind::Renamed), "Only a name changed");
    }
}
