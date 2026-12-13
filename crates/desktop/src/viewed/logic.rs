//! The files you viewed in a tab, as a browser's history: Back goes to
//! the one before, Forward to the one after. Opening a file after going
//! back drops the ones ahead. No GPUI.

/// How many files the history keeps.
const KEEP: usize = 200;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct History {
    files: Vec<String>,
    /// Where you are in `files`.
    at: usize,
}

impl History {
    /// You opened `path`. The same file again does nothing.
    pub fn visit(&mut self, path: &str) {
        if self.now() == Some(path) {
            return;
        }
        if !self.files.is_empty() {
            self.files.truncate(self.at + 1);
        }
        self.files.push(path.to_string());
        if self.files.len() > KEEP {
            self.files.remove(0);
        }
        self.at = self.files.len() - 1;
    }

    /// The file you are at.
    pub fn now(&self) -> Option<&str> {
        self.files.get(self.at).map(String::as_str)
    }

    /// The file before, the nearest one that still `shows`; you are at
    /// it then. `None` leaves you where you were.
    pub fn back(&mut self, shows: impl Fn(&str) -> bool) -> Option<String> {
        let i = (0..self.at).rev().find(|&i| shows(&self.files[i]))?;
        self.at = i;
        Some(self.files[i].clone())
    }

    /// The file after, the nearest one that still `shows`.
    pub fn forward(&mut self, shows: impl Fn(&str) -> bool) -> Option<String> {
        let i = (self.at + 1..self.files.len()).find(|&i| shows(&self.files[i]))?;
        self.at = i;
        Some(self.files[i].clone())
    }

    /// Whether Back would go anywhere.
    pub fn can_back(&self) -> bool {
        self.at > 0
    }

    /// Whether Forward would go anywhere.
    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.files.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(_: &str) -> bool {
        true
    }

    fn visited(paths: &[&str]) -> History {
        let mut h = History::default();
        for p in paths {
            h.visit(p);
        }
        h
    }

    #[test]
    fn back_and_forward_walk_the_files_viewed() {
        let mut h = visited(&["a", "b", "c"]);
        assert!(h.can_back() && !h.can_forward());
        assert_eq!(h.back(all).as_deref(), Some("b"));
        assert_eq!(h.back(all).as_deref(), Some("a"));
        assert_eq!(h.back(all), None);
        assert_eq!(h.now(), Some("a"));
        assert_eq!(h.forward(all).as_deref(), Some("b"));
        assert_eq!(h.forward(all).as_deref(), Some("c"));
        assert_eq!(h.forward(all), None);
    }

    #[test]
    fn a_new_file_after_going_back_drops_the_ones_ahead() {
        let mut h = visited(&["a", "b", "c"]);
        h.back(all);
        h.back(all);
        h.visit("d");
        assert!(!h.can_forward());
        assert_eq!(h.back(all).as_deref(), Some("a"));
        assert_eq!(h.forward(all).as_deref(), Some("d"));
    }

    #[test]
    fn the_same_file_twice_counts_once() {
        let mut h = visited(&["a", "a", "b", "b"]);
        assert_eq!(h.back(all).as_deref(), Some("a"));
        assert_eq!(h.back(all), None);
        // Opening the file you went back to keeps the ones ahead.
        h.visit("a");
        assert!(h.can_forward());
        // A file seen before, but not just now, counts again.
        let mut h = visited(&["a", "b", "a"]);
        assert_eq!(h.back(all).as_deref(), Some("b"));
    }

    #[test]
    fn files_that_no_longer_show_are_skipped() {
        let mut h = visited(&["a", "gone", "c"]);
        let shows = |p: &str| p != "gone";
        assert_eq!(h.back(shows).as_deref(), Some("a"));
        assert_eq!(h.forward(shows).as_deref(), Some("c"));
        // Nothing before shows: you stay.
        let mut h = visited(&["gone", "c"]);
        assert_eq!(h.back(shows), None);
        assert_eq!(h.now(), Some("c"));
    }

    #[test]
    fn nothing_viewed_goes_nowhere() {
        let mut h = History::default();
        assert!(!h.can_back() && !h.can_forward());
        assert_eq!(h.back(all), None);
        assert_eq!(h.forward(all), None);
        assert_eq!(h.now(), None);
    }

    #[test]
    fn keeps_the_last_two_hundred() {
        let mut h = History::default();
        for i in 0..250 {
            h.visit(&i.to_string());
        }
        let mut steps = 0;
        while h.back(all).is_some() {
            steps += 1;
        }
        assert_eq!(steps, 199);
        assert_eq!(h.now(), Some("50"));
    }
}
