//! Which tab shows after a key or a close, as in a browser, and the
//! tabs you closed, to open again. No GPUI.
//!
//! A tab shows a repo, or the start page, as a browser's new tab does.
//! The window always has a tab: closing the last repo tab leaves a start
//! tab, and a start tab alone doesn't close.

/// How many closed tabs Ctrl+Shift+T (Cmd on a Mac) can open again.
const KEEP_CLOSED: usize = 20;

/// The tab after `active`, or before it when `back`, of `len` tabs. The
/// last one goes round to the first. `None` with no tabs.
pub fn step(active: usize, len: usize, back: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let active = active.min(len - 1);
    Some(match back {
        true => (active + len - 1) % len,
        false => (active + 1) % len,
    })
}

/// The tab Ctrl (Cmd on a Mac) and a digit shows, of `len` tabs: **1**
/// to **8** that one, if there is one; **9** the last one, as in a
/// browser.
pub fn pick(digit: usize, len: usize) -> Option<usize> {
    match digit {
        _ if len == 0 => None,
        9 => Some(len - 1),
        1..=8 if digit <= len => Some(digit - 1),
        _ => None,
    }
}

/// The tab in front after tab `closed` closes, of `len` before. The one
/// in front stays when another closes. When it closes itself, the one
/// to its right comes, or the one to its left when it was the last.
/// `None` when none is left.
pub fn after_close(active: usize, closed: usize, len: usize) -> Option<usize> {
    let left = len.checked_sub(1).filter(|n| *n > 0)?;
    Some(match closed < active {
        true => active - 1,
        false => active.min(left - 1),
    })
}

/// The tab in front after tab `from` moves to `to`: the same tab, at
/// its new place.
pub fn after_move(active: usize, from: usize, to: usize) -> usize {
    if active == from {
        to
    } else if from < active && active <= to {
        active - 1
    } else if to <= active && active < from {
        active + 1
    } else {
        active
    }
}

/// Whether a tab `width` wide, dragged to `x`, takes the place of the
/// tab from `left` to `right`, as in Safari. It does once `x` is where
/// it would be after the move: so a wide tab and a narrow one don't
/// swap back and forth under a still pointer.
pub fn takes_place(x: f32, left: f32, right: f32, width: f32, rightward: bool) -> bool {
    match rightward {
        true => x > right - width,
        false => x < left + width,
    }
}

/// What a tab shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The start page: the repo picker, to fill this tab with a repo.
    Start,
    Repo,
}

/// What closing a tab does.
#[derive(Debug, PartialEq)]
pub enum Close {
    /// Nothing: no such tab, or a start tab alone.
    Nothing,
    /// The tab goes; this one is in front after.
    Remove { front: usize },
    /// The last tab, a repo's, turns into a start tab: the window is
    /// never empty.
    ToStart,
}

/// What closing tab `closed` does, of `tabs`, with `active` in front.
pub fn close(tabs: &[Kind], active: usize, closed: usize) -> Close {
    match (tabs.len(), tabs.get(closed)) {
        (_, None) => Close::Nothing,
        (1, Some(Kind::Start)) => Close::Nothing,
        (1, Some(Kind::Repo)) => Close::ToStart,
        (len, Some(_)) => match after_close(active, closed, len) {
            Some(front) => Close::Remove { front },
            None => Close::Nothing,
        },
    }
}

/// Whether a repo that opens fills the tab in front, in place of a new
/// tab: a start tab is there for that, as a browser's new tab is.
pub fn fills(tabs: &[Kind], active: usize) -> bool {
    tabs.get(active) == Some(&Kind::Start)
}

/// Whether tab `i` shows its ×: all but a start tab alone, which can't
/// close.
pub fn closes(tabs: &[Kind], i: usize) -> bool {
    !(tabs.len() == 1 && tabs.get(i) == Some(&Kind::Start))
}

/// The window's title: the tab in front's name, then the app's. `None`
/// for a start tab.
pub fn window_title(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{name} — kopling"),
        None => "New tab — kopling".to_string(),
    }
}

/// Tabs you closed, last first, to open again.
#[derive(Debug)]
pub struct Closed<T> {
    tabs: Vec<T>,
}

impl<T> Default for Closed<T> {
    fn default() -> Self {
        Closed { tabs: Vec::new() }
    }
}

impl<T> Closed<T> {
    /// Keeps a tab that closed. The oldest goes past 20.
    pub fn push(&mut self, tab: T) {
        if self.tabs.len() == KEEP_CLOSED {
            self.tabs.remove(0);
        }
        self.tabs.push(tab);
    }

    /// The tab closed last, which opens again.
    pub fn pop(&mut self) -> Option<T> {
        self.tabs.pop()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_round() {
        assert_eq!(step(0, 3, false), Some(1));
        assert_eq!(step(2, 3, false), Some(0));
        assert_eq!(step(0, 3, true), Some(2));
        assert_eq!(step(1, 3, true), Some(0));
        assert_eq!(step(0, 1, false), Some(0));
        assert_eq!(step(0, 1, true), Some(0));
        assert_eq!(step(0, 0, false), None);
        // An active index past the end counts as the last.
        assert_eq!(step(7, 3, false), Some(0));
    }

    #[test]
    fn digits_pick_that_tab_and_nine_the_last() {
        assert_eq!(pick(1, 3), Some(0));
        assert_eq!(pick(3, 3), Some(2));
        assert_eq!(pick(4, 3), None);
        assert_eq!(pick(9, 3), Some(2));
        assert_eq!(pick(9, 12), Some(11));
        assert_eq!(pick(8, 12), Some(7));
        assert_eq!(pick(1, 0), None);
        assert_eq!(pick(9, 0), None);
        assert_eq!(pick(0, 3), None);
    }

    #[test]
    fn closing_keeps_the_tab_in_front_or_shows_the_next() {
        // Another tab closes: the same one stays in front.
        assert_eq!(after_close(2, 0, 4), Some(1));
        assert_eq!(after_close(1, 3, 4), Some(1));
        // The one in front closes: the one to its right comes.
        assert_eq!(after_close(1, 1, 4), Some(1));
        // The last one: the one to its left.
        assert_eq!(after_close(3, 3, 4), Some(2));
        // None left: the first page.
        assert_eq!(after_close(0, 0, 1), None);
        assert_eq!(after_close(0, 0, 0), None);
    }

    use Kind::{Repo, Start};

    #[test]
    fn closing_the_last_repo_tab_leaves_a_start_tab() {
        assert_eq!(close(&[Repo], 0, 0), Close::ToStart);
        // A start tab alone stays: the window is never empty.
        assert_eq!(close(&[Start], 0, 0), Close::Nothing);
        // No such tab.
        assert_eq!(close(&[Repo], 0, 3), Close::Nothing);
        assert_eq!(close(&[], 0, 0), Close::Nothing);
    }

    #[test]
    fn start_tabs_close_like_any_other_beside_others() {
        assert_eq!(close(&[Repo, Start], 1, 1), Close::Remove { front: 0 });
        assert_eq!(close(&[Start, Repo], 1, 0), Close::Remove { front: 0 });
        assert_eq!(
            close(&[Repo, Start, Repo], 1, 1),
            Close::Remove { front: 1 }
        );
        // Two start tabs: one may close.
        assert_eq!(close(&[Start, Start], 0, 0), Close::Remove { front: 0 });
    }

    #[test]
    fn a_start_tab_in_front_is_filled() {
        assert!(fills(&[Repo, Start], 1));
        assert!(!fills(&[Repo, Start], 0));
        assert!(!fills(&[], 0));
    }

    #[test]
    fn the_tab_in_front_stays_in_front_when_tabs_move() {
        // It moves itself.
        assert_eq!(after_move(1, 1, 3), 3);
        assert_eq!(after_move(3, 3, 0), 0);
        // One from its left goes past it: it shifts left.
        assert_eq!(after_move(2, 0, 3), 1);
        assert_eq!(after_move(2, 0, 2), 1);
        // One from its right goes past it: it shifts right.
        assert_eq!(after_move(1, 3, 0), 2);
        assert_eq!(after_move(1, 3, 1), 2);
        // Moves that don't pass it.
        assert_eq!(after_move(0, 1, 3), 0);
        assert_eq!(after_move(3, 0, 2), 3);
    }

    #[test]
    fn a_dragged_tab_takes_a_place_once_it_would_be_there() {
        // A 50 wide tab, dragged right over one from 100 to 200.
        assert!(!takes_place(120.0, 100.0, 200.0, 50.0, true));
        assert!(takes_place(160.0, 100.0, 200.0, 50.0, true));
        // And left over it.
        assert!(takes_place(140.0, 100.0, 200.0, 50.0, false));
        assert!(!takes_place(180.0, 100.0, 200.0, 50.0, false));
    }

    #[test]
    fn a_wide_and_a_narrow_tab_swap_once() {
        // A 40 wide tab at 0..40, dragged right over a 120 wide one at
        // 40..160: it takes its place at 120.
        assert!(takes_place(130.0, 40.0, 160.0, 40.0, true));
        // After: the wide one at 0..120 and the dragged one at 120..160.
        // The pointer, at 130, is not over the wide one: no swap back.
        let over_wide = (0.0..120.0).contains(&130.0);
        assert!(!over_wide);
    }

    #[test]
    fn a_start_tab_alone_has_no_close_button() {
        assert!(!closes(&[Start], 0));
        assert!(closes(&[Repo], 0));
        assert!(closes(&[Start, Repo], 0));
    }

    #[test]
    fn the_window_title_names_the_tab() {
        assert_eq!(window_title(Some("web")), "web — kopling");
        assert_eq!(window_title(None), "New tab — kopling");
    }

    #[test]
    fn closed_tabs_open_again_last_first_and_keep_twenty() {
        let mut closed = Closed::default();
        assert!(closed.is_empty());
        for i in 0..25 {
            closed.push(i);
        }
        assert_eq!(closed.pop(), Some(24));
        assert_eq!(closed.pop(), Some(23));
        let mut left = 0;
        while closed.pop().is_some() {
            left += 1;
        }
        assert_eq!(left, 18);
    }
}
