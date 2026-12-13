//! Who last changed each line of a file: `/api/blame`, for the blame
//! column on a Diff card. The answer, and finding a line in it. No GPUI.

use anyhow::Result;
use serde::Deserialize;

use crate::graph::DiffRange;
use crate::server::{Server, encode};

/// The commit that last changed a line.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Commit {
    pub id: String,
    pub short: String,
    pub author: String,
    /// The author's time, in seconds since 1970.
    pub time: i64,
    pub summary: String,
}

/// Lines in a row that the same commit last changed.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Run {
    /// The first line, from 1.
    pub start: u32,
    pub lines: u32,
    /// Into [`Blame::commits`]. None: not committed yet.
    pub commit: Option<usize>,
}

/// A file's blame: its lines in runs, in order.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Blame {
    pub commits: Vec<Commit>,
    pub runs: Vec<Run>,
}

impl Blame {
    /// The run that holds `line` (from 1), by its index, and its commit:
    /// None inside for a line not committed yet.
    pub fn at(&self, line: u32) -> Option<(usize, Option<&Commit>)> {
        let i = self.runs.partition_point(|r| r.start + r.lines <= line);
        let run = self.runs.get(i)?;
        (run.start <= line).then(|| (i, run.commit.and_then(|c| self.commits.get(c))))
    }
}

/// The blame of `path` in `repo`, as it is at the end of `range`, or of
/// commit `step` in it.
pub fn blame(
    server: &Server,
    repo: &str,
    range: &DiffRange,
    step: Option<&str>,
    path: &str,
) -> Result<Blame> {
    let query = format!(
        "path={}&{}",
        encode(path),
        crate::api::graph::step_query(range, step)
    );
    server.get("/api/blame", Some(repo), &query)
}

#[cfg(test)]
mod tests {
    use super::{Blame, Commit, Run};

    fn blame() -> Blame {
        let commit = Commit {
            id: "abcdef0123".into(),
            short: "abcdef0".into(),
            author: "Ann".into(),
            time: 0,
            summary: "First".into(),
        };
        let run = |start, lines, commit| Run {
            start,
            lines,
            commit,
        };
        Blame {
            commits: vec![commit],
            runs: vec![run(1, 2, Some(0)), run(3, 1, None), run(4, 3, Some(0))],
        }
    }

    #[test]
    fn a_line_finds_its_run_and_commit() {
        let b = blame();
        assert_eq!(b.at(1).map(|(i, c)| (i, c.is_some())), Some((0, true)));
        assert_eq!(b.at(2).map(|(i, _)| i), Some(0));
        assert_eq!(b.at(3).map(|(i, c)| (i, c.is_some())), Some((1, false)));
        assert_eq!(b.at(6).map(|(i, _)| i), Some(2));
        assert_eq!(b.at(7), None);
        assert_eq!(b.at(0), None);
    }

    #[test]
    fn it_reads_the_servers_answer() {
        let b: Blame = serde_json::from_str(
            r#"{"commits":[{"id":"a","short":"a","author":"Ann","time":5,"summary":"s"}],
                "runs":[{"start":1,"lines":2,"commit":0},{"start":3,"lines":1,"commit":null}]}"#,
        )
        .unwrap();
        assert_eq!(b.runs.len(), 2);
        assert_eq!(b.runs[1].commit, None);
    }
}
