//! The summary of a change: what the agent says it did, and which files
//! to look at and why. One summary per repo and range, in one JSON file
//! in the data folder.
//!
//! The CLI and the MCP server both write the same [`Input`], so the
//! canvas never needs to know who wrote it. `ask` is what the desktop
//! app sends an agent to ask for one.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use kopling_comments::file::JsonFile;
use kopling_comments::{repo_key, time};
use kopling_git::DiffRange;
use serde::{Deserialize, Serialize};

pub mod ask;
mod check;
mod diff;
mod links;
mod location;

pub use check::{Problem, Severity, check, report};
pub use diff::diff_hash;
pub use links::{Link, links};
pub use location::{Lines, Location, clean_path};

/// Old summaries kept per repo and range.
const HISTORY: usize = 20;

/// How strongly a file is flagged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Worth a look.
    #[default]
    Look,
    /// The reviewer must check it.
    Must,
}

/// A file the reviewer should look at, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flag {
    /// Relative to the repo root.
    pub path: String,
    #[serde(default)]
    pub line: Option<u32>,
    pub reason: String,
    #[serde(default)]
    pub level: Level,
}

/// A file in a step: all of it, or some lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepFile {
    /// Relative to the repo root.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Lines>,
}

/// A short note the agent pins to one line of a step's diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "GivenNote", into = "GivenNote")]
pub struct Note {
    /// Relative to the repo root.
    pub path: String,
    /// From 1. In the new file, or in the old one when `old`.
    pub line: u32,
    /// On a removed line.
    pub old: bool,
    /// At most 180 characters. Markdown `code` is allowed.
    pub text: String,
    /// The line's text when the note was saved, so the note can find its
    /// line again once the diff moves on. kopling fills it in.
    pub code: Option<String>,
}

/// How a writer may give a note's line: `{"at": "src/a.rs:42"}`.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct GivenNote {
    at: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    old: bool,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

impl TryFrom<GivenNote> for Note {
    type Error = String;

    fn try_from(note: GivenNote) -> Result<Note, String> {
        let at = Location::parse(&note.at);
        let line = match at.lines {
            Some(l) if l.start == l.end => l.start,
            _ => {
                return Err(format!(
                    "a note's \"at\" is one line, like \"src/a.rs:42\", not {at:?}",
                    at = note.at,
                ));
            }
        };
        Ok(Note {
            path: at.path,
            line,
            old: note.old,
            text: note.text,
            code: note.code,
        })
    }
}

impl From<Note> for GivenNote {
    fn from(note: Note) -> GivenNote {
        GivenNote {
            at: format!("{}:{}", note.path, note.line),
            old: note.old,
            text: note.text,
            code: note.code,
        }
    }
}

/// How a writer may give a step's file: `"src/a.rs:40-60"`, or
/// `{"path": "src/a.rs", "lines": "40-60"}`.
#[derive(Deserialize)]
#[serde(untagged)]
enum GivenFile {
    Text(String),
    Full {
        path: String,
        #[serde(default)]
        lines: Option<GivenLines>,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum GivenLines {
    Text(String),
    One(u32),
    Both(Lines),
}

impl<'de> Deserialize<'de> for StepFile {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        use serde::de::Error;
        Ok(match GivenFile::deserialize(d)? {
            GivenFile::Text(text) => {
                let at = Location::parse(&text);
                StepFile {
                    path: at.path,
                    lines: at.lines,
                }
            }
            GivenFile::Full { path, lines } => {
                StepFile {
                    path,
                    lines: match lines {
                        None => None,
                        Some(GivenLines::Both(l)) => Some(l),
                        Some(GivenLines::One(n)) => Some(
                            Lines::parse(&n.to_string())
                                .ok_or_else(|| D::Error::custom("lines start at 1"))?,
                        ),
                        Some(GivenLines::Text(t)) => Some(Lines::parse(&t).ok_or_else(|| {
                            D::Error::custom(format!("lines like 40-60, not {t:?}"))
                        })?),
                    },
                }
            }
        })
    }
}

/// One step of a change, in the order a reviewer should read them: a
/// short title, one line on why, and its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub title: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub files: Vec<StepFile>,
    /// Notes on the lines that matter, in reading order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
}

/// A saved step. Summaries from November 2026's walkthrough have steps
/// with a markdown `body`: its first line is the step's why.
#[derive(Deserialize)]
struct SavedStep {
    title: String,
    #[serde(default)]
    why: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    files: Vec<StepFile>,
    #[serde(default)]
    notes: Vec<Note>,
}

fn saved_steps<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Step>, D::Error> {
    let saved = Vec::<SavedStep>::deserialize(d)?;
    Ok(saved
        .into_iter()
        .map(|s| Step {
            why: if s.why.is_empty() {
                s.body.lines().next().unwrap_or("").to_string()
            } else {
                s.why
            },
            title: s.title,
            files: s.files,
            notes: s.notes,
        })
        .collect())
}

/// What a writer gives: the CLI's `--json`, or the MCP server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    /// Markdown. Links like `[state.rs](src/state.rs#L42)` link to files.
    pub body: String,
    pub flags: Vec<Flag>,
    /// The change in steps, in reading order. None for a small change.
    pub steps: Vec<Step>,
}

/// A saved summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    /// The repo's full path, as [`repo_key`] gives it.
    pub repo: PathBuf,
    /// The range it was written for, like "uncommitted changes".
    pub range: String,
    /// [`diff_hash`] of the diff it was written for.
    pub diff: String,
    /// On uncommitted changes: HEAD's commit when it was written. Once
    /// HEAD moves, the changes were committed and it is no longer shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// `agent`, or the name the CLI was given.
    pub author: String,
    /// Like `2026-11-06T12:00:00Z`.
    pub created_at: String,
    pub body: String,
    pub flags: Vec<Flag>,
    /// Saved before steps came: none.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "saved_steps"
    )]
    pub steps: Vec<Step>,
}

impl Summary {
    /// Whether the diff changed since it was written.
    pub fn out_of_date(&self, diff: &str) -> bool {
        self.diff != diff
    }

    /// Every file it names: in links, flags and steps. Sorted.
    pub fn mentioned(&self) -> Vec<String> {
        let mut paths: Vec<String> = links(&self.body)
            .into_iter()
            .map(|l| l.path)
            .chain(self.flags.iter().map(|f| f.path.clone()))
            .chain(
                self.steps
                    .iter()
                    .flat_map(|s| s.files.iter().map(|f| f.path.clone())),
            )
            .chain(
                self.steps
                    .iter()
                    .flat_map(|s| s.notes.iter().map(|n| n.path.clone())),
            )
            .collect();
        paths.sort();
        paths.dedup();
        paths
    }

    /// The paths in `changed` it never names, in their order.
    pub fn not_mentioned<'a>(&self, changed: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mentioned = self.mentioned();
        changed
            .into_iter()
            .filter(|p| mentioned.binary_search_by(|m| m.as_str().cmp(p)).is_err())
            .map(str::to_string)
            .collect()
    }
}

/// A summary as a reader sees it: with whether it is out of date, and
/// the changed files it never names.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    #[serde(flatten)]
    pub summary: Summary,
    pub out_of_date: bool,
    pub not_mentioned: Vec<String>,
}

impl View {
    /// `diff` is [`diff_hash`] of the changes now; `changed`, their paths.
    pub fn new<'a>(
        summary: Summary,
        diff: &str,
        changed: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        Self {
            out_of_date: summary.out_of_date(diff),
            not_mentioned: summary.not_mentioned(changed),
            summary,
        }
    }
}

/// The change a summary is of: a repo and range, read now.
#[derive(Debug, Clone)]
pub struct Change {
    pub key: Key,
    /// [`diff_hash`] of the changes now.
    pub diff: String,
    /// The changed files, relative to the repo root.
    pub changed: Vec<String>,
    /// The changes, file by file.
    pub files: Vec<kopling_git::FileChange>,
}

impl Change {
    /// The changes in the repo `path` is in. Fails on a bad range.
    pub fn read(path: &Path, range: &DiffRange) -> Result<Self> {
        let repo = kopling_git::open_repo(path)?;
        let root = kopling_git::repo_root(&repo)?;
        let changes = kopling_git::changes(&repo, range)
            .with_context(|| format!("bad range for {}", root.display()))?;
        let diff = diff_hash(&changes.files);
        Ok(Self {
            key: Key::read(&repo, range)?,
            diff,
            changed: changes
                .files
                .iter()
                .map(|f| f.path().to_string_lossy().into_owned())
                .collect(),
            files: changes.files,
        })
    }

    pub fn writer(&self, author: impl Into<String>) -> Writer {
        Writer {
            author: author.into(),
            diff: self.diff.clone(),
        }
    }

    pub fn view(&self, summary: Summary) -> View {
        View::new(summary, &self.diff, self.changed.iter().map(String::as_str))
    }

    /// The paths that have no changes here, likely typos.
    pub fn unchanged<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
        paths
            .into_iter()
            .filter(|p| !self.changed.iter().any(|c| c == p))
            .collect()
    }

    /// Keeps the text of each note's line in `steps`, as the diff shows
    /// it now, so the note can find its line once the diff moves on. A
    /// note whose line isn't in the diff keeps none.
    pub fn anchor_notes(&self, steps: &mut [Step]) {
        for note in steps.iter_mut().flat_map(|s| &mut s.notes) {
            let path = clean_path(&self.key.repo, &note.path).unwrap_or_else(|_| note.path.clone());
            note.code = check::line_text(&self.files, &path, note.line, note.old);
        }
    }

    /// What `flags` and `steps` name that doesn't fit these changes.
    pub fn check(&self, flags: &[Flag], steps: &[Step]) -> Vec<Problem> {
        check(flags, steps, &self.files, &self.key.range)
    }
}

/// Which summary: a repo and a range, and on uncommitted changes the
/// commit they are on.
#[derive(Debug, Clone)]
pub struct Key {
    pub repo: PathBuf,
    pub range: String,
    /// HEAD's commit, on uncommitted changes. A summary written on
    /// another one is of changes since committed, so it doesn't match.
    pub head: Option<String>,
}

impl Key {
    pub fn new(repo: &Path, range: impl Into<String>) -> Self {
        Self {
            repo: repo_key(repo),
            range: range.into(),
            head: None,
        }
    }

    /// The key of `range` in `repo` now: with HEAD on uncommitted changes.
    pub fn read(repo: &git2::Repository, range: &DiffRange) -> Result<Self> {
        let mut key = Self::new(&kopling_git::repo_root(repo)?, range.label());
        if *range == DiffRange::Uncommitted {
            key.head = kopling_git::head_id(repo)?;
        }
        Ok(key)
    }

    /// The same repo and range, whatever the commit.
    fn same_place(&self, s: &Summary) -> bool {
        s.repo == self.repo && s.range == self.range
    }

    /// One saved before kopling kept HEAD matches any commit.
    fn matches(&self, s: &Summary) -> bool {
        self.same_place(s) && (self.head.is_none() || s.head.is_none() || s.head == self.head)
    }
}

/// Who writes, and for which diff.
#[derive(Debug, Clone)]
pub struct Writer {
    pub author: String,
    /// [`diff_hash`] of the diff now.
    pub diff: String,
}

/// What the file holds.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Data {
    summaries: Vec<Summary>,
    /// Replaced and cleared ones, oldest first.
    history: Vec<Summary>,
}

impl Data {
    fn position(&self, key: &Key) -> Option<usize> {
        self.summaries.iter().position(|s| key.matches(s))
    }

    /// Moves the current one to the history, keeping the newest few.
    /// Ones left from earlier commits go too.
    fn retire(&mut self, key: &Key) -> Option<Summary> {
        let old = self.position(key).map(|at| self.summaries.remove(at));
        let (earlier, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.summaries)
            .into_iter()
            .partition(|s| key.same_place(s));
        self.summaries = kept;
        self.history.extend(earlier);
        self.history.extend(old.clone());
        let kept = self.history.iter().filter(|s| key.same_place(s)).count();
        let mut drop = kept.saturating_sub(HISTORY);
        self.history.retain(|s| {
            let gone = drop > 0 && key.same_place(s);
            drop -= usize::from(gone);
            !gone
        });
        old
    }

    /// The current one, or a new empty one.
    fn current(&mut self, key: &Key, writer: &Writer) -> &mut Summary {
        let at = match self.position(key) {
            Some(at) => at,
            None => {
                self.summaries
                    .push(new_summary(key, writer, Input::default()));
                self.summaries.len() - 1
            }
        };
        &mut self.summaries[at]
    }
}

fn new_summary(key: &Key, writer: &Writer, input: Input) -> Summary {
    Summary {
        repo: key.repo.clone(),
        range: key.range.clone(),
        diff: writer.diff.clone(),
        head: key.head.clone(),
        author: writer.author.clone(),
        created_at: time::now(),
        body: input.body,
        flags: input.flags,
        steps: input.steps,
    }
}

/// The summaries file.
#[derive(Debug, Clone)]
pub struct Store {
    file: JsonFile,
}

impl Store {
    /// `summaries.json` in the data folder.
    pub fn open() -> Result<Self> {
        let dir = kopling_dirs::data_dir().context("could not find a data folder")?;
        Ok(Self::at(dir.join("summaries.json")))
    }

    /// A summaries file at `path`, for tests.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            file: JsonFile::new(path),
        }
    }

    /// When the file last changed, to notice new summaries.
    pub fn modified(&self) -> Option<SystemTime> {
        self.file.modified()
    }

    pub fn get(&self, key: &Key) -> Result<Option<Summary>> {
        let data: Data = self.file.read()?;
        Ok(data.summaries.into_iter().find(|s| key.matches(s)))
    }

    /// Every current summary, in every repo.
    pub fn all(&self) -> Result<Vec<Summary>> {
        let data: Data = self.file.read()?;
        Ok(data.summaries)
    }

    /// Replaced and cleared summaries, oldest first.
    pub fn history(&self, key: &Key) -> Result<Vec<Summary>> {
        let data: Data = self.file.read()?;
        Ok(data
            .history
            .into_iter()
            .filter(|s| key.matches(s))
            .collect())
    }

    /// Saves a new summary. The old one goes to the history. Paths are
    /// made relative to the repo, and fail if they are outside it.
    pub fn set(&self, key: &Key, writer: &Writer, input: Input) -> Result<Summary> {
        let input = clean_input(&key.repo, input)?;
        self.file.change(|data: &mut Data| {
            data.retire(key);
            let summary = new_summary(key, writer, input);
            data.summaries.push(summary.clone());
            Ok(summary)
        })
    }

    /// Flags a file, replacing a flag on the same place. Starts an
    /// empty summary if there is none.
    pub fn flag(&self, key: &Key, writer: &Writer, mut flag: Flag) -> Result<Summary> {
        flag.path = clean_path(&key.repo, &flag.path)?;
        self.file.change(|data: &mut Data| {
            let summary = data.current(key, writer);
            match summary
                .flags
                .iter_mut()
                .find(|f| f.path == flag.path && f.line == flag.line)
            {
                Some(old) => *old = flag,
                None => summary.flags.push(flag),
            }
            Ok(summary.clone())
        })
    }

    /// Removes the summary, to the history. Returns it, if there was one.
    pub fn clear(&self, key: &Key) -> Result<Option<Summary>> {
        if self.get(key)?.is_none() {
            return Ok(None);
        }
        self.file.change(|data: &mut Data| Ok(data.retire(key)))
    }

    /// Deletes every summary in a repo inside `dir`, history too, like
    /// the tutorial's demo repos.
    pub fn delete_under(&self, dir: &Path) -> Result<()> {
        let dir = repo_key(dir);
        let under = |s: &Summary| s.repo.starts_with(&dir);
        let data: Data = self.file.read()?;
        if !data.summaries.iter().chain(&data.history).any(under) {
            return Ok(());
        }
        self.file.change(|data: &mut Data| {
            data.summaries.retain(|s| !under(s));
            data.history.retain(|s| !under(s));
            Ok(())
        })
    }
}

fn clean_input(repo: &Path, mut input: Input) -> Result<Input> {
    for flag in &mut input.flags {
        flag.path = clean_path(repo, &flag.path)?;
    }
    for step in &mut input.steps {
        if step.title.trim().is_empty() {
            bail!("each step needs a title");
        }
        for file in &mut step.files {
            file.path = clean_path(repo, &file.path)?;
        }
        for note in &mut step.notes {
            note.path = clean_path(repo, &note.path)?;
        }
    }
    Ok(input)
}
