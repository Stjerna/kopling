//! Where a step goes, from the step bar and the keys. No GPUI.
//!
//! A step is an index into the range's commits, or `None` for the whole
//! range.

use crate::api::steps::Commit;

/// Above this many commits, a slider replaces the row of dots.
pub const MAX_DOTS: usize = 30;

/// The step after `step`, for ▶ and **]**: the first commit from the
/// whole range. `None` at the last commit, or with one commit or none.
pub fn next(step: Option<usize>, count: usize) -> Option<usize> {
    if count < 2 {
        return None;
    }
    match step {
        None => Some(0),
        Some(i) if i + 1 < count => Some(i + 1),
        Some(_) => None,
    }
}

/// The step before `step`, for ◀ and **[**: the last commit from the
/// whole range. `None` at the first commit, or with one commit or none.
pub fn previous(step: Option<usize>, count: usize) -> Option<usize> {
    if count < 2 {
        return None;
    }
    match step {
        None => Some(count - 1),
        Some(0) => None,
        Some(i) => Some(i - 1),
    }
}

/// How a commit's dot looks: `done` up to the step, `current` at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub done: bool,
    pub current: bool,
}

/// How dot `i` looks at `step`. With `alone`, only the step's own dot
/// is done: the canvas shows that commit alone.
pub fn dot(i: usize, step: Option<usize>, alone: bool) -> Dot {
    Dot {
        done: step.is_some_and(|s| if alone { i == s } else { i <= s }),
        current: step == Some(i),
    }
}

/// The note on **Only this commit**.
pub fn alone_title(alone: bool) -> &'static str {
    if alone {
        "Showing only this commit's changes. Click to show everything up to it."
    } else {
        "Showing everything up to this commit. Click to show only its own changes."
    }
}

/// The step that shows the commit `id` in the new list of commits, when
/// they were read again. `None` when it is gone.
pub fn find(commits: &[Commit], id: &str) -> Option<usize> {
    commits.iter().position(|c| c.id == id)
}

/// The step a slider at `value` shows.
pub fn slider_step(value: f32, count: usize) -> usize {
    (value.round().max(0.0) as usize).min(count.saturating_sub(1))
}

/// What a dot's tooltip says: "2. abc1234 Fix the thing".
pub fn dot_title(i: usize, c: &Commit) -> String {
    format!("{}. {} {}", i + 1, c.short, c.summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str) -> Commit {
        Commit {
            id: id.into(),
            short: id.into(),
            ..Commit::default()
        }
    }

    #[test]
    fn next_starts_at_the_first_commit_and_stops_at_the_last() {
        assert_eq!(next(None, 3), Some(0));
        assert_eq!(next(Some(0), 3), Some(1));
        assert_eq!(next(Some(2), 3), None);
    }

    #[test]
    fn previous_starts_at_the_last_commit_and_stops_at_the_first() {
        assert_eq!(previous(None, 3), Some(2));
        assert_eq!(previous(Some(2), 3), Some(1));
        assert_eq!(previous(Some(0), 3), None);
    }

    #[test]
    fn one_commit_has_no_steps() {
        assert_eq!(next(None, 1), None);
        assert_eq!(previous(None, 1), None);
        assert_eq!(next(None, 0), None);
    }

    #[test]
    fn dots_are_done_up_to_the_step() {
        assert_eq!(
            dot(0, Some(1), false),
            Dot {
                done: true,
                current: false
            }
        );
        assert_eq!(
            dot(1, Some(1), false),
            Dot {
                done: true,
                current: true
            }
        );
        assert!(!dot(2, Some(1), false).done);
        assert!(!dot(0, None, false).done);
    }

    #[test]
    fn only_this_commit_marks_its_own_dot_done() {
        assert!(!dot(0, Some(1), true).done);
        assert!(dot(1, Some(1), true).done);
        assert!(dot(1, Some(1), true).current);
        assert!(!dot(2, Some(1), true).done);
        assert!(alone_title(true).starts_with("Showing only"));
        assert!(alone_title(false).starts_with("Showing everything"));
    }

    #[test]
    fn a_step_follows_its_commit_when_the_list_changes() {
        let commits = [commit("a"), commit("b"), commit("c")];
        assert_eq!(find(&commits, "b"), Some(1));
        assert_eq!(find(&commits, "z"), None);
    }

    #[test]
    fn the_slider_rounds_to_a_commit() {
        assert_eq!(slider_step(1.4, 40), 1);
        assert_eq!(slider_step(1.6, 40), 2);
        assert_eq!(slider_step(99.0, 40), 39);
        assert_eq!(slider_step(-1.0, 40), 0);
    }

    #[test]
    fn a_dot_names_its_commit() {
        let mut c = commit("abc");
        c.summary = "Fix it".into();
        assert_eq!(dot_title(1, &c), "2. abc Fix it");
    }
}
