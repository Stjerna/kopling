//! The prompts kopling sends to agents, as templates you can change in
//! Settings › Prompts. Yours live in `agent-prompts/` in the config
//! folder; with no file, kopling's own are used. kopling fills in each
//! `{name}` when it sends.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

/// Which prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Ask for a summary.
    Summary,
    /// A comment, with its thread, to an agent that doesn't have it yet.
    Comment,
    /// A reply, to an agent that has the thread.
    Reply,
}

/// The summary kopling asks for.
const SUMMARY: &str = "kopling asks for a summary of the changes in {repo} ({range}), for my review.

Read the changes, then write the summary with `{command}`, or kopling's MCP tool `set_summary`. Keep it short, I skim it: one line on what changed, then a few one-line bullets with only what I must look at, with file links. No paragraphs; leave out small or obvious changes. Plain English: sentences of at most 20 words, common words, active voice, present tense. Flag what I must check. On a change of more than 4 files, split it into 3 to 7 steps, in the order I should read them. A step can have up to 5 short notes on the lines that matter. `kopling summary --help` explains both. Don't change any code.

When it's saved, say so in one line.";

/// A comment. `{code}` and `{thread}` end each of their lines with a
/// line break, and are empty when there is none.
const COMMENT: &str = "Review comment from kopling on {repo} ({range}).
Code and line numbers are from when it was written: check the files.
Answer in plain English: short sentences, common words, active voice.

{place}
{code}
{thread}you: {comment}";

const REPLY: &str = "On thread #{thread_id} ({place}): {comment}";

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Summary, Kind::Comment, Kind::Reply];

    /// `summary`, `comment` or `reply`, as the routes and the file name
    /// say it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Summary => "summary",
            Kind::Comment => "comment",
            Kind::Reply => "reply",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// kopling's own.
    pub const fn builtin(self) -> &'static str {
        match self {
            Kind::Summary => SUMMARY,
            Kind::Comment => COMMENT,
            Kind::Reply => REPLY,
        }
    }

    /// The placeholders it fills in, each with what it is.
    pub fn placeholders(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Summary => &[
                ("repo", "The repo's folder"),
                ("range", "The changes, like \"uncommitted changes\""),
                (
                    "command",
                    "The `kopling summary set` command that saves the summary",
                ),
            ],
            Kind::Comment => &[
                ("repo", "The repo's folder"),
                ("range", "The changes, like \"uncommitted changes\""),
                (
                    "place",
                    "Where: \"src/a.rs:42 (new)\" or \"on the whole change\", after \"Thread #1, \" when it has replies",
                ),
                ("code", "The code around the line, with > at it"),
                ("thread", "The comments and answers so far, if any"),
                ("comment", "Your comment"),
            ],
            Kind::Reply => &[
                ("thread_id", "The thread's number"),
                ("place", "Where: \"src/a.rs:42\" or \"the whole change\""),
                ("comment", "Your reply"),
            ],
        }
    }

    /// The placeholder it can't do without.
    fn needs(self) -> &'static str {
        match self {
            Kind::Summary => "command",
            Kind::Comment | Kind::Reply => "comment",
        }
    }
}

/// `template` with each known `{name}` filled in. Anything else, like an
/// unknown `{name}` or a lone brace, stays as typed. Filled-in text isn't
/// looked at again, so a comment with `{code}` in it stays as written.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let value = after.find('}').and_then(|close| {
            let name = &after[..close];
            let (_, v) = values.iter().find(|(n, _)| *n == name)?;
            Some((v, close))
        });
        match value {
            Some((v, close)) => {
                out.push_str(v);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What may go wrong with `text` as `kind`'s template: a placeholder it
/// can't do without is missing, or one it doesn't know is there.
pub fn warning(kind: Kind, text: &str) -> Option<String> {
    let needs = kind.needs();
    let mut out = Vec::new();
    if !text.contains(&format!("{{{needs}}}")) {
        out.push(match kind {
            Kind::Summary => {
                "There's no {command}, so the agent may not know how to save the summary."
                    .to_string()
            }
            Kind::Comment | Kind::Reply => {
                "There's no {comment}, so the agent won't get what you wrote.".to_string()
            }
        });
    }
    let unknown: Vec<String> = names(text)
        .into_iter()
        .filter(|n| !kind.placeholders().iter().any(|(p, _)| p == n))
        .map(|n| format!("{{{n}}}"))
        .collect();
    if !unknown.is_empty() {
        out.push(format!(
            "kopling doesn't know {}: it's sent as typed.",
            unknown.join(", ")
        ));
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// The `{name}`s in `text` that look like placeholders: letters, digits
/// and `_`, once each.
fn names(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('}') else { break };
        let name = &rest[..close];
        if !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !out.contains(&name)
        {
            out.push(name);
        }
    }
    out
}

/// A template to fill in, and where it is from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub text: String,
    /// Your file, or `None` for kopling's own.
    pub from: Option<PathBuf>,
}

/// The `agent-prompts/` folder.
#[derive(Debug, Clone)]
pub struct Prompts {
    dir: Option<PathBuf>,
}

impl Prompts {
    /// `agent-prompts/` in the config folder. With no config folder, only
    /// kopling's own.
    pub fn open() -> Self {
        Self {
            dir: kopling_dirs::config_dir().map(|d| d.join("agent-prompts")),
        }
    }

    /// A folder at `dir`, for tests.
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: Some(dir.into()),
        }
    }

    /// Where your file for `kind` goes, whether it is there or not.
    pub fn path(&self, kind: Kind) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("{}.md", kind.name())))
    }

    /// Yours when your file has text, else kopling's own. Fails when your
    /// file is there but can't be read, rather than quietly sending
    /// kopling's own.
    pub fn load(&self, kind: Kind) -> Result<Template> {
        let builtin = || Template {
            text: kind.builtin().to_string(),
            from: None,
        };
        let Some(path) = self.path(kind) else {
            return Ok(builtin());
        };
        match fs::read_to_string(&path) {
            Ok(text) if !text.trim().is_empty() => Ok(Template {
                text: text.trim().replace("\r\n", "\n"),
                from: Some(path),
            }),
            Ok(_) => Ok(builtin()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(builtin()),
            Err(e) => Err(e).with_context(|| format!("could not read {}", path.display())),
        }
    }

    /// The template's text for `kind`: [`Prompts::load`]'s, without where.
    pub fn text(&self, kind: Kind) -> Result<String> {
        Ok(self.load(kind)?.text)
    }

    /// Saves `text` as yours for `kind`, and returns the path.
    pub fn save(&self, kind: Kind, text: &str) -> Result<PathBuf> {
        let path = self.path(kind).context("could not find a config folder")?;
        let dir = path.parent().expect("a file in a folder");
        fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
        let mut text = text.trim().to_string();
        text.push('\n');
        fs::write(&path, text).with_context(|| format!("could not write {}", path.display()))?;
        Ok(path)
    }

    /// Deletes your file for `kind`. False when there was none.
    pub fn reset(&self, kind: Kind) -> Result<bool> {
        let Some(path) = self.path(kind) else {
            return Ok(false);
        };
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e).with_context(|| format!("could not delete {}", path.display())),
        }
    }

    /// Every file's path, for the server to watch.
    pub fn paths(&self) -> Vec<Option<PathBuf>> {
        Kind::ALL.into_iter().map(|k| self.path(k)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_names_are_filled_and_others_stay() {
        let v = [("repo", "/r/app"), ("comment", "use {code} here")];
        assert_eq!(
            fill("{repo}: {comment} {nope} { {", &v),
            "/r/app: use {code} here {nope} { {"
        );
        assert_eq!(fill("no braces", &v), "no braces");
        assert_eq!(fill("ends {repo", &v), "ends {repo");
    }

    #[test]
    fn kopling_own_have_no_warning() {
        for kind in Kind::ALL {
            assert_eq!(warning(kind, kind.builtin()), None, "{kind:?}");
        }
    }

    #[test]
    fn a_missing_or_unknown_placeholder_warns() {
        let w = warning(Kind::Comment, "Look at {place}").unwrap();
        assert!(w.contains("no {comment}"), "{w}");
        let w = warning(Kind::Reply, "{comment} at {line} and {line}").unwrap();
        assert_eq!(w, "kopling doesn't know {line}: it's sent as typed.");
        let w = warning(Kind::Summary, "Write one, {repo}").unwrap();
        assert!(w.contains("no {command}"), "{w}");
        // JSON in a template isn't taken for a placeholder.
        assert_eq!(warning(Kind::Reply, r#"{comment} {"a": 1}"#), None);
    }

    #[test]
    fn yours_is_used_until_reset() {
        let dir = tempfile::tempdir().unwrap();
        let p = Prompts::at(dir.path().join("agent-prompts"));
        assert_eq!(p.load(Kind::Reply).unwrap().from, None);
        assert_eq!(p.text(Kind::Reply).unwrap(), REPLY);

        let path = p
            .save(Kind::Reply, "  Re #{thread_id}: {comment}\r\n\n")
            .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "Re #{thread_id}: {comment}\n"
        );
        let t = p.load(Kind::Reply).unwrap();
        assert_eq!(t.text, "Re #{thread_id}: {comment}");
        assert_eq!(t.from, Some(path));
        // The others are still kopling's own.
        assert_eq!(p.text(Kind::Comment).unwrap(), COMMENT);

        assert!(p.reset(Kind::Reply).unwrap());
        assert!(!p.reset(Kind::Reply).unwrap());
        assert_eq!(p.text(Kind::Reply).unwrap(), REPLY);
    }

    #[test]
    fn an_empty_file_is_kopling_own() {
        let dir = tempfile::tempdir().unwrap();
        let p = Prompts::at(dir.path());
        fs::write(dir.path().join("summary.md"), "\n  \n").unwrap();
        assert_eq!(p.load(Kind::Summary).unwrap().from, None);
    }
}
