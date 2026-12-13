//! File links in a summary, like `[state](src/state.rs#L42-L50)`, with
//! the same rules as `crates/summary/src/links.rs`, which finds what a
//! summary names. No GPUI.

/// Lines from `start` to `end`, both included, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    pub start: u32,
    pub end: u32,
}

/// A link to a file in the repo, at lines when it names some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLink {
    /// Relative to the repo root.
    pub path: String,
    pub lines: Option<Lines>,
}

/// The file a link's target names, or `None` for web links and headings.
pub fn file_link(target: &str) -> Option<FileLink> {
    if target.starts_with('#') || target.contains("://") || target.starts_with("mailto:") {
        return None;
    }
    let (path, fragment) = target.split_once('#').unwrap_or((target, ""));
    let mut path = path;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    let path = path.trim_start_matches('/');
    if path.is_empty() {
        return None;
    }
    Some(FileLink {
        path: path.replace("%20", " "),
        lines: parse_lines(fragment),
    })
}

/// `L12` or `L12-L20` (or `L12-20`).
fn parse_lines(fragment: &str) -> Option<Lines> {
    let rest = fragment.strip_prefix('L')?;
    let (start, end) = match rest.split_once('-') {
        Some((a, b)) => (a, b.strip_prefix('L').unwrap_or(b)),
        None => (rest, rest),
    };
    let number = |s: &str| {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let (start, end) = (number(start)?, number(end)?);
    (start > 0 && start <= end).then_some(Lines { start, end })
}

/// Every line in `lines`, at most `max` of them, to show as a snippet.
pub fn line_list(lines: Lines, max: usize) -> Vec<u32> {
    (lines.start..=lines.end).take(max).collect()
}

/// How many lines a jump flashes at most.
pub const MAX_LINES: usize = 40;

/// A web link, which opens in the browser.
pub fn is_web(target: &str) -> bool {
    target.starts_with("http://") || target.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(path: &str, lines: Option<(u32, u32)>) -> Option<FileLink> {
        Some(FileLink {
            path: path.into(),
            lines: lines.map(|(start, end)| Lines { start, end }),
        })
    }

    #[test]
    fn reads_paths_and_lines() {
        assert_eq!(file_link("src/state.rs"), link("src/state.rs", None));
        assert_eq!(
            file_link("./src/state.rs#L42"),
            link("src/state.rs", Some((42, 42)))
        );
        assert_eq!(
            file_link("/src/main.rs#L3-L9"),
            link("src/main.rs", Some((3, 9)))
        );
        assert_eq!(file_link("a.rs#L5-7"), link("a.rs", Some((5, 7))));
        assert_eq!(file_link("my%20file.md"), link("my file.md", None));
    }

    #[test]
    fn skips_web_links_and_headings() {
        assert_eq!(file_link("https://example.com/a.rs"), None);
        assert_eq!(file_link("mailto:a@b.c"), None);
        assert_eq!(file_link("#intro"), None);
    }

    #[test]
    fn ignores_bad_line_fragments() {
        for target in ["a.rs#L0", "a.rs#L9-L3", "a.rs#usage", "a.rs#L1-x", "a.rs#L"] {
            assert_eq!(file_link(target).unwrap().lines, None, "{target}");
        }
    }

    #[test]
    fn lists_lines_up_to_a_limit() {
        assert_eq!(line_list(Lines { start: 3, end: 5 }, 40), [3, 4, 5]);
        assert_eq!(line_list(Lines { start: 1, end: 100 }, 4), [1, 2, 3, 4]);
    }
}
