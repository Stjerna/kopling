//! File links in a summary's markdown, like `[state.rs](src/state.rs)`,
//! `[the check](src/state.rs#L42)` or `[it](src/state.rs#L42-L50)`.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::Lines;

/// A link to a file in the repo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    pub text: String,
    /// Relative to the repo root.
    pub path: String,
    pub lines: Option<Lines>,
}

static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\[([^\]]*)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)"#).expect("a valid regex")
});
static CODE_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("`+[^`]*`+").expect("a valid regex"));

/// The file links in `markdown`, in order. Skips web links, links to
/// headings, and anything in code.
pub fn links(markdown: &str) -> Vec<Link> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| trimmed.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(f), Some(m)) if f == m => fence = None,
            _ => {}
        }
        if fence.is_some() || mark.is_some() {
            continue;
        }
        let line = CODE_SPAN.replace_all(line, "");
        for c in LINK.captures_iter(&line) {
            if let Some(link) = file_link(&c[1], &c[2]) {
                out.push(link);
            }
        }
    }
    out
}

fn file_link(text: &str, target: &str) -> Option<Link> {
    if target.starts_with('#') || target.contains("://") || target.starts_with("mailto:") {
        return None;
    }
    let (path, fragment) = target.split_once('#').unwrap_or((target, ""));
    let path = path.trim_start_matches("./").trim_start_matches('/');
    if path.is_empty() {
        return None;
    }
    let lines = fragment
        .strip_prefix('L')
        .and_then(|l| Lines::parse(&l.replacen("-L", "-", 1)));
    Some(Link {
        text: text.to_string(),
        path: path.replace("%20", " "),
        lines,
    })
}
