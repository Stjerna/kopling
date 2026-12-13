//! What find-a-file lists, with no GPUI: the files on the canvas now,
//! narrowed by what was typed.

use std::collections::{HashMap, HashSet};

use kopling_canvas::{SameEdit, View};

use crate::fuzzy::{Found, fuzzy_filter};

/// Most rows to show, so a big change stays quick to type in.
pub const MAX_ROWS: usize = 50;

/// A file it can find.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: String,
    /// Like `modified`. `None` for a file outside the diff.
    pub status: Option<String>,
    /// Ticked as reviewed.
    pub reviewed: bool,
}

/// The files on the canvas now: the changed ones in `order`, the order
/// to review them in, then the ones outside the diff. A file a filter
/// hides isn't in `view`, so it isn't here. A file in a closed group of
/// the same edit is. `reviewed` are the files ticked as reviewed.
pub fn items(view: &View, order: &[String], reviewed: &HashSet<String>) -> Vec<Item> {
    let statuses: HashMap<&str, &str> = view
        .files
        .iter()
        .map(|f| (f.path(), f.status.as_str()))
        .collect();
    let changed = order
        .iter()
        .filter_map(|path| Some((path, statuses.get(path.as_str())?)))
        .map(|(path, status)| Item {
            status: Some(status.to_string()),
            reviewed: reviewed.contains(path),
            path: path.clone(),
        });
    let outside = view
        .ghosts
        .iter()
        .map(|g| &g.path)
        .chain(view.servers.iter().map(|s| &s.path))
        .map(|path| Item {
            path: path.clone(),
            status: None,
            reviewed: false,
        });
    changed.chain(outside).collect()
}

/// The items that match `query`, best first, at most [`MAX_ROWS`].
pub fn found(items: &[Item], query: &str) -> Vec<Found<Item>> {
    let mut found = fuzzy_filter(items, query, |i| i.path.as_str());
    found.truncate(MAX_ROWS);
    found
}

/// The closed group of the same edit that `path` sits in, if any: it
/// opens before the file can show.
pub fn closed_group(batches: &[SameEdit], expanded: &[String], path: &str) -> Option<String> {
    let group = batches.iter().find(|b| b.paths.iter().any(|p| p == path))?;
    let key = group.key();
    (!expanded.iter().any(|k| k == key)).then(|| key.to_string())
}

/// The row the arrows move to from `at`, in a list of `len` rows. It
/// stops at either end.
pub fn step(at: usize, down: bool, len: usize) -> usize {
    if down {
        (at + 1).min(len.saturating_sub(1))
    } else {
        at.saturating_sub(1)
    }
}

/// Where a path's name starts: after its last `/`.
pub fn name_from(path: &str) -> usize {
    path.rfind('/').map_or(0, |i| i + 1)
}

/// The placeholder in the field.
pub fn placeholder(n: usize) -> String {
    let files = if n == 1 { "file" } else { "files" };
    format!("Find one of {n} {files} on the canvas")
}

#[cfg(test)]
mod tests {
    use super::{
        HashSet, Item, MAX_ROWS, closed_group, found, items, name_from, placeholder, step,
    };
    use kopling_canvas::view::{Ghost, Server};
    use kopling_canvas::{Edge, File, SameEdit, View};

    fn file(path: &str, status: &str) -> File {
        File {
            new_path: Some(path.into()),
            status: status.into(),
            ..Default::default()
        }
    }

    fn view() -> View {
        View {
            files: vec![file("src/app.ts", "modified"), file("src/db.ts", "added")],
            edges: vec![Edge {
                from: "src/app.ts".into(),
                to: "src/db.ts".into(),
                uses: Vec::new(),
            }],
            ghosts: vec![Ghost {
                path: "src/old.ts".into(),
                uses: Vec::new(),
            }],
            servers: vec![Server {
                path: "api/Orders.java".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// The view's items, its changed files in reading order.
    fn listed(view: &View) -> Vec<Item> {
        let order = crate::order::workspace_order(&view.repos, &view.files, &view.edges);
        items(view, &order, &HashSet::new())
    }

    fn paths(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.path.as_str()).collect()
    }

    #[test]
    fn lists_changed_files_in_reading_order_then_outside_ones() {
        let items = listed(&view());
        assert_eq!(
            paths(&items),
            ["src/app.ts", "src/db.ts", "src/old.ts", "api/Orders.java"]
        );
        assert_eq!(items[1].status.as_deref(), Some("added"));
        assert_eq!(items[2].status, None);
    }

    #[test]
    fn a_file_the_view_left_out_is_not_listed() {
        let mut view = view();
        // As when a filter hides it: the view has no such file.
        view.files.retain(|f| f.path() != "src/db.ts");
        assert!(!paths(&listed(&view)).contains(&"src/db.ts"));
    }

    #[test]
    fn typing_keeps_the_matches_best_first() {
        let items = listed(&view());
        let hits: Vec<_> = found(&items, "app")
            .into_iter()
            .map(|f| f.item.path)
            .collect();
        assert_eq!(hits, ["src/app.ts"]);
        let all = found(&items, "");
        assert_eq!(all.len(), 4);
        assert!(found(&items, "zzz").is_empty());
    }

    #[test]
    fn shows_at_most_fifty_rows() {
        let many: Vec<Item> = (0..300)
            .map(|i| Item {
                path: format!("src/file{i}.ts"),
                status: Some("modified".into()),
                reviewed: false,
            })
            .collect();
        assert_eq!(found(&many, "").len(), MAX_ROWS);
        assert_eq!(found(&many, "file").len(), MAX_ROWS);
    }

    #[test]
    fn a_file_in_a_closed_group_opens_its_group() {
        let batches = [SameEdit {
            label: "renamed".into(),
            paths: vec!["a.ts".into(), "b.ts".into(), "c.ts".into()],
        }];
        assert_eq!(closed_group(&batches, &[], "b.ts").as_deref(), Some("a.ts"));
        assert_eq!(closed_group(&batches, &["a.ts".into()], "b.ts"), None);
        assert_eq!(closed_group(&batches, &[], "d.ts"), None);
    }

    #[test]
    fn arrows_stop_at_the_ends() {
        assert_eq!(step(0, true, 3), 1);
        assert_eq!(step(2, true, 3), 2);
        assert_eq!(step(0, false, 3), 0);
        assert_eq!(step(0, true, 0), 0);
    }

    #[test]
    fn the_name_is_after_the_last_slash() {
        assert_eq!(name_from("src/app.ts"), 4);
        assert_eq!(name_from("app.ts"), 0);
    }

    #[test]
    fn the_placeholder_counts_the_files() {
        assert_eq!(placeholder(1), "Find one of 1 file on the canvas");
        assert_eq!(placeholder(3), "Find one of 3 files on the canvas");
    }
}
