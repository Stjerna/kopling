#![allow(clippy::unwrap_used)] // Tests may unwrap.
use std::path::PathBuf;

use kopling_summary::{Flag, Input, Key, Level, Store, Writer};
use tempfile::TempDir;

struct Setup {
    _dir: TempDir,
    store: Store,
    repo: PathBuf,
}

fn setup() -> Setup {
    let dir = TempDir::new().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let store = Store::at(dir.path().join("data/summaries.json"));
    Setup {
        _dir: dir,
        store,
        repo,
    }
}

fn key(s: &Setup) -> Key {
    Key::new(&s.repo, "uncommitted changes")
}

fn writer(diff: &str) -> Writer {
    Writer {
        author: "agent".into(),
        diff: diff.into(),
    }
}

fn flag(path: &str, reason: &str) -> Flag {
    Flag {
        path: path.into(),
        line: None,
        reason: reason.into(),
        level: Level::Look,
    }
}

#[test]
fn an_empty_store_has_no_summary() {
    let s = setup();
    assert!(s.store.get(&key(&s)).unwrap().is_none());
    assert!(s.store.modified().is_none());
}

#[test]
fn set_saves_one_per_repo_and_range() {
    let s = setup();
    let input = Input {
        body: "Adds a port setting.".into(),
        ..Input::default()
    };
    s.store.set(&key(&s), &writer("d1"), input).unwrap();
    let other = Key::new(&s.repo, "last commit");
    assert!(s.store.get(&other).unwrap().is_none());

    let got = s.store.get(&key(&s)).unwrap().unwrap();
    assert_eq!(got.body, "Adds a port setting.");
    assert_eq!(got.author, "agent");
    assert_eq!(got.diff, "d1");
    assert_eq!(got.created_at.len(), "2026-11-06T12:00:00Z".len());
}

#[test]
fn a_new_summary_sends_the_old_one_to_history() {
    let s = setup();
    for body in ["one", "two", "three"] {
        let input = Input {
            body: body.into(),
            ..Input::default()
        };
        s.store.set(&key(&s), &writer("d"), input).unwrap();
    }
    assert_eq!(s.store.get(&key(&s)).unwrap().unwrap().body, "three");
    let old: Vec<_> = s
        .store
        .history(&key(&s))
        .unwrap()
        .into_iter()
        .map(|h| h.body)
        .collect();
    assert_eq!(old, ["one", "two"]);
}

#[test]
fn history_keeps_the_newest_twenty() {
    let s = setup();
    for i in 0..25 {
        let input = Input {
            body: i.to_string(),
            ..Input::default()
        };
        s.store.set(&key(&s), &writer("d"), input).unwrap();
    }
    let old = s.store.history(&key(&s)).unwrap();
    assert_eq!(old.len(), 20);
    assert_eq!(old[0].body, "4");
    assert_eq!(old[19].body, "23");
}

#[test]
fn a_new_head_starts_over() {
    let s = setup();
    let on = |head: &str| Key {
        head: Some(head.into()),
        ..key(&s)
    };
    s.store
        .set(&on("a"), &writer("d"), Input::default())
        .unwrap();
    assert_eq!(
        s.store.get(&on("a")).unwrap().unwrap().head.as_deref(),
        Some("a")
    );
    assert!(s.store.get(&on("b")).unwrap().is_none());
    assert!(s.store.clear(&on("b")).unwrap().is_none());

    // The one from the last commit leaves for the history, which only
    // shows on its own commit.
    s.store
        .set(&on("b"), &writer("d"), Input::default())
        .unwrap();
    assert!(s.store.get(&on("a")).unwrap().is_none());
    assert_eq!(s.store.history(&on("a")).unwrap().len(), 1);
    assert!(s.store.history(&on("b")).unwrap().is_empty());
}

#[test]
fn flag_starts_a_summary_and_replaces_a_flag_on_the_same_place() {
    let s = setup();
    s.store
        .flag(&key(&s), &writer("d"), flag("./src/a.rs", "first"))
        .unwrap();
    s.store
        .flag(&key(&s), &writer("d"), flag("src/b.rs", "other"))
        .unwrap();
    let got = s
        .store
        .flag(&key(&s), &writer("d"), flag("src/a.rs", "second"))
        .unwrap();
    assert_eq!(got.body, "");
    let flags: Vec<_> = got
        .flags
        .iter()
        .map(|f| (f.path.as_str(), f.reason.as_str()))
        .collect();
    assert_eq!(flags, [("src/a.rs", "second"), ("src/b.rs", "other")]);
}

#[test]
fn flag_keeps_the_summary_it_adds_to() {
    let s = setup();
    let input = Input {
        body: "Body".into(),
        ..Input::default()
    };
    s.store.set(&key(&s), &writer("d1"), input).unwrap();
    let got = s
        .store
        .flag(&key(&s), &writer("d2"), flag("a.rs", "why"))
        .unwrap();
    assert_eq!((got.body.as_str(), got.diff.as_str()), ("Body", "d1"));
    assert!(s.store.history(&key(&s)).unwrap().is_empty());
}

#[test]
fn summaries_saved_with_steps_still_load() {
    let s = setup();
    s.store
        .set(&key(&s), &writer("d"), Input::default())
        .unwrap();
    let path = s._dir.path().join("data/summaries.json");
    let mut data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    data["summaries"][0]["steps"] = serde_json::json!([{ "title": "Old", "body": "First line.\nMore.",
            "files": [{ "path": "a.rs", "lines": null }] }]);
    std::fs::write(&path, data.to_string()).unwrap();
    // The walkthrough's steps, from November 2026: the body's first line
    // is the why.
    let got = s.store.get(&key(&s)).unwrap().unwrap();
    assert_eq!(got.steps[0].why, "First line.");
    assert_eq!(got.steps[0].files[0].path, "a.rs");
}

#[test]
fn paths_outside_the_repo_fail() {
    let s = setup();
    for bad in ["../x.rs", "/etc/passwd", "", "a/../../b"] {
        let err = s.store.flag(&key(&s), &writer("d"), flag(bad, "why"));
        assert!(err.is_err(), "{bad:?} should fail");
    }
    let input = Input {
        flags: vec![flag("../x", "why")],
        ..Input::default()
    };
    assert!(s.store.set(&key(&s), &writer("d"), input).is_err());
    assert!(s.store.get(&key(&s)).unwrap().is_none());
}

#[test]
fn full_paths_inside_the_repo_become_relative() {
    let s = setup();
    let full = key(&s).repo.join("src/a.rs");
    let got = s
        .store
        .flag(&key(&s), &writer("d"), flag(full.to_str().unwrap(), "why"))
        .unwrap();
    assert_eq!(got.flags[0].path, "src/a.rs");
}

#[test]
fn clear_moves_it_to_history() {
    let s = setup();
    assert!(s.store.clear(&key(&s)).unwrap().is_none());
    s.store
        .set(&key(&s), &writer("d"), Input::default())
        .unwrap();
    assert!(s.store.clear(&key(&s)).unwrap().is_some());
    assert!(s.store.get(&key(&s)).unwrap().is_none());
    assert_eq!(s.store.history(&key(&s)).unwrap().len(), 1);
}

#[test]
fn delete_under_removes_summaries_and_history() {
    let s = setup();
    s.store
        .set(&key(&s), &writer("d"), Input::default())
        .unwrap();
    s.store
        .set(&key(&s), &writer("d"), Input::default())
        .unwrap();
    s.store.delete_under(&s.repo).unwrap();
    assert!(s.store.get(&key(&s)).unwrap().is_none());
    assert!(s.store.history(&key(&s)).unwrap().is_empty());
}

#[test]
fn input_json_rejects_unknown_fields() {
    let ok: Input = serde_json::from_str(
        r#"{"body": "b", "flags": [{"path": "a.rs", "reason": "r", "level": "must"}]}"#,
    )
    .unwrap();
    assert_eq!(ok.flags[0].level, Level::Must);
    assert!(serde_json::from_str::<Input>(r#"{"summary": "b"}"#).is_err());
    assert!(serde_json::from_str::<Input>(r#"{"flags": [{"path": "a", "why": "r"}]}"#).is_err());
}

#[test]
fn steps_take_files_as_text_or_objects() {
    let input: Input = serde_json::from_str(
        r#"{"body": "b", "steps": [
            {"title": "The type", "why": "Holds it.", "files": ["src/a.rs:4-9", "src/b.rs"]},
            {"title": "The store", "files": [
                {"path": "src/c.rs", "lines": "12-20"},
                {"path": "src/d.rs", "lines": 7},
                {"path": "src/e.rs", "lines": {"start": 1, "end": 2}},
                {"path": "src/f.rs"}]}
        ]}"#,
    )
    .unwrap();
    let files: Vec<(String, Option<(u32, u32)>)> = input
        .steps
        .iter()
        .flat_map(|s| &s.files)
        .map(|f| (f.path.clone(), f.lines.map(|l| (l.start, l.end))))
        .collect();
    assert_eq!(
        files,
        [
            ("src/a.rs".to_string(), Some((4, 9))),
            ("src/b.rs".to_string(), None),
            ("src/c.rs".to_string(), Some((12, 20))),
            ("src/d.rs".to_string(), Some((7, 7))),
            ("src/e.rs".to_string(), Some((1, 2))),
            ("src/f.rs".to_string(), None),
        ]
    );
    assert_eq!(input.steps[1].why, "");
    assert!(
        serde_json::from_str::<Input>(
            r#"{"steps": [{"title": "t", "files": [{"path": "a", "lines": "x"}]}]}"#
        )
        .is_err()
    );
    assert!(serde_json::from_str::<Input>(r#"{"steps": [{"title": "t", "how": "x"}]}"#).is_err());
}

#[test]
fn steps_are_saved_with_clean_paths() {
    let s = setup();
    let full = s.repo.join("src/a.rs");
    let input: Input = serde_json::from_str(&format!(
        r#"{{"steps": [{{"title": "One", "files": ["./src/b.rs", "{}:3"]}}]}}"#,
        full.display()
    ))
    .unwrap();
    let got = s.store.set(&key(&s), &writer("d"), input).unwrap();
    let paths: Vec<&str> = got.steps[0].files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["src/b.rs", "src/a.rs"]);

    let untitled: Input =
        serde_json::from_str(r#"{"steps": [{"title": " ", "files": ["a.rs"]}]}"#).unwrap();
    assert!(s.store.set(&key(&s), &writer("d"), untitled).is_err());
}

#[test]
fn a_summary_saved_before_steps_still_reads() {
    let old = r#"{"repo":"/r","range":"uncommitted changes","diff":"d","author":"agent",
        "created_at":"2026-11-06T12:00:00Z","body":"b","flags":[]}"#;
    let summary: kopling_summary::Summary = serde_json::from_str(old).unwrap();
    assert!(summary.steps.is_empty());
    // And writes no empty list back.
    assert!(!serde_json::to_string(&summary).unwrap().contains("steps"));
}
