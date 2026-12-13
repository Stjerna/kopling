//! The names a link carries, shown on its line in Flow and Folders:
//! which names, and where on the line they sit.

use kopling_canvas::Link;

/// **Names on lines**, in the filter panel: which lines show their names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    /// Every line.
    Always,
    /// The selected file's lines, and the line under the mouse.
    #[default]
    Focus,
    /// None.
    Off,
}

impl Shown {
    /// All three, in the panel's order.
    pub const ALL: [Shown; 3] = [Shown::Always, Shown::Focus, Shown::Off];

    /// As saved.
    pub fn key(self) -> &'static str {
        match self {
            Shown::Always => "always",
            Shown::Focus => "focus",
            Shown::Off => "off",
        }
    }

    /// From what was saved. Anything else is the default.
    pub fn from_key(key: Option<&str>) -> Shown {
        Shown::ALL
            .into_iter()
            .find(|s| Some(s.key()) == key)
            .unwrap_or_default()
    }

    /// Whether a line shows its names: `lit` when it's the selected
    /// file's line or under the mouse.
    pub fn shows(self, lit: bool) -> bool {
        match self {
            Shown::Always => true,
            Shown::Focus => lit,
            Shown::Off => false,
        }
    }
}

/// How many names a label shows before "+N".
pub const SHOWN: usize = 2;

/// A label's names: the ones it shows, each with whether the diff added
/// it, and how many more there are.
#[derive(Debug, PartialEq)]
pub struct Label {
    pub names: Vec<(String, bool)>,
    pub more: usize,
}

/// The link's names, once each: names the diff added first, then the
/// rest, both in the link's order.
pub fn names(link: &Link) -> Vec<(String, bool)> {
    let mut seen = std::collections::HashSet::new();
    let added = |n: &str| link.added.iter().any(|a| a == n);
    let all: Vec<&str> = link
        .uses
        .iter()
        .map(|u| u.name.as_str())
        .filter(|n| seen.insert(*n))
        .collect();
    let (new, old): (Vec<&str>, Vec<&str>) = all.into_iter().partition(|n| added(n));
    new.into_iter()
        .map(|n| (n.to_string(), true))
        .chain(old.into_iter().map(|n| (n.to_string(), false)))
        .collect()
}

/// The label for a link's line. `None` when it carries no names.
pub fn label(link: &Link) -> Option<Label> {
    let mut names = names(link);
    if names.is_empty() {
        return None;
    }
    let more = names.len().saturating_sub(SHOWN);
    names.truncate(SHOWN);
    Some(Label { names, more })
}

/// What a label says after its names: "+N", or "N names" when it shows
/// none.
pub fn more_text(label: &Label) -> Option<String> {
    match (label.names.is_empty(), label.more) {
        (_, 0) => None,
        (true, 1) => Some("1 name".into()),
        (true, n) => Some(format!("{n} names")),
        (false, n) => Some(format!("+{n}")),
    }
}

/// How wide a label is on screen, about, with text `size` pixels high.
pub fn width(label: &Label, size: f32) -> f32 {
    let more = more_text(label);
    let items = label.names.len() + usize::from(more.is_some());
    // Names, "+N", and ", " between them.
    let chars = label
        .names
        .iter()
        .map(|(n, _)| n.chars().count())
        .sum::<usize>()
        + more.map_or(0, |m| m.len())
        + 2 * items.saturating_sub(1);
    chars as f32 * size * 0.55 + 8.0
}

/// The label with as many of its names as fit in `room` pixels, the rest
/// counted in "+N". With no room for a name, just how many there are;
/// `None` when not even that fits.
pub fn fit(mut label: Label, room: f32, size: f32) -> Option<Label> {
    while width(&label, size) > room {
        label.names.pop()?;
        label.more += 1;
    }
    Some(label)
}

/// A label with every name on a link, for the line under the mouse.
pub fn all(link: &Link) -> Label {
    Label {
        names: names(link),
        more: 0,
    }
}

/// Where a label sits on a line: the middle of its longest straight
/// part, whether that part is level, and how long it is. `None` for a
/// line shorter than `min`, which has no room.
pub fn spot(points: &[(f32, f32)], min: f32) -> Option<((f32, f32), bool, f32)> {
    let (a, b) = points
        .windows(2)
        .map(|w| (w[0], w[1]))
        .max_by(|p, q| len(*p).total_cmp(&len(*q)))?;
    let long = len((a, b));
    (long >= min).then(|| {
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        (mid, (b.0 - a.0).abs() >= (b.1 - a.1).abs(), long)
    })
}

fn len((a, b): ((f32, f32), (f32, f32))) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

/// How far (`x`, `y`) is from a line through `points`.
pub fn distance(points: &[(f32, f32)], x: f32, y: f32) -> f32 {
    points
        .windows(2)
        .map(|w| {
            let ((ax, ay), (bx, by)) = (w[0], w[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let l2 = dx * dx + dy * dy;
            let t = if l2 == 0.0 {
                0.0
            } else {
                (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0)
            };
            let (px, py) = (ax + t * dx, ay + t * dy);
            ((x - px).powi(2) + (y - py).powi(2)).sqrt()
        })
        .fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kopling_canvas::Use;

    fn link(names: &[&str], added: &[&str]) -> Link {
        Link {
            id: "l".into(),
            source: "a".into(),
            target: "b".into(),
            from: "a".into(),
            to: "b".into(),
            uses: names
                .iter()
                .map(|n| Use {
                    name: n.to_string(),
                    changed: false,
                    confirmed: false,
                    lines: vec![],
                    called: false,
                    defined_at: None,
                    operation: None,
                })
                .collect(),
            added: added.iter().map(|s| s.to_string()).collect(),
            two_way: false,
        }
    }

    #[test]
    fn shown_keys_round_trip_and_default_to_focus() {
        for s in Shown::ALL {
            assert_eq!(Shown::from_key(Some(s.key())), s);
        }
        assert_eq!(Shown::from_key(None), Shown::Focus);
        assert_eq!(Shown::from_key(Some("nope")), Shown::Focus);
    }

    #[test]
    fn shown_picks_lines() {
        assert!(Shown::Always.shows(false));
        assert!(Shown::Focus.shows(true));
        assert!(!Shown::Focus.shows(false));
        assert!(!Shown::Off.shows(true));
    }

    #[test]
    fn no_names_no_label() {
        assert_eq!(label(&link(&[], &[])), None);
    }

    #[test]
    fn shows_two_then_counts_the_rest() {
        let l = label(&link(&["a", "b", "c", "d", "e"], &[])).unwrap();
        assert_eq!(l.names, vec![("a".into(), false), ("b".into(), false)]);
        assert_eq!(l.more, 3);
    }

    #[test]
    fn added_names_come_first() {
        let l = label(&link(&["a", "b", "c"], &["c"])).unwrap();
        assert_eq!(l.names, vec![("c".into(), true), ("a".into(), false)]);
        assert_eq!(l.more, 1);
    }

    #[test]
    fn a_name_used_both_ways_shows_once() {
        let l = label(&link(&["a", "a", "b"], &[])).unwrap();
        assert_eq!(l.names.len(), 2);
        assert_eq!(l.more, 0);
    }

    #[test]
    fn fit_drops_names_that_have_no_room() {
        let l = label(&link(&["alpha", "beta", "gamma"], &[])).unwrap();
        let both = width(&l, 10.0);
        let l = fit(l, both, 10.0).unwrap();
        assert_eq!((l.names.len(), l.more), (2, 1));
        let l = fit(l, both - 1.0, 10.0).unwrap();
        assert_eq!((l.names.len(), l.more), (1, 2));
        let l = fit(l, 50.0, 10.0).unwrap();
        assert_eq!((l.names.len(), l.more), (0, 3));
        assert_eq!(more_text(&l).as_deref(), Some("3 names"));
        assert_eq!(fit(l, 10.0, 10.0), None);
    }

    #[test]
    fn all_lists_every_name() {
        let l = all(&link(&["a", "b", "c"], &["b"]));
        let names: Vec<&str> = l.names.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["b", "a", "c"]);
        assert_eq!(l.more, 0);
    }

    #[test]
    fn spot_is_mid_longest_part() {
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 100.0), (40.0, 100.0)];
        assert_eq!(spot(&pts, 20.0), Some(((10.0, 50.0), false, 100.0)));
        let pts = [(0.0, 0.0), (100.0, 0.0)];
        assert_eq!(spot(&pts, 20.0), Some(((50.0, 0.0), true, 100.0)));
    }

    #[test]
    fn spot_needs_room() {
        assert_eq!(spot(&[(0.0, 0.0), (10.0, 0.0)], 20.0), None);
        assert_eq!(spot(&[(0.0, 0.0)], 0.0), None);
    }

    #[test]
    fn distance_to_a_bent_line() {
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(distance(&pts, 5.0, 3.0), 3.0);
        assert_eq!(distance(&pts, 14.0, 5.0), 4.0);
        assert_eq!(distance(&pts, -3.0, -4.0), 5.0);
    }
}
