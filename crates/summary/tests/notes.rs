#![allow(clippy::unwrap_used)] // Tests may unwrap.
use kopling_summary::{Input, Note};

#[test]
fn a_note_on_one_line_parses() {
    let input: Input = serde_json::from_str(
        r#"{"steps": [{"title": "The setting", "notes":
            [{"at": "src/a.rs:42", "text": "Reads it."}]}]}"#,
    )
    .unwrap();
    assert_eq!(
        input.steps[0].notes,
        [Note {
            path: "src/a.rs".into(),
            line: 42,
            old: false,
            text: "Reads it.".into(),
            code: None,
        },],
    );
}

#[test]
fn a_note_on_a_removed_line_says_old() {
    let input: Input = serde_json::from_str(
        r#"{"steps": [{"title": "One", "notes": [{"at": "src/a.rs:7", "old": true,
            "text": "Reads it."}]}]}"#,
    )
    .unwrap();
    assert_eq!(input.steps[0].notes[0].path, "src/a.rs");
    assert_eq!(input.steps[0].notes[0].line, 7);
    assert!(input.steps[0].notes[0].old);
}

#[test]
fn a_note_saves_back_as_it_came() {
    let note = Note {
        path: "src/a.rs".into(),
        line: 42,
        old: false,
        text: "Reads it.".into(),
        code: None,
    };
    assert_eq!(
        serde_json::to_string(&note).unwrap(),
        r#"{"at":"src/a.rs:42","text":"Reads it."}"#,
    );
    assert!(!serde_json::to_string(&note).unwrap().contains("old"));
}

#[test]
fn a_note_needs_exactly_one_line() {
    for at in ["src/a.rs", "src/a.rs:4-6"] {
        let given: String = format!(
            r#"{{"steps": [{{"title": "One", "notes": [{{"at": "{at}", "text": "Reads it."}}]}}]}}"#,
            at = at,
        );
        assert!(serde_json::from_str::<Input>(&given).is_err());
    }
}

#[test]
fn a_step_without_notes_has_none() {
    let input: Input =
        serde_json::from_str(r#"{"steps": [{"title": "One", "files": ["a.rs"]}]}"#).unwrap();
    assert!(input.steps[0].notes.is_empty());
    assert!(!serde_json::to_string(&input).unwrap().contains("notes"));
}
