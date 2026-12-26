//! Which part of a changed line changed. A run of removed lines and the
//! added lines right after it pair up, first with first, and each pair
//! is compared word by word. No GPUI.

use std::ops::Range;

use super::data::{Code, LineKind, Row};

/// Two lines with more words than this, multiplied, count as changed
/// from the first change to the last: comparing them all takes too long.
const MOST: usize = 40_000;

/// Byte ranges of a line's text.
pub type Ranges = Vec<Range<usize>>;

/// Marks the changed words of the changed lines in `rows`, which come
/// straight from a diff: no comments or notes between them yet.
pub fn mark(rows: &mut [Row]) {
    let kind = |row: &Row| match row {
        Row::Code(code) => Some(code.kind),
        _ => None,
    };
    let mut i = 0;
    while i < rows.len() {
        if kind(&rows[i]) != Some(LineKind::Removed) {
            i += 1;
            continue;
        }
        let run = |from: usize, of: LineKind| {
            rows[from..]
                .iter()
                .take_while(|r| kind(r) == Some(of))
                .count()
        };
        let removed = run(i, LineKind::Removed);
        let added = run(i + removed, LineKind::Added);
        for k in 0..removed.min(added) {
            let (old, new) = rows.split_at_mut(i + removed);
            if let (Row::Code(old), Row::Code(new)) = (&mut old[i + k], &mut new[k]) {
                mark_pair(old, new);
            }
        }
        i += removed + added;
    }
}

fn mark_pair(old: &mut Code, new: &mut Code) {
    if let Some((o, n)) = changed(&old.text, &new.text) {
        old.changed = o;
        new.changed = n;
    }
}

/// The byte ranges of `old` and `new` that differ. `None` when they are
/// the same, or when less than half of the longer one stayed: then all
/// of it reads as changed.
pub fn changed(old: &str, new: &str) -> Option<(Ranges, Ranges)> {
    if old == new {
        return None;
    }
    let (a, b) = (words(old), words(new));
    let same = |i: usize, j: usize| old[a[i].clone()] == new[b[j].clone()];
    let short = a.len().min(b.len());
    let start = (0..short).take_while(|&i| same(i, i)).count();
    let end = (0..short - start)
        .take_while(|&i| same(a.len() - 1 - i, b.len() - 1 - i))
        .count();
    let mut keep_a = vec![false; a.len()];
    let mut keep_b = vec![false; b.len()];
    keep_a[..start].fill(true);
    keep_b[..start].fill(true);
    keep_a[a.len() - end..].fill(true);
    keep_b[b.len() - end..].fill(true);

    // The longest run of words both have, in order, in what is left.
    let (n, m) = (a.len() - start - end, b.len() - start - end);
    if n > 0 && m > 0 && n * m <= MOST {
        let wide = m + 1;
        let mut best = vec![0u32; (n + 1) * wide];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                best[i * wide + j] = if same(start + i, start + j) {
                    best[(i + 1) * wide + j + 1] + 1
                } else {
                    best[(i + 1) * wide + j].max(best[i * wide + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if same(start + i, start + j) {
                keep_a[start + i] = true;
                keep_b[start + j] = true;
                i += 1;
                j += 1;
            } else if best[(i + 1) * wide + j] >= best[i * wide + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }

    let weight = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
    let stayed: usize = a
        .iter()
        .zip(&keep_a)
        .filter(|(_, keep)| **keep)
        .map(|(r, _)| weight(&old[r.clone()]))
        .sum();
    if stayed * 2 < weight(old).max(weight(new)) {
        return None;
    }
    Some((ranges(old, &a, &keep_a), ranges(new, &b, &keep_b)))
}

/// The words that aren't kept, joined where only spaces are between.
fn ranges(text: &str, words: &[Range<usize>], keep: &[bool]) -> Ranges {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (word, _) in words.iter().zip(keep).filter(|(_, keep)| !**keep) {
        match out.last_mut() {
            Some(last) if text[last.end..word.start].trim().is_empty() => last.end = word.end,
            _ => out.push(word.clone()),
        }
    }
    out
}

/// A line's words: names and numbers, runs of spaces, and every other
/// character on its own.
fn words(text: &str) -> Vec<Range<usize>> {
    let kind = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut last = 2;
    for (i, c) in text.char_indices() {
        let k = kind(c);
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some(word) if k == last && k != 2 => word.end = end,
            _ => out.push(i..end),
        }
        last = k;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The changed parts of both lines, as text.
    fn told(old: &str, new: &str) -> Option<(Vec<String>, Vec<String>)> {
        let (a, b) = changed(old, new)?;
        let text = |s: &str, r: Vec<Range<usize>>| r.into_iter().map(|r| s[r].into()).collect();
        Some((text(old, a), text(new, b)))
    }

    fn some(old: &[&str], new: &[&str]) -> Option<(Vec<String>, Vec<String>)> {
        let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Some((own(old), own(new)))
    }

    #[test]
    fn one_word_swapped_is_the_one_marked() {
        assert_eq!(
            told("let total = count(a);", "let total = sum(a);"),
            some(&["count"], &["sum"])
        );
    }

    #[test]
    fn words_added_mark_only_the_new_line() {
        assert_eq!(
            told("fn run(a: u32) {", "fn run(a: u32, b: u32) {"),
            some(&[], &[", b: u32"])
        );
    }

    #[test]
    fn two_changes_with_the_same_between_are_two_marks() {
        assert_eq!(
            told("call(one, middle_part, two)", "call(1, middle_part, 2)"),
            some(&["one", "two"], &["1", "2"])
        );
    }

    #[test]
    fn a_line_that_mostly_changed_has_no_marks() {
        assert_eq!(told("let a = 1;", "return compute(everything);"), None);
        assert_eq!(told("same", "same"), None);
        assert_eq!(told("", "new line"), None);
    }

    #[test]
    fn marks_are_on_character_boundaries() {
        assert_eq!(
            told("say(\"héllo → you\")", "say(\"héllo ← you\")"),
            some(&["→"], &["←"])
        );
    }

    #[test]
    fn a_very_long_line_still_marks_its_middle() {
        let long = |n: &str| format!("{}{n}, {}", "a, ".repeat(400), "b, ".repeat(400));
        assert_eq!(told(&long("x"), &long("y")), some(&["x"], &["y"]));
    }

    #[test]
    fn removed_lines_pair_with_the_added_ones_after_them() {
        let code = |kind, text: &str| Row::Code(Code::new(kind, None, None, text, &[]));
        let mut rows = vec![
            code(LineKind::Removed, "let a = one;"),
            code(LineKind::Removed, "let b = two;"),
            code(LineKind::Added, "let a = 1;"),
            code(LineKind::Context, "}"),
            code(LineKind::Added, "let c = 3;"),
        ];
        mark(&mut rows);
        let marks: Vec<usize> = rows
            .iter()
            .map(|r| match r {
                Row::Code(c) => c.changed.len(),
                _ => 0,
            })
            .collect();
        // The second removed line and the lone added one have no pair.
        assert_eq!(marks, [1, 0, 1, 0, 0]);
    }
}
