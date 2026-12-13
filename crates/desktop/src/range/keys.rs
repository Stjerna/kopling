//! Moving through the commit list with the keys, with no GPUI.

/// A move through the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

impl Move {
    /// The move key `key` makes, as GPUI names keys.
    pub fn of(key: &str) -> Option<Move> {
        Some(match key {
            "up" => Move::Up,
            "down" => Move::Down,
            "pageup" => Move::PageUp,
            "pagedown" => Move::PageDown,
            "home" => Move::Home,
            "end" => Move::End,
            _ => return None,
        })
    }
}

/// Where a move goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// To this row.
    Row(usize),
    /// Up from the first row: to the search box.
    Search,
    /// Down from the last row, when older commits can load.
    More,
    /// Nowhere: it stays.
    Stay,
}

/// Where `mv` from row `at` of `count` goes, `page` rows to a screen.
/// `at` is `None` when no row has the keys yet: they start at the top.
pub fn step(mv: Move, at: Option<usize>, count: usize, page: usize, more: bool) -> Step {
    if count == 0 {
        return if mv == Move::Up {
            Step::Search
        } else {
            Step::Stay
        };
    }
    let last = count - 1;
    let Some(at) = at.map(|a| a.min(last)) else {
        return match mv {
            Move::Up => Step::Search,
            Move::End => Step::Row(last),
            _ => Step::Row(0),
        };
    };
    let page = page.max(1);
    let to = |i: usize| {
        let i = i.min(last);
        if i == at { Step::Stay } else { Step::Row(i) }
    };
    match mv {
        Move::Up if at == 0 => Step::Search,
        Move::Up => Step::Row(at - 1),
        Move::Down if at == last => {
            if more {
                Step::More
            } else {
                Step::Stay
            }
        }
        Move::Down => Step::Row(at + 1),
        Move::PageUp => to(at.saturating_sub(page)),
        Move::PageDown => to(at + page),
        Move::Home => to(0),
        Move::End => to(last),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_name_moves() {
        assert_eq!(Move::of("down"), Some(Move::Down));
        assert_eq!(Move::of("pageup"), Some(Move::PageUp));
        assert_eq!(Move::of("j"), None);
    }

    #[test]
    fn moves_one_row() {
        assert_eq!(step(Move::Down, Some(2), 10, 5, false), Step::Row(3));
        assert_eq!(step(Move::Up, Some(2), 10, 5, false), Step::Row(1));
    }

    #[test]
    fn up_from_the_top_goes_to_the_search() {
        assert_eq!(step(Move::Up, Some(0), 10, 5, false), Step::Search);
        assert_eq!(step(Move::Up, None, 0, 5, false), Step::Search);
    }

    #[test]
    fn down_from_the_end_loads_more_or_stays() {
        assert_eq!(step(Move::Down, Some(9), 10, 5, true), Step::More);
        assert_eq!(step(Move::Down, Some(9), 10, 5, false), Step::Stay);
    }

    #[test]
    fn pages_and_ends_stop_at_the_ends() {
        assert_eq!(step(Move::PageDown, Some(2), 10, 5, false), Step::Row(7));
        assert_eq!(step(Move::PageDown, Some(7), 10, 5, false), Step::Row(9));
        assert_eq!(step(Move::PageUp, Some(3), 10, 5, false), Step::Row(0));
        assert_eq!(step(Move::PageUp, Some(0), 10, 5, false), Step::Stay);
        assert_eq!(step(Move::Home, Some(4), 10, 5, false), Step::Row(0));
        assert_eq!(step(Move::End, Some(4), 10, 5, false), Step::Row(9));
        assert_eq!(step(Move::End, Some(9), 10, 5, false), Step::Stay);
    }

    #[test]
    fn with_no_row_yet_the_keys_start_at_the_top() {
        assert_eq!(step(Move::Down, None, 10, 5, false), Step::Row(0));
        assert_eq!(step(Move::End, None, 10, 5, false), Step::Row(9));
    }

    #[test]
    fn a_row_past_a_shorter_list_counts_as_the_last() {
        assert_eq!(step(Move::Up, Some(20), 10, 5, false), Step::Row(8));
    }
}
