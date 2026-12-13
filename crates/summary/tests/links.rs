#![allow(clippy::unwrap_used)] // Tests may unwrap.
use kopling_summary::{Flag, Level, Lines, Location, Step, StepFile, Summary, links};

fn paths(markdown: &str) -> Vec<(String, Option<Lines>)> {
    links(markdown)
        .into_iter()
        .map(|l| (l.path, l.lines))
        .collect()
}

fn lines(start: u32, end: u32) -> Option<Lines> {
    Some(Lines { start, end })
}

#[test]
fn finds_file_links_with_lines() {
    let got = paths(
        "See [state](src/state.rs) and [the port](./src/state.rs#L42).\n\
         Also [both](/src/main.rs#L3-L9) and [short](a.rs#L5-7).",
    );
    assert_eq!(
        got,
        [
            ("src/state.rs".into(), None),
            ("src/state.rs".into(), lines(42, 42)),
            ("src/main.rs".into(), lines(3, 9)),
            ("a.rs".into(), lines(5, 7)),
        ]
    );
}

#[test]
fn keeps_the_link_text() {
    let got = links("[the **port**](a.rs)");
    assert_eq!(got[0].text, "the **port**");
}

#[test]
fn skips_web_links_headings_and_code() {
    let got = paths(
        "[web](https://example.com/a.rs) [mail](mailto:a@b.c) [top](#intro)\n\
         `[not](inline.rs)` [yes](yes.rs)\n\
         ```\n[not](fenced.rs)\n```\n\
         ~~~md\n[not](tilde.rs)\n```\n[still not](inside.rs)\n~~~\n\
         [after](after.rs)",
    );
    let names: Vec<_> = got.into_iter().map(|(p, _)| p).collect();
    assert_eq!(names, ["yes.rs", "after.rs"]);
}

#[test]
fn bad_line_fragments_are_ignored() {
    assert_eq!(paths("[a](a.rs#L0)"), [("a.rs".into(), None)]);
    assert_eq!(paths("[a](a.rs#L9-L3)"), [("a.rs".into(), None)]);
    assert_eq!(paths("[a](a.rs#usage)"), [("a.rs".into(), None)]);
}

#[test]
fn locations_parse_with_and_without_lines() {
    let at = |p: &str| {
        let l = Location::parse(p);
        (l.path, l.lines)
    };
    assert_eq!(at("src/a.rs"), ("src/a.rs".into(), None));
    assert_eq!(at("src/a.rs:12"), ("src/a.rs".into(), lines(12, 12)));
    assert_eq!(at("src/a.rs:12-20"), ("src/a.rs".into(), lines(12, 20)));
    assert_eq!(at("odd:name.rs"), ("odd:name.rs".into(), None));
}

#[test]
fn mentioned_and_not_mentioned() {
    let summary = Summary {
        repo: "/r".into(),
        range: "uncommitted changes".into(),
        diff: "d".into(),
        head: None,
        author: "agent".into(),
        created_at: String::new(),
        body: "Changes [a](a.rs) and [a again](a.rs#L2).".into(),
        flags: vec![Flag {
            path: "b.rs".into(),
            line: None,
            reason: "r".into(),
            level: Level::Must,
        }],
        steps: vec![Step {
            title: "The setting".into(),
            why: String::new(),
            files: vec![StepFile {
                path: "c.rs".into(),
                lines: None,
            }],
            notes: Vec::new(),
        }],
    };
    assert_eq!(summary.mentioned(), ["a.rs", "b.rs", "c.rs"]);
    assert_eq!(
        summary.not_mentioned(["e.rs", "a.rs", "f/g.rs", "b.rs", "c.rs"]),
        ["e.rs", "f/g.rs"]
    );
    assert!(summary.out_of_date("other"));
    assert!(!summary.out_of_date("d"));
}
