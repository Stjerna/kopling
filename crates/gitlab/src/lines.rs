//! Where a line comment goes in GitLab's terms. GitLab wants both line
//! numbers for a line the change left as it was, and the file's old and
//! new paths. kopling's comments have one side and one number, so this
//! works out the rest from the diff.

use anyhow::{Context, Result};
use git2::{DiffFindOptions, DiffOptions, Oid, Repository};
use kopling_git::comments::CommentSide;

/// A line in a merge request's diff, as GitLab's `position` takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spot {
    pub old_path: String,
    pub new_path: String,
    /// `None` on an added line.
    pub old_line: Option<u32>,
    /// `None` on a removed line.
    pub new_line: Option<u32>,
}

/// Line `line` on `side` of `path`, in the diff from `base` to `head`.
pub(crate) fn spot(
    repo: &Repository,
    base: &str,
    head: &str,
    path: &str,
    side: CommentSide,
    line: u32,
) -> Result<Spot> {
    let tree = |sha: &str| -> Result<git2::Tree<'_>> {
        let id = Oid::from_str(sha)?;
        Ok(repo
            .find_commit(id)
            .with_context(|| format!("commit {sha} is not here. Open the merge request again."))?
            .tree()?)
    };
    let (old, new) = (tree(base)?, tree(head)?);
    let mut diff = repo.diff_tree_to_tree(Some(&old), Some(&new), Some(&mut DiffOptions::new()))?;
    diff.find_similar(Some(DiffFindOptions::new().renames(true)))?;
    for i in 0..diff.deltas().len() {
        let Some(delta) = diff.get_delta(i) else {
            continue;
        };
        let name = |f: git2::DiffFile| f.path().map(|p| p.to_string_lossy().into_owned());
        let (old_path, new_path) = (name(delta.old_file()), name(delta.new_file()));
        let ours = match side {
            CommentSide::New => new_path.as_deref() == Some(path),
            CommentSide::Old => old_path.as_deref() == Some(path),
        };
        if !ours {
            continue;
        }
        let old_path = old_path.or(new_path.clone()).unwrap_or_default();
        let new_path = new_path.unwrap_or_else(|| old_path.clone());
        let patch = git2::Patch::from_diff(&diff, i)?.context("the file has no diff")?;
        let mut hunks = Vec::new();
        for h in 0..patch.num_hunks() {
            let mut lines = Vec::new();
            for l in 0..patch.num_lines_in_hunk(h)? {
                let line = patch.line_in_hunk(h, l)?;
                lines.push((line.origin(), line.old_lineno(), line.new_lineno()));
            }
            hunks.push(lines);
        }
        let (old_line, new_line) = pair(&hunks, side, line);
        return Ok(Spot {
            old_path,
            new_path,
            old_line,
            new_line,
        });
    }
    // Not in the diff: GitLab takes lines of unchanged files too, as both.
    Ok(Spot {
        old_path: path.to_string(),
        new_path: path.to_string(),
        old_line: Some(line),
        new_line: Some(line),
    })
}

/// One diff line: its origin (`+`, `-`, ` `) and its old and new numbers.
type Line = (char, Option<u32>, Option<u32>);

/// The old and new numbers of line `line` on `side`, by the hunks of the
/// file's diff. A line outside them moved by the lines added and removed
/// before it.
fn pair(hunks: &[Vec<Line>], side: CommentSide, line: u32) -> (Option<u32>, Option<u32>) {
    // New number minus old, after the hunks seen so far.
    let mut shift: i64 = 0;
    for hunk in hunks {
        for &(origin, old, new) in hunk {
            let here = match side {
                CommentSide::New => new,
                CommentSide::Old => old,
            };
            if here == Some(line) {
                return match origin {
                    '+' => (None, new),
                    '-' => (old, None),
                    _ => (old, new),
                };
            }
            // Past it, outside a change: it sits before this hunk.
            if here.is_some_and(|h| h > line) {
                return around(side, line, shift);
            }
            if let (Some(o), Some(n)) = (old, new) {
                shift = n as i64 - o as i64;
            } else if origin == '+' {
                shift += 1;
            } else if origin == '-' {
                shift -= 1;
            }
        }
    }
    around(side, line, shift)
}

/// Line `line` on `side`, outside a change, with new numbers `shift`
/// past old ones.
fn around(side: CommentSide, line: u32, shift: i64) -> (Option<u32>, Option<u32>) {
    let line = line as i64;
    let (old, new) = match side {
        CommentSide::New => (line - shift, line),
        CommentSide::Old => (line, line + shift),
    };
    let n = |v: i64| u32::try_from(v).ok().filter(|v| *v > 0);
    (n(old), n(new))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Old lines 1-6, new lines 1-6: line 2 removed, two added after 3.
    fn hunks() -> Vec<Vec<Line>> {
        vec![vec![
            (' ', Some(1), Some(1)),
            ('-', Some(2), None),
            (' ', Some(3), Some(2)),
            ('+', None, Some(3)),
            ('+', None, Some(4)),
            (' ', Some(4), Some(5)),
        ]]
    }

    #[test]
    fn a_changed_line_has_one_number() {
        assert_eq!(pair(&hunks(), CommentSide::New, 3), (None, Some(3)));
        assert_eq!(pair(&hunks(), CommentSide::Old, 2), (Some(2), None));
    }

    #[test]
    fn a_line_left_as_it_was_has_both() {
        assert_eq!(pair(&hunks(), CommentSide::New, 2), (Some(3), Some(2)));
        assert_eq!(pair(&hunks(), CommentSide::New, 5), (Some(4), Some(5)));
        assert_eq!(pair(&hunks(), CommentSide::Old, 4), (Some(4), Some(5)));
    }

    #[test]
    fn a_line_past_the_hunks_moves_by_what_changed() {
        assert_eq!(pair(&hunks(), CommentSide::New, 10), (Some(9), Some(10)));
        assert_eq!(pair(&hunks(), CommentSide::Old, 9), (Some(9), Some(10)));
    }

    #[test]
    fn a_line_before_a_hunk_keeps_its_number() {
        let later = vec![vec![(' ', Some(20), Some(20)), ('+', None, Some(21))]];
        assert_eq!(pair(&later, CommentSide::New, 5), (Some(5), Some(5)));
    }

    #[test]
    fn works_on_a_real_diff() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("t", "t@example.com").unwrap();
        let commit = |text: &str, parent: Option<&git2::Commit>| {
            std::fs::write(dir.path().join("a.txt"), text).unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(std::path::Path::new("a.txt")).unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let parents: Vec<&git2::Commit> = parent.into_iter().collect();
            repo.commit(Some("HEAD"), &sig, &sig, "c", &tree, &parents)
                .unwrap()
        };
        let base = commit("a\nb\nc\nd\n", None);
        let base_commit = repo.find_commit(base).unwrap();
        let head = commit("a\nc\nx\ny\nd\n", Some(&base_commit));
        let (b, h) = (base.to_string(), head.to_string());
        let got = spot(&repo, &b, &h, "a.txt", CommentSide::New, 5).unwrap();
        assert_eq!((got.old_line, got.new_line), (Some(4), Some(5)));
        assert_eq!(got.new_path, "a.txt");
        let got = spot(&repo, &b, &h, "a.txt", CommentSide::New, 3).unwrap();
        assert_eq!((got.old_line, got.new_line), (None, Some(3)));
        let got = spot(&repo, &b, &h, "a.txt", CommentSide::Old, 2).unwrap();
        assert_eq!((got.old_line, got.new_line), (Some(2), None));
    }
}
