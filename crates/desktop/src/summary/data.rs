//! What `/api/summary` sends, typed: the summary an agent wrote of a
//! change.
//!
//! Only `serde` and `std`, so `crates/cli/tests/server.rs` can take this
//! file in as a module and read a real server's answer into it. The
//! server's types are in `crates/summary`.

use serde::Deserialize;

/// A summary as a reader sees it: with whether it is out of date, and
/// the changed files it never names.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct View {
    /// The changes moved on since it was written.
    pub out_of_date: bool,
    /// Changed files it never names, relative to the repo root.
    pub not_mentioned: Vec<String>,
    /// `agent`, or the name the CLI was given.
    pub author: String,
    /// Like `2026-11-06T12:00:00Z`.
    pub created_at: String,
    /// Markdown.
    pub body: String,
    pub flags: Vec<Flag>,
    /// The change in steps, in the order to read them. None on a small
    /// change, or from a server before steps came.
    #[serde(default)]
    pub steps: Vec<Step>,
    /// The key of its repo on a canvas of several, for the links in its
    /// text. Not the server's: the app sets it.
    #[serde(skip)]
    pub key: String,
}

/// A file the reviewer should look at, and why.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Flag {
    /// Relative to the repo root.
    pub path: String,
    #[serde(default)]
    pub line: Option<u32>,
    pub reason: String,
    #[serde(default)]
    pub level: Level,
}

/// One step of the change: a title, one line on why, and its files.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Step {
    pub title: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub files: Vec<StepFile>,
    /// Short notes on the lines that matter, in reading order.
    #[serde(default)]
    pub notes: Vec<StepNote>,
}

/// A note the agent pinned to one line of the step's diff. Sent as
/// `{"at": "src/a.rs:42", "old": true, "text": "…"}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "SentNote")]
pub struct StepNote {
    /// Relative to the repo root; on the canvas, with the repo's key.
    pub path: String,
    /// From 1: in the new file, or in the old one when `old`.
    pub line: u32,
    /// On a removed line.
    pub old: bool,
    pub text: String,
    /// The line's text when the note was saved: once the diff moves on,
    /// the note shows on the line with this text nearest its old place.
    pub code: Option<String>,
}

#[derive(Deserialize)]
struct SentNote {
    at: String,
    #[serde(default)]
    old: bool,
    text: String,
    #[serde(default)]
    code: Option<String>,
}

impl TryFrom<SentNote> for StepNote {
    type Error = String;

    fn try_from(n: SentNote) -> Result<Self, String> {
        let (path, line) =
            n.at.rsplit_once(':')
                .and_then(|(p, l)| Some((p, l.parse::<u32>().ok().filter(|&l| l > 0)?)))
                .ok_or_else(|| format!("a note is on one line, like src/a.rs:42, not {}", n.at))?;
        Ok(StepNote {
            path: path.to_string(),
            line,
            old: n.old,
            text: n.text,
            code: n.code,
        })
    }
}

/// A file in a step: all of it, or some lines.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StepFile {
    /// Relative to the repo root; on the canvas, with the repo's key.
    pub path: String,
    #[serde(default)]
    pub lines: Option<StepLines>,
}

/// Lines from `start` to `end`, both included, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct StepLines {
    pub start: u32,
    pub end: u32,
}

/// How strongly a file is flagged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Worth a look.
    #[default]
    Look,
    /// Must check.
    Must,
}

impl Level {
    /// As the panel says it.
    pub fn label(self) -> &'static str {
        match self {
            Level::Must => "Must check",
            Level::Look => "Worth a look",
        }
    }
}

/// The flags, "must check" ones first, else in the order given.
pub fn sorted(flags: &[Flag]) -> Vec<&Flag> {
    let mut out: Vec<&Flag> = flags.iter().collect();
    out.sort_by_key(|f| f.level != Level::Must);
    out
}

/// A repo-relative path as the canvas names it: with the repo's key in
/// front when a tab shows several repos. A summary of several repos
/// links another repo's files as `../name/path`.
pub fn canvas_path(key: &str, path: &str) -> String {
    if key.is_empty() {
        path.to_string()
    } else if let Some(other) = path.strip_prefix("../") {
        other.to_string()
    } else {
        format!("{key}/{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_step_s_notes() {
        let step: Step = serde_json::from_str(
            r#"{"title":"T","notes":[{"at":"src/a.rs:42","text":"Reads it."},
                {"at":"b.rs:7","old":true,"text":"Gone."}]}"#,
        )
        .unwrap();
        assert_eq!(
            step.notes,
            [
                StepNote {
                    path: "src/a.rs".into(),
                    line: 42,
                    old: false,
                    text: "Reads it.".into(),
                    code: None,
                },
                StepNote {
                    path: "b.rs".into(),
                    line: 7,
                    old: true,
                    text: "Gone.".into(),
                    code: None,
                },
            ]
        );
        assert!(serde_json::from_str::<StepNote>(r#"{"at":"a.rs","text":"x"}"#).is_err());
    }

    #[test]
    fn reads_a_summary_with_and_without_extras() {
        let json = r#"{"out_of_date":true,"not_mentioned":["b.rs"],"repo":"/r",
            "range":"uncommitted changes","diff":"x","author":"agent",
            "created_at":"2026-11-06T12:00:00Z","body":"Hi","flags":[
            {"path":"a.rs","line":3,"reason":"New.","level":"must"},
            {"path":"c.rs","line":null,"reason":"Look.","level":"look"}]}"#;
        let view: View = serde_json::from_str(json).unwrap();
        assert!(view.out_of_date);
        assert!(view.steps.is_empty());
        let with = json.replace(
            r#""body":"Hi""#,
            r#""body":"Hi","steps":[{"title":"One","why":"W","files":[
                {"path":"a.rs","lines":{"start":2,"end":4}},{"path":"b.rs"}]}]"#,
        );
        let view: View = serde_json::from_str(&with).unwrap();
        assert_eq!(
            view.steps[0].files[0].lines,
            Some(StepLines { start: 2, end: 4 })
        );
        assert_eq!(view.steps[0].files[1].lines, None);
        assert!(view.steps[0].notes.is_empty());
        assert_eq!(view.flags[0].level, Level::Must);
        assert_eq!(view.flags[1].line, None);
    }

    #[test]
    fn must_check_comes_first() {
        let flag = |path: &str, level| Flag {
            path: path.into(),
            line: None,
            reason: String::new(),
            level,
        };
        let flags = [
            flag("a", Level::Look),
            flag("b", Level::Must),
            flag("c", Level::Look),
            flag("d", Level::Must),
        ];
        let order: Vec<&str> = sorted(&flags).iter().map(|f| f.path.as_str()).collect();
        assert_eq!(order, ["b", "d", "a", "c"]);
    }

    #[test]
    fn canvas_paths_take_the_repo_key() {
        assert_eq!(canvas_path("", "src/a.rs"), "src/a.rs");
        assert_eq!(canvas_path("api", "src/a.rs"), "api/src/a.rs");
        // Another repo's file, in a summary of several.
        assert_eq!(canvas_path("api", "../web/src/b.ts"), "web/src/b.ts");
    }
}
