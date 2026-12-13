//! Short, highlighted excerpts of a file around given lines.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use kopling_syntax::{Language, Span};
use serde::Serialize;

/// Files bigger than this are not excerpted.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct Snippets {
    pub path: PathBuf,
    pub blocks: Vec<Block>,
}

/// A run of consecutive lines.
#[derive(Debug, Clone, Serialize)]
pub struct Block {
    pub lines: Vec<SnippetLine>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnippetLine {
    /// Line number, from 1.
    pub no: u32,
    pub content: String,
    pub spans: Vec<Span>,
    /// True for the lines that were asked for; the rest is context.
    pub hit: bool,
}

/// Reads `path` (relative to `root`, from disk) and returns the `lines`
/// asked for with `context` lines around each. Nearby lines share a block.
pub fn snippets(root: &Path, path: &Path, lines: &[u32], context: u32) -> Result<Snippets> {
    snippets_of(path, &read_inside(root, path)?, lines, context)
}

/// Reads `path` (relative to `root`, from disk), refusing files outside
/// `root` or too big to show.
pub fn read_inside(root: &Path, path: &Path) -> Result<Vec<u8>> {
    let full = resolve_inside(root, path)?;
    let size = std::fs::metadata(&full)?.len();
    if size > MAX_FILE_BYTES {
        bail!("{} is too big to show ({size} bytes)", path.display());
    }
    Ok(std::fs::read(&full)?)
}

/// The whole file as one block, highlighted, with no lines marked.
pub fn whole_file_of(path: &Path, source: &[u8]) -> Result<Snippets> {
    let (all, spans) = highlighted(path, source)?;
    let lines: Vec<SnippetLine> = all
        .iter()
        .enumerate()
        .map(|(i, content)| SnippetLine {
            no: i as u32 + 1,
            content: content.to_string(),
            spans: spans.get(i).cloned().unwrap_or_default(),
            hit: false,
        })
        .collect();
    Ok(Snippets {
        path: path.to_path_buf(),
        blocks: if lines.is_empty() {
            Vec::new()
        } else {
            vec![Block { lines }]
        },
    })
}

/// The lines of `source` and their syntax colors, if it is not too big.
fn highlighted(path: &Path, source: &[u8]) -> Result<(Vec<String>, Vec<Vec<Span>>)> {
    if source.len() as u64 > MAX_FILE_BYTES {
        bail!(
            "{} is too big to show ({} bytes)",
            path.display(),
            source.len()
        );
    }
    let all = String::from_utf8_lossy(source)
        .lines()
        .map(str::to_string)
        .collect();
    let spans = Language::from_path(path)
        .and_then(|language| kopling_syntax::highlight_lines(language, source).ok())
        .unwrap_or_default();
    Ok((all, spans))
}

/// Like [`snippets`], for contents already read, say from a commit.
pub fn snippets_of(path: &Path, source: &[u8], lines: &[u32], context: u32) -> Result<Snippets> {
    let (all, spans) = highlighted(path, source)?;

    let mut hits: Vec<u32> = lines
        .iter()
        .copied()
        .filter(|&n| n >= 1 && n as usize <= all.len())
        .collect();
    hits.sort_unstable();
    hits.dedup();

    // Merge windows that touch or overlap into one block.
    let mut windows: Vec<(u32, u32)> = Vec::new();
    for &hit in &hits {
        let start = hit.saturating_sub(context).max(1);
        let end = (hit + context).min(all.len() as u32);
        match windows.last_mut() {
            Some(last) if start <= last.1 + 1 => last.1 = last.1.max(end),
            _ => windows.push((start, end)),
        }
    }

    let blocks = windows
        .into_iter()
        .map(|(start, end)| Block {
            lines: (start..=end)
                .map(|no| SnippetLine {
                    no,
                    content: all[no as usize - 1].clone(),
                    spans: spans.get(no as usize - 1).cloned().unwrap_or_default(),
                    hit: hits.binary_search(&no).is_ok(),
                })
                .collect(),
        })
        .collect();

    Ok(Snippets {
        path: path.to_path_buf(),
        blocks,
    })
}

/// Joins `path` onto `root`, refusing anything that could end up outside
/// it: absolute paths, `..`, and symlinks that point elsewhere.
fn resolve_inside(root: &Path, path: &Path) -> Result<PathBuf> {
    if !path.components().all(|c| matches!(c, Component::Normal(_))) {
        bail!("not a plain relative path: {}", path.display());
    }
    let root = root.canonicalize()?;
    let full = root
        .join(path)
        .canonicalize()
        .with_context(|| format!("cannot open {}", path.display()))?;
    if !full.starts_with(&root) {
        bail!("{} is outside the repository", path.display());
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(body: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), body).unwrap();
        dir
    }

    #[test]
    fn merges_nearby_windows_and_marks_hits() {
        let body: String = (1..=20).map(|i| format!("let v{i} = {i};\n")).collect();
        let dir = setup(&body);
        let s = snippets(dir.path(), Path::new("a.rs"), &[3, 5, 15], 1).unwrap();

        let ranges: Vec<Vec<(u32, bool)>> = s
            .blocks
            .iter()
            .map(|b| b.lines.iter().map(|l| (l.no, l.hit)).collect())
            .collect();
        assert_eq!(
            ranges,
            [
                vec![(2, false), (3, true), (4, false), (5, true), (6, false)],
                vec![(14, false), (15, true), (16, false)],
            ]
        );
        assert_eq!(s.blocks[0].lines[1].content, "let v3 = 3;");
        assert!(
            s.blocks[0].lines[1]
                .spans
                .iter()
                .any(|sp| sp.2 == "keyword")
        );
    }

    #[test]
    fn clamps_to_the_file_and_skips_bad_lines() {
        let dir = setup("one\ntwo\n");
        let s = snippets(dir.path(), Path::new("a.rs"), &[1, 0, 99], 3).unwrap();
        assert_eq!(s.blocks.len(), 1);
        assert_eq!(s.blocks[0].lines.len(), 2);
    }

    #[test]
    fn whole_file_is_one_unmarked_block() {
        let s = whole_file_of(Path::new("a.rs"), b"fn a() {}\n\nlet b = 1;\n").unwrap();
        assert_eq!(s.blocks.len(), 1);
        let lines: Vec<(u32, &str, bool)> = s.blocks[0]
            .lines
            .iter()
            .map(|l| (l.no, l.content.as_str(), l.hit))
            .collect();
        assert_eq!(
            lines,
            [
                (1, "fn a() {}", false),
                (2, "", false),
                (3, "let b = 1;", false)
            ]
        );
        assert!(
            whole_file_of(Path::new("a.rs"), b"")
                .unwrap()
                .blocks
                .is_empty()
        );
    }

    #[test]
    fn refuses_paths_outside_the_repo() {
        let dir = setup("x\n");
        assert!(snippets(dir.path(), Path::new("../etc/passwd"), &[1], 1).is_err());
        assert!(snippets(dir.path(), Path::new("/etc/passwd"), &[1], 1).is_err());
    }
}
