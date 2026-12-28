//! The Standard view's sums, no GPUI: the file tree, the order files
//! come in, and where each file's rows sit in the page's one list.

use std::collections::{BTreeMap, HashSet};

/// The order of the files on the page, as Settings › Look picks it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// As the tree lists them: folder by folder.
    #[default]
    Folders,
    /// Where the change starts first: `order::reading_order`.
    Reading,
}

impl Order {
    pub fn from_key(key: Option<&str>) -> Order {
        match key {
            Some("reading") => Order::Reading,
            _ => Order::Folders,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Order::Folders => "folders",
            Order::Reading => "reading",
        }
    }
}

/// Slots a file's header takes in the list: one row is too tight for
/// its name and buttons.
pub const HEAD: usize = 2;
/// Empty slots after each file, before the next one's header.
pub const GAP: usize = 1;

/// Rows a big folded file shows instead of its diff: why it is folded,
/// and the button that shows it, with room above and under.
pub const HELD: usize = 3;

/// Whether a file starts folded, before it is folded or opened by hand:
/// reviewed, or with more changed lines than `most`, unless that is 0.
pub fn starts_folded(changed: u32, reviewed: bool, most: u32) -> bool {
    reviewed || (most > 0 && changed > most)
}

/// A row of the file tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A folder: its path, and its name as it shows, which takes in the
    /// folders it holds alone, like `src/api`.
    Folder {
        path: String,
        name: String,
        depth: usize,
        folded: bool,
    },
    /// A changed file: its path, and the name it shows. Flat, in the
    /// reading order, it has its folder under its name.
    File {
        path: String,
        name: String,
        folder: Option<String>,
        depth: usize,
    },
}

/// A folder and what is in it, by name.
#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<String>,
}

impl Dir {
    fn of(paths: &[String]) -> Dir {
        let mut root = Dir::default();
        for path in paths {
            let mut dir = &mut root;
            let mut parts: Vec<&str> = path.split('/').collect();
            parts.pop();
            for part in parts {
                dir = dir.dirs.entry(part.to_string()).or_default();
            }
            dir.files.push(path.clone());
        }
        root.sort();
        root
    }

    fn sort(&mut self) {
        self.files.sort_by_key(|a| name_of(a).to_lowercase());
        for dir in self.dirs.values_mut() {
            dir.sort();
        }
    }

    /// Folders first, then files, as GitHub lists them.
    fn walk(&self, at: &str, depth: usize, folded: &HashSet<String>, out: &mut Vec<Entry>) {
        for (name, dir) in &self.dirs {
            // A folder that holds one folder and no files shows as one.
            let (mut name, mut dir, mut path) = (name.clone(), dir, join(at, name));
            while dir.files.is_empty() && dir.dirs.len() == 1 {
                let Some((inner, d)) = dir.dirs.iter().next() else {
                    break;
                };
                name = format!("{name}/{inner}");
                path = join(&path, inner);
                dir = d;
            }
            let is_folded = folded.contains(&path);
            out.push(Entry::Folder {
                path: path.clone(),
                name,
                depth,
                folded: is_folded,
            });
            if !is_folded {
                dir.walk(&path, depth + 1, folded, out);
            }
        }
        for path in &self.files {
            out.push(Entry::File {
                path: path.clone(),
                name: name_of(path).to_string(),
                folder: None,
                depth,
            });
        }
    }
}

fn join(at: &str, name: &str) -> String {
    match at {
        "" => name.to_string(),
        _ => format!("{at}/{name}"),
    }
}

/// The tree's rows. In folder order: folders and their files, with the
/// folded folders' insides left out. In reading order: the files flat,
/// in `order`, each with its folder.
pub fn tree(paths: &[String], order: Order, folded: &HashSet<String>) -> Vec<Entry> {
    match order {
        Order::Folders => {
            let mut out = Vec::new();
            Dir::of(paths).walk("", 0, folded, &mut out);
            out
        }
        Order::Reading => paths
            .iter()
            .map(|path| Entry::File {
                path: path.clone(),
                name: name_of(path).to_string(),
                folder: Some(folder_of(path).to_string()).filter(|f| !f.is_empty()),
                depth: 0,
            })
            .collect(),
    }
}

/// The files in the order the tree lists them, folded folders or not.
pub fn folder_order(paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    Dir::of(paths).walk("", 0, &HashSet::new(), &mut out);
    out.into_iter()
        .filter_map(|e| match e {
            Entry::File { path, .. } => Some(path),
            Entry::Folder { .. } => None,
        })
        .collect()
}

/// The files on the page, in `order`. `reading` is the reading order of
/// all the change's files.
pub fn page_order(paths: &[String], order: Order, reading: &[String]) -> Vec<String> {
    match order {
        Order::Folders => folder_order(paths),
        Order::Reading => {
            let wanted: HashSet<&str> = paths.iter().map(String::as_str).collect();
            let mut out: Vec<String> = reading
                .iter()
                .filter(|p| wanted.contains(p.as_str()))
                .cloned()
                .collect();
            // Any the reading order missed, at the end in folder order.
            let have: HashSet<String> = out.iter().cloned().collect();
            out.extend(
                folder_order(paths)
                    .into_iter()
                    .filter(|p| !have.contains(p)),
            );
            out
        }
    }
}

/// A file's name: the last part of its path.
pub fn name_of(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, n)| n)
}

/// A file's folder: its path less its name. Empty at the top.
pub fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(f, _)| f)
}

/// What a slot in the page's list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// File `file`'s header, slot `k` of its `HEAD`.
    Head { file: usize, k: usize },
    /// File `file`'s row `row`.
    Body { file: usize, row: usize },
    /// The room after file `file`.
    Gap { file: usize },
}

/// Where each file sits in the page's list: its header's first slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// Each file's first slot, in page order.
    pub starts: Vec<usize>,
    /// Each file's body rows: none while folded.
    pub counts: Vec<usize>,
    pub total: usize,
}

impl Layout {
    /// `counts`: each file's rows under its header, in page order.
    pub fn of(counts: Vec<usize>) -> Layout {
        let mut starts = Vec::with_capacity(counts.len());
        let mut at = 0;
        for n in &counts {
            starts.push(at);
            at += HEAD + n + GAP;
        }
        Layout {
            starts,
            counts,
            total: at,
        }
    }

    /// The slot of file `file`'s first row, under its header.
    pub fn body_start(&self, file: usize) -> usize {
        self.starts.get(file).map_or(0, |s| s + HEAD)
    }

    /// What slot `slot` is. `None` past the end.
    pub fn slot(&self, slot: usize) -> Option<Slot> {
        if slot >= self.total {
            return None;
        }
        let file = self.file_at(slot)?;
        let into = slot - self.starts[file];
        let n = self.counts[file];
        Some(if into < HEAD {
            Slot::Head { file, k: into }
        } else if into < HEAD + n {
            Slot::Body {
                file,
                row: into - HEAD,
            }
        } else {
            Slot::Gap { file }
        })
    }

    /// After the files changed size, the slot that is where `top` was in
    /// `old`: in the same file, as far into it, or its last slot when
    /// it got shorter. `None` when `old` had no file there.
    pub fn kept_slot(&self, old: &Layout, top: usize) -> Option<usize> {
        let f = old.file_at(top)?;
        let start = *self.starts.get(f)?;
        let below = top - old.starts[f];
        let size = HEAD + self.counts[f] + GAP;
        Some(start + below.min(size - 1))
    }

    /// The files with a slot from `from` to `to`.
    pub fn files_within(&self, from: usize, to: usize) -> Vec<usize> {
        (0..self.starts.len())
            .filter(|&i| {
                let start = self.starts[i];
                let end = start + HEAD + self.counts[i] + GAP;
                end > from && start <= to
            })
            .collect()
    }

    /// The file whose header stays at the top while slot `top` is the
    /// first: once its own header has scrolled off, and not in the room
    /// after it.
    pub fn sticky(&self, top: usize) -> Option<usize> {
        let f = self.file_at(top)?;
        let past = top > self.starts[f];
        let in_file = !matches!(self.slot(top), Some(Slot::Gap { .. }) | None);
        (past && in_file).then_some(f)
    }

    /// The file whose header, rows or room after take slot `slot`.
    pub fn file_at(&self, slot: usize) -> Option<usize> {
        if self.starts.is_empty() || slot >= self.total {
            return None;
        }
        Some(match self.starts.binary_search(&slot) {
            Ok(i) => i,
            Err(i) => i - 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn shown(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| match e {
                Entry::Folder {
                    name,
                    depth,
                    folded,
                    ..
                } => format!(
                    "{}{name}/{}",
                    "  ".repeat(*depth),
                    if *folded { "+" } else { "" }
                ),
                Entry::File {
                    name,
                    depth,
                    folder,
                    ..
                } => match folder {
                    Some(f) => format!("{}{name} ({f})", "  ".repeat(*depth)),
                    None => format!("{}{name}", "  ".repeat(*depth)),
                },
            })
            .collect()
    }

    #[test]
    fn the_tree_lists_folders_first_and_joins_lone_folders() {
        let files = paths(&[
            "README.md",
            "src/api/orders.rs",
            "src/api/Users.rs",
            "src/main.rs",
            "crates/x/src/lib.rs",
        ]);
        let tree = tree(&files, Order::Folders, &HashSet::new());
        assert_eq!(
            shown(&tree),
            [
                "crates/x/src/",
                "  lib.rs",
                "src/",
                "  api/",
                "    orders.rs",
                "    Users.rs",
                "  main.rs",
                "README.md",
            ]
        );
    }

    #[test]
    fn a_folded_folder_hides_what_is_in_it() {
        let files = paths(&["src/api/a.rs", "src/b.rs", "c.rs"]);
        let folded = HashSet::from(["src/api".to_string()]);
        let tree = tree(&files, Order::Folders, &folded);
        assert_eq!(shown(&tree), ["src/", "  api/+", "  b.rs", "c.rs"]);
    }

    #[test]
    fn the_reading_order_lists_files_flat_with_their_folder() {
        let files = paths(&["src/b.rs", "a.rs"]);
        let tree = tree(&files, Order::Reading, &HashSet::new());
        assert_eq!(shown(&tree), ["b.rs (src)", "a.rs"]);
    }

    #[test]
    fn the_page_order_follows_the_tree_or_the_reading_order() {
        let files = paths(&["z.rs", "src/b.rs", "src/a.rs"]);
        assert_eq!(
            page_order(&files, Order::Folders, &[]),
            ["src/a.rs", "src/b.rs", "z.rs"]
        );
        let reading = paths(&["z.rs", "src/b.rs", "gone.rs"]);
        assert_eq!(
            page_order(&files, Order::Reading, &reading),
            ["z.rs", "src/b.rs", "src/a.rs"]
        );
    }

    #[test]
    fn the_layout_knows_each_slot() {
        // Two files: 3 rows, then folded.
        let layout = Layout::of(vec![3, 0]);
        assert_eq!(layout.starts, [0, 6]);
        assert_eq!(layout.total, 9);
        assert_eq!(layout.slot(0), Some(Slot::Head { file: 0, k: 0 }));
        assert_eq!(layout.slot(1), Some(Slot::Head { file: 0, k: 1 }));
        assert_eq!(layout.slot(2), Some(Slot::Body { file: 0, row: 0 }));
        assert_eq!(layout.slot(4), Some(Slot::Body { file: 0, row: 2 }));
        assert_eq!(layout.slot(5), Some(Slot::Gap { file: 0 }));
        assert_eq!(layout.slot(6), Some(Slot::Head { file: 1, k: 0 }));
        assert_eq!(layout.slot(8), Some(Slot::Gap { file: 1 }));
        assert_eq!(layout.slot(9), None);
        assert_eq!(layout.body_start(1), 8);
        assert_eq!(layout.file_at(7), Some(1));
    }

    #[test]
    fn the_order_reads_back_from_its_key() {
        for order in [Order::Folders, Order::Reading] {
            assert_eq!(Order::from_key(Some(order.key())), order);
        }
        assert_eq!(Order::from_key(None), Order::Folders);
        assert_eq!(Order::from_key(Some("nonsense")), Order::Folders);
    }

    #[test]
    fn reviewed_and_big_files_start_folded() {
        assert!(!starts_folded(10, false, 400));
        assert!(starts_folded(10, true, 400));
        assert!(!starts_folded(400, false, 400));
        assert!(starts_folded(401, false, 400));
        // 0 folds none for its size.
        assert!(!starts_folded(9999, false, 0));
        assert!(starts_folded(10, true, 0));
    }

    #[test]
    fn the_top_stays_put_when_a_file_above_grows() {
        // Three files of 3 rows; the view's top is file 2's second row.
        let old = Layout::of(vec![3, 3, 3]);
        let top = old.body_start(2) + 1;
        // File 0 loads more lines around its hunks: 10 rows.
        let new = Layout::of(vec![10, 3, 3]);
        assert_eq!(new.kept_slot(&old, top), Some(new.body_start(2) + 1));
        // The file at the top gets shorter: its last slot.
        let new = Layout::of(vec![3, 3, 0]);
        assert_eq!(new.kept_slot(&old, top), Some(new.starts[2] + HEAD));
        // A file gone from under the top: nothing to keep.
        assert_eq!(Layout::of(vec![3]).kept_slot(&old, top), None);
        assert_eq!(Layout::of(vec![3]).kept_slot(&old, old.total + 5), None);
    }

    #[test]
    fn files_within_a_range_are_the_ones_it_touches() {
        // Files take slots 0..6, 6..9 and 9..15.
        let layout = Layout::of(vec![3, 0, 3]);
        assert_eq!(layout.files_within(0, 0), [0]);
        assert_eq!(layout.files_within(5, 6), [0, 1]);
        assert_eq!(layout.files_within(7, 100), [1, 2]);
        assert!(layout.files_within(15, 20).is_empty());
    }

    #[test]
    fn the_header_sticks_once_it_scrolled_off() {
        let layout = Layout::of(vec![3, 3]);
        // Its own header at the top: no sticky one.
        assert_eq!(layout.sticky(0), None);
        // Its header's second half, and its rows.
        assert_eq!(layout.sticky(1), Some(0));
        assert_eq!(layout.sticky(4), Some(0));
        // The room after it: the next header comes.
        assert_eq!(layout.sticky(5), None);
        assert_eq!(layout.sticky(7), Some(1));
        assert_eq!(layout.sticky(99), None);
    }
}
