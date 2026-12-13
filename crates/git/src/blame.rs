//! Who last changed each line of a file: git blame, for the Diff view's blame column.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use git2::{BlameOptions, ErrorCode, Oid, Repository};
use serde::Serialize;

use crate::DiffRange;

/// The commit that last changed a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlameCommit {
    pub id: String,
    /// The first 7 characters of `id`.
    pub short: String,
    pub author: String,
    /// Seconds since the Unix epoch: the author's time.
    pub time: i64,
    /// The commit message's first line.
    pub summary: String,
}

/// The file's lines, in runs of lines that the same commit last changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlameRun {
    /// The first line, from 1.
    pub start: u32,
    /// How many lines.
    pub lines: u32,
    /// Index into `Blame::commits`. None: not committed yet.
    pub commit: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Blame {
    /// Each commit once, in the order first seen.
    pub commits: Vec<BlameCommit>,
    /// In line order, covering every line of the file.
    pub runs: Vec<BlameRun>,
}

/// Blames `path` (relative to the repo root) as it is at the end of
/// `range`, or at the end of commit `step` when given.
pub fn blame(
    repo: &Repository,
    range: &DiffRange,
    step: Option<&str>,
    path: &Path,
) -> Result<Blame> {
    // The file on disk is the content only for uncommitted changes with no step.
    let worktree = step.is_none() && matches!(range, DiffRange::Uncommitted);
    let tip = match step {
        Some(id) => Some(Oid::from_str(id).with_context(|| format!("unknown commit: {id}"))?),
        None => match range {
            DiffRange::Uncommitted | DiffRange::LastCommits { .. } | DiffRange::Branch { .. } => {
                crate::head_commit_id(repo)?
            }
            DiffRange::Refs { to, .. } => Some(crate::resolve_commit(repo, to)?),
        },
    };
    let Some(tip) = tip else {
        if !worktree {
            bail!("the repository has no commits yet");
        }
        return Ok(all_uncommitted(&disk_file(repo, path)?));
    };

    let mut opts = BlameOptions::new();
    opts.newest_commit(tip);
    let committed = repo.blame_file(path, Some(&mut opts));
    let base = match committed {
        Ok(base) => base,
        Err(e) if e.code() == ErrorCode::NotFound && worktree => {
            // A new file that no commit has, so every line is uncommitted.
            return Ok(all_uncommitted(&disk_file(repo, path)?));
        }
        Err(e) => {
            return Err(e).with_context(|| format!("blaming {}", path.display()));
        }
    };

    // Uncommitted changes: blame the file as it is on disk, so lines that
    // no commit has get a zero oid.
    let disk_blame;
    let blamed = if worktree {
        let bytes = disk_file(repo, path)?;
        disk_blame = base.blame_buffer(&bytes)?;
        &disk_blame
    } else {
        &base
    };

    let mut out = Blame::default();
    let mut seen: HashMap<Oid, usize> = HashMap::new();
    for hunk in blamed.iter() {
        let commit = commit_index(repo, &mut out, &mut seen, hunk.final_commit_id())?;
        let run = BlameRun {
            start: hunk.final_start_line() as u32,
            lines: hunk.lines_in_hunk() as u32,
            commit,
        };
        match out.runs.last_mut() {
            // Neighbouring hunks from the same commit are one run.
            Some(last) if last.commit == commit && last.start + last.lines == run.start => {
                last.lines += run.lines;
            }
            _ => out.runs.push(run),
        }
    }
    Ok(out)
}

/// The index of `oid` in `out.commits`, adding it the first time it is seen.
/// A zero oid is no commit: the line is not committed yet.
fn commit_index(
    repo: &Repository,
    out: &mut Blame,
    seen: &mut HashMap<Oid, usize>,
    oid: Oid,
) -> Result<Option<usize>> {
    if oid.is_zero() {
        return Ok(None);
    }
    if let Some(idx) = seen.get(&oid) {
        return Ok(Some(*idx));
    }
    let commit = repo
        .find_commit(oid)
        .with_context(|| format!("blame names unknown commit {oid}"))?;
    let id = commit.id().to_string();
    out.commits.push(BlameCommit {
        short: id[..7].to_string(),
        author: String::from_utf8_lossy(commit.author().name_bytes()).into_owned(),
        time: commit.author().when().seconds(),
        summary: String::from_utf8_lossy(commit.summary_bytes().unwrap_or_default()).into_owned(),
        id,
    });
    let idx = out.commits.len() - 1;
    seen.insert(oid, idx);
    Ok(Some(idx))
}

/// A file whose every line has no commit: the whole file is uncommitted.
fn all_uncommitted(bytes: &[u8]) -> Blame {
    let mut blame = Blame::default();
    let lines = count_lines(bytes);
    if lines > 0 {
        blame.runs.push(BlameRun {
            start: 1,
            lines,
            commit: None,
        });
    }
    blame
}

fn count_lines(bytes: &[u8]) -> u32 {
    let lines = bytes.iter().filter(|b| **b == b'\n').count() as u32;
    if bytes.last().is_some_and(|b| *b != b'\n') {
        lines + 1
    } else {
        lines
    }
}

fn disk_file(repo: &Repository, path: &Path) -> Result<Vec<u8>> {
    let full = crate::repo_root(repo)?.join(path);
    std::fs::read(&full).with_context(|| format!("no file at {}", full.display()))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use git2::Repository;
    use kopling_test_support::{commit_all, git, write};
    use tempfile::TempDir;

    use super::{BlameRun, blame};
    use crate::DiffRange;

    fn setup() -> (TempDir, Repository) {
        let dir = TempDir::new().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        (dir, repo)
    }

    #[test]
    fn lines_point_at_the_commit_that_last_changed_them() {
        let (dir, repo) = setup();
        write(dir.path(), "a.txt", "one\ntwo\nthree\n");
        commit_all(&repo, "first");
        write(dir.path(), "a.txt", "one\nTWO\nthree\n");
        commit_all(&repo, "second");

        let b = blame(
            &repo,
            &DiffRange::LastCommits { n: 1 },
            None,
            Path::new("a.txt"),
        )
        .unwrap();
        assert_eq!(
            b.runs,
            [
                BlameRun {
                    start: 1,
                    lines: 1,
                    commit: Some(0)
                },
                BlameRun {
                    start: 2,
                    lines: 1,
                    commit: Some(1)
                },
                BlameRun {
                    start: 3,
                    lines: 1,
                    commit: Some(0)
                },
            ]
        );
        assert_eq!(b.commits.len(), 2);
        assert_eq!(b.commits[0].summary, "first");
        assert_eq!(b.commits[1].summary, "second");
        for c in &b.commits {
            assert_eq!(c.short, c.id[..7]);
            assert_eq!(c.short.len(), 7);
            assert_eq!(c.author, "Test");
        }
    }

    #[test]
    fn uncommitted_lines_have_no_commit() {
        let (dir, repo) = setup();
        write(dir.path(), "a.txt", "a\nb\n");
        commit_all(&repo, "first");
        write(dir.path(), "a.txt", "a\nb\nc\n");

        let b = blame(&repo, &DiffRange::Uncommitted, None, Path::new("a.txt")).unwrap();
        assert_eq!(
            b.runs,
            [
                BlameRun {
                    start: 1,
                    lines: 2,
                    commit: Some(0)
                },
                BlameRun {
                    start: 3,
                    lines: 1,
                    commit: None
                },
            ]
        );
        assert_eq!(b.commits.len(), 1);
        assert_eq!(b.commits[0].summary, "first");
    }

    #[test]
    fn a_new_untracked_file_is_all_uncommitted() {
        let (dir, repo) = setup();
        write(dir.path(), "other.txt", "o\n");
        commit_all(&repo, "first");
        write(dir.path(), "new.txt", "x\ny\n");

        let b = blame(&repo, &DiffRange::Uncommitted, None, Path::new("new.txt")).unwrap();
        assert_eq!(
            b.runs,
            [BlameRun {
                start: 1,
                lines: 2,
                commit: None
            }]
        );
        assert!(b.commits.is_empty());
    }

    #[test]
    fn a_step_blames_the_file_at_that_commit() {
        let (dir, repo) = setup();
        write(dir.path(), "a.txt", "one\ntwo\nthree\n");
        commit_all(&repo, "first");
        let first = repo
            .head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .id()
            .to_string();
        write(dir.path(), "a.txt", "one\nTWO\nthree\n");
        commit_all(&repo, "second");

        let b = blame(
            &repo,
            &DiffRange::LastCommits { n: 1 },
            Some(&first),
            Path::new("a.txt"),
        )
        .unwrap();
        assert_eq!(
            b.runs,
            [BlameRun {
                start: 1,
                lines: 3,
                commit: Some(0)
            }]
        );
        assert_eq!(b.commits.len(), 1);
        assert_eq!(b.commits[0].id, first);
        assert_eq!(b.commits[0].summary, "first");
    }

    #[test]
    fn refs_blame_the_to_side() {
        let (dir, repo) = setup();
        write(dir.path(), "a.txt", "one\ntwo\nthree\n");
        commit_all(&repo, "first");
        git(dir.path(), &["tag", "v1"]);
        write(dir.path(), "a.txt", "one\nTWO\nthree\n");
        commit_all(&repo, "second");

        let range = DiffRange::Refs {
            from: "v1".into(),
            to: "v1".into(),
        };
        let b = blame(&repo, &range, None, Path::new("a.txt")).unwrap();
        assert_eq!(
            b.runs,
            [BlameRun {
                start: 1,
                lines: 3,
                commit: Some(0)
            }]
        );
        assert_eq!(b.commits[0].summary, "first");
    }
}
