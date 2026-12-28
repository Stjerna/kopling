//! Line comments kept by kopling itself, on any diff in any repo. They
//! live in one JSON file in the data folder. The canvas writes them, and
//! the desktop app sends them to agents, and keeps their answers.
//!
//! Only this crate touches the file, through [`file::JsonFile`], so the
//! server and any number of CLI runs can share it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use kopling_git::DiffLine;
use kopling_git::comments::{CommentSide, LineComment};
use serde::{Deserialize, Serialize};

pub mod context;
pub mod file;
mod filter;
pub mod prompt;
pub mod prompts;
pub mod time;

use file::JsonFile;
pub use filter::Filter;

/// One comment. A thread is a first comment and the replies to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Counts up from 1 over all repos.
    pub id: u64,
    /// The thread's first comment, for a reply.
    pub reply_to: Option<u64>,
    /// The repo's full path, as [`repo_key`] gives it.
    pub repo: PathBuf,
    /// The repo's main remote URL, if it has one.
    pub remote: Option<String>,
    /// The range it was written on, like "uncommitted changes".
    pub range: String,
    /// On uncommitted changes: HEAD's commit when it was written. Once
    /// HEAD moves, the changes were committed and the canvas hides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// Relative to the repo root.
    pub path: String,
    /// From 1, on `side`, in the diff it was written on.
    pub line: u32,
    pub side: CommentSide,
    /// The diff lines around `line` when it was written. Empty on replies.
    pub context: Vec<DiffLine>,
    pub body: String,
    /// `you` from the canvas, or the name the CLI was given.
    pub author: String,
    /// Like `2026-11-01T12:00:00Z`.
    pub created_at: String,
    /// True once `kopling comments` listed the thread. Only the CLI
    /// uses it. Kept on the first comment only.
    pub read: bool,
    /// Kept on the first comment only.
    pub resolved: bool,
    /// On a line, or on the whole change. Kept on every comment of the
    /// thread.
    #[serde(default, skip_serializing_if = "Scope::is_line")]
    pub scope: Scope,
    /// Your comment, sent to an agent: where it went, and what.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_to: Option<SentTo>,
}

/// What a thread is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// A line, at `path`, `line` and `side`.
    #[default]
    Line,
    /// The whole change: `path` is empty, `line` is 0.
    Change,
}

impl Scope {
    pub fn is_line(&self) -> bool {
        *self == Scope::Line
    }
}

/// Where a comment was sent: an agent in a terminal pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentTo {
    /// `rex` or `herdr`.
    pub host: String,
    pub pane: String,
    /// Like `claude_code`.
    pub kind: String,
    /// The agent's session, when it was known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The agent worked outside the repo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub elsewhere: bool,
    /// Like `2026-11-29T12:00:00Z`.
    pub at: String,
    /// The whole thread went with it, as the session didn't have it.
    pub whole: bool,
    /// What the agent was sent, word for word.
    pub prompt: String,
}

/// A first comment and its replies, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Thread {
    pub comments: Vec<Comment>,
}

impl Thread {
    pub fn root(&self) -> &Comment {
        &self.comments[0]
    }
}

/// A new first comment.
#[derive(Debug, Clone)]
pub struct NewComment {
    pub repo: PathBuf,
    pub remote: Option<String>,
    pub range: String,
    /// HEAD's commit, on uncommitted changes.
    pub head: Option<String>,
    pub at: LineComment,
    pub context: Vec<DiffLine>,
    pub author: String,
}

/// Who changes a thread. A change from the canvas marks it unread, so
/// the next `kopling comments` lists it. A change from the CLI does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Canvas,
    Cli,
}

/// What the file holds.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Data {
    next_id: u64,
    comments: Vec<Comment>,
}

impl Data {
    fn take_id(&mut self) -> u64 {
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn get(&self, id: u64) -> Result<&Comment> {
        match self.comments.iter().find(|c| c.id == id) {
            Some(c) => Ok(c),
            None => bail!("there is no comment #{id}"),
        }
    }

    /// The first comment of the thread `id` is in.
    fn root_mut(&mut self, id: u64) -> Result<&mut Comment> {
        let root = self.get(id)?.reply_to.unwrap_or(id);
        Ok(self
            .comments
            .iter_mut()
            .find(|c| c.id == root)
            .expect("a reply's thread exists"))
    }

    fn threads(&self) -> Vec<Thread> {
        let mut threads: Vec<Thread> = self
            .comments
            .iter()
            .filter(|c| c.reply_to.is_none())
            .map(|c| Thread {
                comments: vec![c.clone()],
            })
            .collect();
        for reply in self.comments.iter().filter(|c| c.reply_to.is_some()) {
            if let Some(t) = threads
                .iter_mut()
                .find(|t| Some(t.root().id) == reply.reply_to)
            {
                t.comments.push(reply.clone());
            }
        }
        threads
    }
}

/// The comments file.
#[derive(Debug, Clone)]
pub struct Store {
    file: JsonFile,
}

impl Store {
    /// `comments.json` in the data folder.
    pub fn open() -> Result<Self> {
        let dir = kopling_dirs::data_dir().context("could not find a data folder")?;
        Ok(Self::at(dir.join("comments.json")))
    }

    /// A comments file at `path`, for tests.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            file: JsonFile::new(path),
        }
    }

    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// When the file last changed, to notice new comments. `None` before
    /// the first comment.
    pub fn modified(&self) -> Option<SystemTime> {
        self.file.modified()
    }

    /// The threads `filter` picks, oldest first. Marks nothing.
    pub fn list(&self, filter: &Filter) -> Result<Vec<Thread>> {
        let filter = filter.compile()?;
        let data = self.read()?;
        Ok(data
            .threads()
            .into_iter()
            .filter(|t| filter.matches(t))
            .collect())
    }

    /// The thread comment `id` is in. Marks nothing.
    pub fn thread(&self, id: u64) -> Result<Thread> {
        let data = self.read()?;
        let root = data.get(id)?.reply_to.unwrap_or(id);
        data.threads()
            .into_iter()
            .find(|t| t.root().id == root)
            .with_context(|| format!("there is no thread #{root}"))
    }

    /// Like [`list`](Self::list), and marks the threads read under the
    /// same lock, so two runs never both get the same unread thread.
    pub fn take(&self, filter: &Filter) -> Result<Vec<Thread>> {
        let filter = filter.compile()?;
        self.change(|data| {
            let threads: Vec<Thread> = data
                .threads()
                .into_iter()
                .filter(|t| filter.matches(t))
                .collect();
            for t in &threads {
                data.root_mut(t.root().id)?.read = true;
            }
            Ok(threads)
        })
    }

    /// Adds a first comment, unread.
    pub fn add(&self, new: NewComment) -> Result<Comment> {
        self.add_sent(new, Scope::Line, None)
    }

    /// Adds a first comment, on a line or the whole change, and where it
    /// was sent.
    pub fn add_sent(
        &self,
        new: NewComment,
        scope: Scope,
        sent_to: Option<SentTo>,
    ) -> Result<Comment> {
        let repo = repo_key(&new.repo);
        self.change(|data| {
            let comment = Comment {
                id: data.take_id(),
                reply_to: None,
                repo,
                remote: new.remote,
                range: new.range,
                head: new.head,
                path: new.at.path,
                line: new.at.line,
                side: new.at.side,
                context: new.context,
                body: new.at.body,
                author: new.author,
                created_at: time::now(),
                read: false,
                resolved: false,
                scope,
                sent_to,
            };
            data.comments.push(comment.clone());
            Ok(comment)
        })
    }

    /// Answers the thread comment `to` is in.
    pub fn reply(&self, to: u64, author: &str, body: &str, source: Source) -> Result<Comment> {
        self.add_reply(to, author, body, source, None)
    }

    /// Answers the thread comment `to` is in, with your answer sent to an
    /// agent.
    pub fn reply_to_agent(
        &self,
        to: u64,
        author: &str,
        body: &str,
        sent_to: SentTo,
    ) -> Result<Comment> {
        self.add_reply(to, author, body, Source::Canvas, Some(sent_to))
    }

    fn add_reply(
        &self,
        to: u64,
        author: &str,
        body: &str,
        source: Source,
        sent_to: Option<SentTo>,
    ) -> Result<Comment> {
        self.change(|data| {
            let id = data.take_id();
            let root = data.root_mut(to)?;
            if source == Source::Canvas {
                root.read = false;
            }
            let comment = Comment {
                id,
                reply_to: Some(root.id),
                context: Vec::new(),
                body: body.to_string(),
                author: author.to_string(),
                created_at: time::now(),
                read: false,
                resolved: false,
                sent_to,
                ..root.clone()
            };
            data.comments.push(comment.clone());
            Ok(comment)
        })
    }

    /// Changes a comment's text, and marks its thread unread.
    pub fn edit(&self, id: u64, body: &str) -> Result<Comment> {
        self.change(|data| {
            data.root_mut(id)?.read = false;
            let comment = data
                .comments
                .iter_mut()
                .find(|c| c.id == id)
                .expect("found above");
            comment.body = body.to_string();
            Ok(comment.clone())
        })
    }

    /// Deletes a comment. On a first comment, deletes the whole thread.
    pub fn delete(&self, id: u64) -> Result<()> {
        self.change(|data| {
            data.get(id)?;
            data.comments
                .retain(|c| c.id != id && c.reply_to != Some(id));
            Ok(())
        })
    }

    /// Deletes every thread in a repo inside `dir`, like the tutorial's
    /// demo repos.
    pub fn delete_under(&self, dir: &Path) -> Result<()> {
        let dir = repo_key(dir);
        let under = |c: &Comment| c.repo.starts_with(&dir);
        if !self.read()?.comments.iter().any(under) {
            return Ok(());
        }
        self.change(|data| {
            data.comments.retain(|c| !under(c));
            Ok(())
        })
    }

    /// Resolves the thread comment `id` is in, or opens it again. From
    /// the canvas, opening it again marks it unread.
    pub fn resolve(&self, id: u64, resolved: bool, source: Source) -> Result<()> {
        self.change(|data| {
            let root = data.root_mut(id)?;
            root.resolved = resolved;
            if !resolved && source == Source::Canvas {
                root.read = false;
            }
            Ok(())
        })
    }

    fn read(&self) -> Result<Data> {
        self.file.read()
    }

    fn change<T>(&self, f: impl FnOnce(&mut Data) -> Result<T>) -> Result<T> {
        self.file.change(f)
    }
}

/// How the store names a repo: its full path, with links resolved, so
/// `.` and `/home/me/repo` are the same repo.
pub fn repo_key(repo: &Path) -> PathBuf {
    fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf())
}
