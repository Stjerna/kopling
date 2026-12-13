//! Reviewed marks and the walk through the reading order, with no GPUI.
//!
//! A mark is a short hash of the file's diff when it was ticked, so a
//! file that changes again counts as unreviewed until it is looked at
//! again. Marks ticked by older versions hash alike, so they still count.

use std::collections::{HashMap, HashSet};

use crate::graph::{FileNode, LineKind};

/// FNV-1a over UTF-16 units, in base 36.
pub fn hash(text: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for unit in text.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(0x0100_0193);
    }
    base36(h)
}

fn base36(mut n: u32) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// What changes whenever a file's diff does. A missing old path is
/// `null`, as JavaScript writes it, so older marks still match.
pub fn signature(file: &FileNode) -> String {
    let lines: Vec<String> = file
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .map(|l| {
            let sign = match l.kind {
                LineKind::Context => 'c',
                LineKind::Added => 'a',
                LineKind::Removed => 'r',
            };
            format!("{sign}{}", l.content)
        })
        .collect();
    let old = file.old_path.as_deref().unwrap_or("null");
    format!("{}\n{old}\n{}", file.status, lines.join("\n"))
}

/// The mark a file gets when ticked now.
pub fn mark_of(file: &FileNode) -> String {
    hash(&signature(file))
}

/// The paths in `order` whose mark matches their diff now. `marks` and
/// `now` are by path: the stored mark, and the file's mark now.
pub fn reviewed(
    order: &[String],
    marks: &HashMap<String, String>,
    now: &HashMap<String, String>,
) -> HashSet<String> {
    order
        .iter()
        .filter(|p| marks.get(*p).is_some_and(|m| now.get(*p) == Some(m)))
        .cloned()
        .collect()
}

/// The first file in `walk` after `from` that is not reviewed, wrapping
/// around. `from` itself never counts, so ticking a file moves on from
/// it.
pub fn next_unreviewed<'a>(
    walk: &'a [String],
    from: Option<&str>,
    reviewed: &HashSet<String>,
) -> Option<&'a str> {
    let start = from
        .and_then(|f| walk.iter().position(|p| p == f))
        .map_or(0, |i| i + 1);
    walk[start..]
        .iter()
        .chain(&walk[..start])
        .map(String::as_str)
        .find(|p| Some(*p) != from && !reviewed.contains(*p))
}

/// What the bar over an open file says: its place, as "File 3 of 12",
/// in its part when one is picked, and where Prev and Next go.
#[derive(Clone, Debug, PartialEq)]
pub struct Nav {
    pub reviewed: bool,
    /// From 0.
    pub index: usize,
    pub total: usize,
    /// The picked part's name, when the file is in it.
    pub part: Option<String>,
    pub prev: Option<String>,
    pub next: Option<String>,
}

impl Nav {
    /// The place of `path`, if it is in `order`. `walk` is the order
    /// without what the filters leave out; `part` the picked part's
    /// name and files.
    pub fn of(
        path: &str,
        order: &[String],
        walk: &[String],
        part: Option<(&str, &[String])>,
        reviewed: &HashSet<String>,
    ) -> Option<Nav> {
        let in_order = order.iter().position(|p| p == path)?;
        let (index, total, part) = match part {
            Some((name, paths)) if paths.iter().any(|p| p == path) => (
                paths.iter().position(|p| p == path).unwrap_or(0),
                paths.len(),
                Some(name.to_string()),
            ),
            _ => (in_order, order.len(), None),
        };
        let at = walk.iter().position(|p| p == path);
        let prev = at.and_then(|i| i.checked_sub(1)).map(|i| walk[i].clone());
        let next = at.and_then(|i| walk.get(i + 1)).cloned();
        Some(Nav {
            reviewed: reviewed.contains(path),
            index,
            total,
            part,
            prev,
            next,
        })
    }

    /// Like "File 3 of 12 in app.ts", in a picked part. None outside
    /// one: the top bar counts all files already.
    pub fn label(&self) -> Option<String> {
        let part = self.part.as_ref()?;
        Some(format!(
            "File {} of {} in {part}",
            self.index + 1,
            self.total
        ))
    }
}

/// A way to move from a card to the next one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Left,
    Down,
    Up,
    Right,
}

/// The card nearest to the one at `from` that way, from cards given as
/// their id and middle. Only cards within 45° of that way count. Being
/// off to the side costs double, so a card straight ahead wins over a
/// closer one at an angle.
pub fn nearest<'a>(cards: &[(&'a str, (f32, f32))], from: &str, way: Way) -> Option<&'a str> {
    let (_, (ax, ay)) = cards.iter().find(|(id, _)| *id == from)?;
    let mut best = None;
    let mut best_score = f32::INFINITY;
    for &(id, (bx, by)) in cards {
        if id == from {
            continue;
        }
        let (dx, dy) = (bx - ax, by - ay);
        let (ahead, side) = match way {
            Way::Right => (dx, dy.abs()),
            Way::Left => (-dx, dy.abs()),
            Way::Down => (dy, dx.abs()),
            Way::Up => (-dy, dx.abs()),
        };
        if ahead <= 0.0 || side > ahead {
            continue;
        }
        let score = ahead + 2.0 * side;
        if score < best_score {
            best_score = score;
            best = Some(id);
        }
    }
    best
}

/// The note on the top bar's progress: the keys that walk the order,
/// as you set them. A key that is off is left out.
pub fn progress_note(next: &str, previous: &str, review: &str) -> String {
    let keys: Vec<String> = [(next, "next"), (previous, "previous"), (review, "reviewed")]
        .into_iter()
        .filter(|(key, _)| !key.is_empty())
        .map(|(key, what)| format!("{key} {what}"))
        .collect();
    if keys.is_empty() {
        "Next file".into()
    } else {
        format!("Next file ({})", keys.join(", "))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_progress_note_names_your_keys() {
        assert_eq!(
            super::progress_note("N", "P", "R"),
            "Next file (N next, P previous, R reviewed)"
        );
        assert_eq!(super::progress_note("J", "", ""), "Next file (J next)");
        assert_eq!(super::progress_note("", "", ""), "Next file");
    }

    use std::collections::{HashMap, HashSet};

    use super::{Nav, Way, hash, nearest, next_unreviewed, reviewed, signature};
    use crate::graph::{FileNode, Hunk, Line, LineKind};

    fn walk() -> Vec<String> {
        ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect()
    }

    fn set(paths: &[&str]) -> HashSet<String> {
        paths.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn hashes_as_older_marks_did() {
        // Worked out with the same hash in JavaScript, in Node.
        assert_eq!(hash(""), "ztntfp");
        assert_eq!(hash("modified\nnull\naé😀"), "7hfjca");
        assert_eq!(hash("added\nnull\naone\ncctx"), "vzz5dh");
    }

    fn file(old: Option<&str>, lines: &[(LineKind, &str)]) -> FileNode {
        let mut file = FileNode {
            status: "added".into(),
            old_path: old.map(str::to_string),
            new_path: Some("a.ts".into()),
            ..FileNode::default()
        };
        file.hunks = vec![Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: 2,
            lines: lines
                .iter()
                .map(|(kind, content)| Line {
                    kind: *kind,
                    old_no: None,
                    new_no: None,
                    content: content.to_string(),
                })
                .collect(),
        }];
        file
    }

    #[test]
    fn a_signature_matches_older_marks() {
        let f = file(
            None,
            &[(LineKind::Added, "one"), (LineKind::Context, "ctx")],
        );
        assert_eq!(signature(&f), "added\nnull\naone\ncctx");
        assert_eq!(hash(&signature(&f)), "vzz5dh");
    }

    #[test]
    fn marks_go_away_when_the_files_diff_changes() {
        let order = vec!["a.ts".to_string(), "b.ts".to_string()];
        let marks = HashMap::from([("a.ts".into(), "x".into()), ("b.ts".into(), "y".into())]);
        let now = HashMap::from([("a.ts".into(), "x".into()), ("b.ts".into(), "z".into())]);
        assert_eq!(reviewed(&order, &marks, &now), set(&["a.ts"]));
    }

    #[test]
    fn the_next_is_the_first_unreviewed_one_after_the_current_file() {
        assert_eq!(next_unreviewed(&walk(), Some("a"), &set(&["b"])), Some("c"));
    }

    #[test]
    fn the_next_wraps_around_to_the_start() {
        assert_eq!(next_unreviewed(&walk(), Some("c"), &set(&["d"])), Some("a"));
    }

    #[test]
    fn the_next_is_never_the_current_file() {
        assert_eq!(
            next_unreviewed(&walk(), Some("b"), &set(&["a", "c", "d"])),
            None
        );
    }

    #[test]
    fn the_next_starts_at_the_top_when_no_file_is_open() {
        assert_eq!(next_unreviewed(&walk(), None, &set(&["a"])), Some("b"));
    }

    #[test]
    fn the_bar_counts_in_the_part_when_the_file_is_in_it() {
        let order = walk();
        let walk = vec!["b".to_string(), "d".to_string()];
        let part = ["b".to_string(), "d".to_string()];
        let nav = Nav::of("d", &order, &walk, Some(("x.ts", &part)), &set(&["d"])).unwrap();
        assert_eq!(nav.label().as_deref(), Some("File 2 of 2 in x.ts"));
        assert!(nav.reviewed);
        assert_eq!((nav.prev.as_deref(), nav.next), (Some("b"), None));
        let nav = Nav::of("c", &order, &walk, Some(("x.ts", &part)), &set(&[])).unwrap();
        assert_eq!(nav.label(), None);
        assert_eq!((nav.prev, nav.next), (None, None));
        assert!(Nav::of("z", &order, &walk, None, &set(&[])).is_none());
    }

    #[test]
    fn the_nearest_card_is_straight_ahead_before_a_closer_one_aside() {
        let cards = [
            ("a", (0.0, 0.0)),
            ("ahead", (100.0, 0.0)),
            ("aside", (60.0, 50.0)),
            ("behind", (-50.0, 0.0)),
        ];
        assert_eq!(nearest(&cards, "a", Way::Right), Some("ahead"));
        assert_eq!(nearest(&cards, "a", Way::Left), Some("behind"));
        assert_eq!(nearest(&cards, "a", Way::Down), None);
        assert_eq!(nearest(&cards, "nowhere", Way::Up), None);
    }
}
