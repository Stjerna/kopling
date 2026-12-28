//! The notifications the app has heard, for the bell in the tab bar:
//! newest first, with which are unread. No GPUI, and nothing outside
//! `std`, so its tests run alone.

/// The most notifications kept. Older ones go.
pub const MAX: usize = 100;

/// One notification.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<T> {
    /// Its number: the same as the system notification's, so a click
    /// on that one finds it here.
    pub n: u64,
    pub title: String,
    pub body: String,
    /// When it came, in seconds since 1970.
    pub time: i64,
    pub read: bool,
    /// What clicking it opens.
    pub open: T,
}

/// The list, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct List<T> {
    entries: Vec<Entry<T>>,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        List {
            entries: Vec::new(),
        }
    }
}

impl<T> List<T> {
    /// The list with `entries`, newest first.
    pub fn of(mut entries: Vec<Entry<T>>) -> Self {
        entries.truncate(MAX);
        List { entries }
    }

    /// Adds a notification at the top, unread. Drops the oldest past MAX.
    /// One that's there already stays as it is.
    pub fn add(&mut self, n: u64, title: String, body: String, time: i64, open: T) {
        if self.get(n).is_some() {
            return;
        }
        let entry = Entry {
            n,
            title,
            body,
            time,
            read: false,
            open,
        };
        self.entries.insert(0, entry);
        if self.entries.len() > MAX {
            self.entries.truncate(MAX);
        }
    }

    /// Newest first.
    pub fn entries(&self) -> &[Entry<T>] {
        &self.entries
    }

    pub fn get(&self, n: u64) -> Option<&Entry<T>> {
        self.entries.iter().find(|e| e.n == n)
    }

    /// How many are unread.
    pub fn unread(&self) -> usize {
        self.entries.iter().filter(|e| !e.read).count()
    }

    /// Marks notification `n` read. False when there is no such one, or
    /// it was read already.
    pub fn read(&mut self, n: u64) -> bool {
        match self.entries.iter_mut().find(|e| e.n == n) {
            Some(entry) if !entry.read => {
                entry.read = true;
                true
            }
            _ => false,
        }
    }

    /// Marks notification `n` unread again.
    pub fn unread_again(&mut self, n: u64) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.n == n) {
            entry.read = false;
        }
    }

    /// Forgets notification `n`.
    pub fn remove(&mut self, n: u64) {
        self.entries.retain(|e| e.n != n);
    }

    /// Marks them all read.
    pub fn read_all(&mut self) {
        for entry in &mut self.entries {
            entry.read = true;
        }
    }

    /// Forgets them all.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The count on the bell and the Dock: None for 0, "1" to "99", then
/// "99+".
pub fn badge(unread: usize) -> Option<String> {
    if unread == 0 {
        None
    } else if unread > 99 {
        Some("99+".to_string())
    } else {
        Some(unread.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(list: &mut List<()>, n: u64) {
        list.add(
            n,
            format!("title {n}"),
            format!("body {n}"),
            1000 + n as i64,
            (),
        );
    }

    #[test]
    fn one_can_be_unread_again_or_removed() {
        let mut list: List<()> = List::default();
        add(&mut list, 1);
        add(&mut list, 2);
        list.read(1);
        list.unread_again(1);
        assert_eq!(list.unread(), 2);
        list.remove(2);
        assert_eq!(list.entries().len(), 1);
        assert_eq!(list.entries()[0].n, 1);
    }

    #[test]
    fn new_ones_come_first_and_unread() {
        let mut list: List<()> = List::default();
        add(&mut list, 1);
        add(&mut list, 2);
        assert_eq!(list.entries()[0].n, 2);
        assert_eq!(list.unread(), 2);
        assert_eq!(list.entries()[1].n, 1);
    }

    #[test]
    fn one_that_is_there_is_not_added_again() {
        let mut list: List<()> = List::default();
        add(&mut list, 1);
        list.read(1);
        add(&mut list, 1);
        assert_eq!(list.entries().len(), 1);
        assert_eq!(list.unread(), 0);
    }

    #[test]
    fn reading_one_counts_down_once() {
        let mut list: List<&'static str> = List::default();
        list.add(1, "a".into(), "b".into(), 1000, "tab");
        list.add(2, "a".into(), "b".into(), 1001, "tab");
        assert_eq!(list.get(1).unwrap().open, "tab");
        assert!(list.read(1));
        assert!(!list.read(1));
        assert!(!list.read(9));
        assert_eq!(list.unread(), 1);
        assert!(list.get(1).unwrap().read);
        assert!(!list.get(2).unwrap().read);
    }

    #[test]
    fn read_all_and_clear() {
        let mut list: List<()> = List::default();
        add(&mut list, 1);
        add(&mut list, 2);
        list.read_all();
        assert_eq!(list.unread(), 0);
        assert_eq!(list.entries().len(), 2);
        list.clear();
        assert!(list.is_empty());
    }

    #[test]
    fn old_ones_go_past_the_max() {
        let mut list: List<()> = List::default();
        for n in 0..MAX as u64 + 5 {
            add(&mut list, n);
        }
        assert_eq!(list.entries().len(), MAX);
        assert_eq!(list.entries()[0].n, MAX as u64 + 4);
        assert_eq!(list.entries()[MAX - 1].n, 5);
        assert_eq!(list.get(4), None);
    }

    #[test]
    fn the_badge_says_how_many() {
        assert_eq!(badge(0), None);
        assert_eq!(badge(1), Some("1".to_string()));
        assert_eq!(badge(99), Some("99".to_string()));
        assert_eq!(badge(100), Some("99+".to_string()));
    }
}
