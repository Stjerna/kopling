//! Folder boxes, nested from a repo's root down.

use std::collections::{BTreeMap, BTreeSet};

use crate::types::dir_of;

/// A folder box, with the folder boxes inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    /// The box's key: its deepest folder, without a trailing slash.
    pub dir: String,
    /// Its name inside its parent box: one folder, or a chain like
    /// `crates/cli`.
    pub label: String,
    /// 0 for the root, 1 for the boxes right inside it, and so on.
    pub depth: usize,
    pub folders: Vec<Folder>,
}

/// The folders in `dirs` nested under `root`, from the root down, with
/// the folders between them. A folder with no cards of its own and a
/// single folder inside joins that folder, so `crates/cli` is one box,
/// not two. The root always gets a box. Folders are sorted by name.
pub fn folder_tree(root: &str, dirs: &[&str]) -> Folder {
    let inside =
        |dir: &str| dir != root && (root.is_empty() || dir.starts_with(&format!("{root}/")));
    let own: BTreeSet<&str> = dirs.iter().copied().collect();
    let mut children: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::from([(root, BTreeSet::new())]);
    for &start in dirs.iter().filter(|d| inside(d)) {
        let mut dir = start;
        while dir != root {
            children.entry(dir).or_default();
            let parent = dir_of(dir);
            if !children.entry(parent).or_default().insert(dir) {
                break;
            }
            dir = parent;
        }
    }
    build(&children, &own, root, root, String::new(), 0)
}

fn build(
    children: &BTreeMap<&str, BTreeSet<&str>>,
    own: &BTreeSet<&str>,
    root: &str,
    dir: &str,
    label: String,
    depth: usize,
) -> Folder {
    let kids = &children[dir];
    if dir != root && !own.contains(dir) && kids.len() == 1 {
        let only = *kids.first().expect("one child, checked above");
        let label = format!("{label}/{}", &only[dir.len() + 1..]);
        return build(children, own, root, only, label, depth);
    }
    let name = |kid: &str| kid[if dir.is_empty() { 0 } else { dir.len() + 1 }..].to_string();
    Folder {
        dir: dir.to_string(),
        label,
        depth,
        folders: kids
            .iter()
            .map(|kid| build(children, own, root, kid, name(kid), depth + 1))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree as indented lines: `label (dir)`.
    fn draw(folder: &Folder) -> Vec<String> {
        let line = format!(
            "{}{} ({})",
            "  ".repeat(folder.depth),
            folder.label,
            folder.dir
        );
        std::iter::once(line)
            .chain(folder.folders.iter().flat_map(draw))
            .collect()
    }

    #[test]
    fn nests_folders_from_the_root_down_with_the_folders_between() {
        let dirs = ["", "crates/graph/src", "crates/server/src", "ui/src/canvas"];
        assert_eq!(
            draw(&folder_tree("", &dirs)),
            [
                " ()",
                "  crates (crates)",
                "    graph/src (crates/graph/src)",
                "    server/src (crates/server/src)",
                "  ui/src/canvas (ui/src/canvas)",
            ]
        );
    }

    #[test]
    fn keeps_a_folder_with_cards_of_its_own_as_its_own_box() {
        assert_eq!(
            draw(&folder_tree("", &["ui", "ui/src"])),
            [" ()", "  ui (ui)", "    src (ui/src)"]
        );
    }

    #[test]
    fn gives_the_root_a_box_even_when_it_holds_nothing_itself() {
        assert_eq!(draw(&folder_tree("", &["a/b"])), [" ()", "  a/b (a/b)"]);
        assert_eq!(draw(&folder_tree("", &[])), [" ()"]);
    }

    #[test]
    fn starts_at_a_repos_key_and_leaves_out_other_repos() {
        let dirs = ["web", "web/src/app", "api/src"];
        assert_eq!(
            draw(&folder_tree("web", &dirs)),
            [" (web)", "  src/app (web/src/app)"]
        );
    }

    #[test]
    fn sorts_folders_by_name() {
        let tree = folder_tree("", &["b", "a", "c/d"]);
        let dirs: Vec<_> = tree.folders.iter().map(|f| f.dir.as_str()).collect();
        assert_eq!(dirs, ["a", "b", "c/d"]);
    }
}
