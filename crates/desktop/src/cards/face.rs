//! What each card and box says. Worked out once per layout, not each
//! frame, so drawing only hands these strings on.

use std::collections::HashMap;

use gpui_kit::SharedString;
use kopling_canvas::view::{Ghost, Server};
use kopling_canvas::{File, Grouping, NodeKind, View};

use crate::diff::links::folder_hints;
use crate::functions::logic;
use crate::graph::{FileNode, SymbolChange};

/// A card names this many changed symbols, then "+N more".
const MAX_SYMBOLS_SHOWN: usize = 2;

/// The text size of the button right of a file's name, like the one
/// that opens its functions, in canvas pixels, as `.open-toggle`.
pub const BUTTON_TEXT: f32 = 12.0;
/// Room on each side of its text, as `.open-toggle`'s padding.
const BUTTON_PAD: f32 = 8.0;
/// Its height: a line of its text.
const BUTTON_HEIGHT: f32 = 18.0;
/// The name's row on a file card: its top, its height, and the room on
/// its right. `cards::file_card` draws it there.
pub const NAME_TOP: f32 = 26.0;
pub const NAME_HEIGHT: f32 = 22.5;
pub const NAME_RIGHT: f32 = 12.0;

/// How wide the button right of the name is for `text`, in canvas
/// pixels. A guess at the text's width: the drawing and the click both
/// use it, so they agree.
pub fn button_width(text: &str) -> f32 {
    let chars = text.chars().count() as f32;
    chars * BUTTON_TEXT * 0.62 + 2.0 * BUTTON_PAD
}

/// Where the button right of the name sits on a card `card_w` wide, from
/// the card's top left, in canvas pixels: `(x, y, w, h)`.
pub fn button_at(card_w: f32, text: &str) -> (f32, f32, f32, f32) {
    let w = button_width(text);
    let x = card_w - NAME_RIGHT - w;
    let y = NAME_TOP + (NAME_HEIGHT - BUTTON_HEIGHT) / 2.0;
    (x, y, w, BUTTON_HEIGHT)
}

/// What a card or a box says.
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    /// A repo's box, when the canvas shows several.
    Repo {
        name: SharedString,
    },
    Dir(DirFace),
    File(FileFace),
    /// A file outside the diff, or a controller outside it.
    Outside(OutsideFace),
    /// A changed function inside an opened file.
    Symbol(SymbolFace),
    /// Files with the same edit: one card, or a box once opened.
    Batch(BatchFace),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DirKind {
    /// The repo's root folder, named after the repo.
    Root,
    Folder,
}

/// A folder box.
#[derive(Clone, Debug, PartialEq)]
pub struct DirFace {
    pub kind: DirKind,
    /// Like `src/`, or the repo's name.
    pub title: SharedString,
    /// What shows on hover.
    pub hover: SharedString,
}

/// A changed file's card.
#[derive(Clone, Debug, PartialEq)]
pub struct FileFace {
    pub path: SharedString,
    pub name: SharedString,
    /// Like `modified`: its color.
    pub status: String,
    /// Like "Added". Empty for a file that only changed.
    pub status_label: SharedString,
    pub stats: Stats,
    /// The line under the name.
    pub below: Option<Below>,
    pub deleted: bool,
    pub additions: u32,
    pub deletions: u32,
    /// Opened to show its changed functions: a box around them, its
    /// header on top.
    pub opened: bool,
}

/// A changed function, class or other symbol inside an opened file.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolFace {
    pub name: SharedString,
    /// Like "function".
    pub kind: SharedString,
    /// `+`, `~` or `−`.
    pub sign: SharedString,
    pub change: SymbolChange,
    /// Like "function parse, line 12".
    pub note: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stats {
    Binary,
    Lines {
        plus: SharedString,
        minus: SharedString,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Below {
    /// Like "parse, render +3 more".
    Symbols(SharedString),
    /// A test: the name of the file it tests.
    Tests(SharedString),
}

/// A card for a file outside the diff.
#[derive(Clone, Debug, PartialEq)]
pub struct OutsideFace {
    pub path: SharedString,
    /// "Outside the diff", or for a controller "Outside the diff · provides".
    pub label: SharedString,
    pub name: SharedString,
    /// The names it uses, or the ones it serves.
    pub names: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchFace {
    /// Like "renamed foo → bar", with no backticks: the canvas has no
    /// code font in a line of text.
    pub label: SharedString,
    /// Like "4 files".
    pub files: SharedString,
    pub hover: SharedString,
}

/// The first few names, and how many more: "a, b +3 more".
pub fn symbol_summary<S: AsRef<str>>(all: &[S]) -> String {
    let names: Vec<&str> = all
        .iter()
        .take(MAX_SYMBOLS_SHOWN)
        .map(AsRef::as_ref)
        .collect();
    let more = all.len() - names.len();
    if more > 0 {
        format!("{} +{more} more", names.join(", "))
    } else {
        names.join(", ")
    }
}

/// A status in words, like "Added". Empty for a modified file: most
/// are, so the word would say nothing.
pub fn status_label(status: &str) -> &'static str {
    match status {
        "added" => "Added",
        "deleted" => "Deleted",
        "renamed" => "Renamed",
        "copied" => "Copied",
        "type_changed" => "Type changed",
        _ => "",
    }
}

/// The last part of a path.
pub fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rsplit(['/', '\\']).next() {
        Some(name) if !name.is_empty() => name,
        _ => path,
    }
}

/// The names an outside file uses, each once, in order, as `ghostNames`.
pub fn ghost_names(ghost: &Ghost) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for name in ghost.uses.iter().flat_map(|(_, uses)| uses.iter()) {
        if !names.contains(&name.name.as_str()) {
            names.push(&name.name);
        }
    }
    names
}

/// What the canvas knows, to say what each card says.
pub struct Sources<'a> {
    pub view: &'a View,
    files: HashMap<&'a str, &'a File>,
    /// The graph's own files, by canvas path: for what the canvas crate's
    /// files leave out, like binary.
    nodes: HashMap<String, &'a FileNode>,
    ghosts: HashMap<&'a str, &'a Ghost>,
    servers: HashMap<&'a str, &'a Server>,
    /// In Flow, where no folder boxes say where a file is: the names of
    /// files that share their last part, by path: with as many folders
    /// as it takes to tell them apart, as [`folder_hints`] finds.
    clashes: HashMap<String, String>,
}

impl<'a> Sources<'a> {
    /// `nodes` has the graph's files by canvas path.
    pub fn new(view: &'a View, nodes: HashMap<String, &'a FileNode>) -> Self {
        Sources {
            view,
            files: view.files.iter().map(|f| (f.path(), f)).collect(),
            nodes,
            ghosts: view.ghosts.iter().map(|g| (g.path.as_str(), g)).collect(),
            servers: view.servers.iter().map(|s| (s.path.as_str(), s)).collect(),
            clashes: match view.grouping {
                Grouping::Flow => {
                    let paths: Vec<&str> = view
                        .files
                        .iter()
                        .map(|f| f.path())
                        .chain(view.ghosts.iter().map(|g| g.path.as_str()))
                        .chain(view.servers.iter().map(|s| s.path.as_str()))
                        .collect();
                    folder_hints(&paths)
                        .into_iter()
                        .filter(|(_, hint)| !hint.is_empty())
                        .map(|(path, hint)| {
                            let name = format!("{hint}{}", base_name(&path));
                            (path, name)
                        })
                        .collect()
                }
                _ => HashMap::new(),
            },
        }
    }

    /// The name a card shows for `path`: its last part, or more when
    /// another card has the same.
    fn name_of(&self, path: &str) -> String {
        self.clashes
            .get(path)
            .cloned()
            .unwrap_or_else(|| base_name(path).to_string())
    }

    /// What the node of `kind` says.
    pub fn face(&self, kind: &NodeKind) -> Face {
        match kind {
            NodeKind::Repo { index } => Face::Repo {
                name: self
                    .view
                    .repos
                    .get(*index)
                    .map_or(String::new(), |r| r.key.clone())
                    .into(),
            },
            NodeKind::Dir {
                dir, label, root, ..
            } => Face::Dir(dir_face(dir, label, *root)),
            NodeKind::File { path, opened } => {
                let binary = self.nodes.get(path.as_str()).is_some_and(|n| n.binary);
                let mut face = match self.files.get(path.as_str()) {
                    Some(file) => file_face(file, binary),
                    None => file_face(
                        &File {
                            new_path: Some(path.clone()),
                            ..File::default()
                        },
                        binary,
                    ),
                };
                face.opened = *opened;
                if let Some(name) = self.clashes.get(path) {
                    face.name = name.clone().into();
                }
                Face::File(face)
            }
            NodeKind::Ghost { path } => {
                let names = self
                    .ghosts
                    .get(path.as_str())
                    .map_or(Vec::new(), |g| ghost_names(g));
                Face::Outside(OutsideFace {
                    path: path.clone().into(),
                    label: "Outside the diff".into(),
                    name: self.name_of(path).into(),
                    names: symbol_summary(&names).into(),
                })
            }
            NodeKind::Server { path } => {
                let ops: &[String] = self
                    .servers
                    .get(path.as_str())
                    .map_or(&[], |s| s.operations.as_slice());
                Face::Outside(OutsideFace {
                    path: path.clone().into(),
                    label: "Outside the diff · provides".into(),
                    name: self.name_of(path).into(),
                    names: symbol_summary(ops).into(),
                })
            }
            NodeKind::Symbol { path, index } => {
                let symbol = self
                    .nodes
                    .get(path.as_str())
                    .and_then(|f| f.symbols.get(*index));
                Face::Symbol(match symbol {
                    Some(s) => SymbolFace {
                        name: s.name.clone().into(),
                        kind: s.kind.clone().into(),
                        sign: logic::sign(s.change).into(),
                        change: s.change,
                        note: logic::symbol_note(s).into(),
                    },
                    None => SymbolFace {
                        name: SharedString::default(),
                        kind: SharedString::default(),
                        sign: SharedString::default(),
                        change: SymbolChange::Modified,
                        note: SharedString::default(),
                    },
                })
            }
            NodeKind::Batch {
                key, label, count, ..
            } => {
                let paths = self
                    .view
                    .batches
                    .iter()
                    .find(|b| b.paths.first() == Some(key))
                    .map_or(String::new(), |b| b.paths.join("\n"));
                Face::Batch(BatchFace {
                    label: label.replace('`', "").into(),
                    files: format!("{count} files").into(),
                    hover: format!("{paths}\n\nClick to show the files").into(),
                })
            }
        }
    }
}

/// A box's title.
pub fn dir_face(dir: &str, label: &str, root: bool) -> DirFace {
    if root {
        let title = if label.is_empty() {
            "(repo root)"
        } else {
            label
        };
        return DirFace {
            kind: DirKind::Root,
            title: title.to_string().into(),
            hover: "The repo root".into(),
        };
    }
    DirFace {
        kind: DirKind::Folder,
        title: format!("{label}/").into(),
        hover: format!("{dir}/").into(),
    }
}

/// A changed file's card.
pub fn file_face(file: &File, binary: bool) -> FileFace {
    let path = file.path();
    let stats = if binary {
        Stats::Binary
    } else {
        Stats::Lines {
            plus: format!("+{}", file.additions).into(),
            minus: format!("−{}", file.deletions).into(),
        }
    };
    let below = match &file.tests {
        Some(tests) => Some(Below::Tests(base_name(tests).to_string().into())),
        None if file.symbols.is_empty() => None,
        None => {
            let names: Vec<&str> = file.symbols.iter().map(|s| s.name.as_str()).collect();
            Some(Below::Symbols(symbol_summary(&names).into()))
        }
    };
    FileFace {
        path: path.to_string().into(),
        name: base_name(path).to_string().into(),
        status: file.status.clone(),
        status_label: status_label(&file.status).into(),
        stats,
        below,
        deleted: file.status == "deleted",
        additions: file.additions,
        deletions: file.deletions,
        opened: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Below, DirKind, File, Stats, base_name, button_at, button_width, dir_face, file_face,
        ghost_names, status_label, symbol_summary,
    };
    use kopling_canvas::view::{Ghost, GhostUse};

    #[test]
    fn a_card_names_two_symbols_then_counts_the_rest() {
        let none: [&str; 0] = [];
        assert_eq!(symbol_summary(&none), "");
        assert_eq!(symbol_summary(&["a"]), "a");
        assert_eq!(symbol_summary(&["a", "b"]), "a, b");
        assert_eq!(symbol_summary(&["a", "b", "c"]), "a, b +1 more");
        assert_eq!(symbol_summary(&["a", "b", "c", "d", "e"]), "a, b +3 more");
    }

    #[test]
    fn the_button_sits_at_the_right_of_the_name() {
        let (x, y, w, h) = button_at(280.0, "▸ 3");
        assert_eq!(w, button_width("▸ 3"));
        assert!((x + w - 268.0).abs() < 0.01);
        assert!(y > 26.0 && y + h < 26.0 + 22.5);
        // More digits, a wider button.
        assert!(button_width("▸ 12") > button_width("▸ 3"));
    }

    #[test]
    fn statuses_read_as_the_web_ui_says_them() {
        assert_eq!(status_label("added"), "Added");
        assert_eq!(status_label("type_changed"), "Type changed");
        assert_eq!(status_label("modified"), "");
    }

    #[test]
    fn a_base_name_is_the_last_part() {
        assert_eq!(base_name("src/canvas/nodes.tsx"), "nodes.tsx");
        assert_eq!(base_name("nodes.tsx"), "nodes.tsx");
        assert_eq!(base_name("/home/me/repo/"), "repo");
    }

    #[test]
    fn an_outside_file_names_each_name_once() {
        let uses = |names: &[&str]| {
            names
                .iter()
                .map(|n| GhostUse {
                    name: n.to_string(),
                    lines: vec![1],
                })
                .collect()
        };
        let ghost = Ghost {
            path: "x.ts".into(),
            uses: vec![
                ("a.ts".into(), uses(&["parse", "render"])),
                ("b.ts".into(), uses(&["render", "load"])),
            ],
        };
        assert_eq!(ghost_names(&ghost), ["parse", "render", "load"]);
    }

    #[test]
    fn boxes_are_titled_by_their_kind() {
        let folder = dir_face("src/canvas", "canvas", false);
        assert_eq!(folder.kind, DirKind::Folder);
        assert_eq!(folder.title.as_ref(), "canvas/");
        assert_eq!(folder.hover.as_ref(), "src/canvas/");
        let root = dir_face("", "kopling", true);
        assert_eq!(root.kind, DirKind::Root);
        assert_eq!(root.title.as_ref(), "kopling");
        assert_eq!(dir_face("", "", true).title.as_ref(), "(repo root)");
    }

    fn file(status: &str) -> File {
        File {
            status: status.into(),
            new_path: Some("src/app/main.rs".into()),
            additions: 12,
            deletions: 3,
            ..File::default()
        }
    }

    #[test]
    fn a_file_card_says_its_name_and_status() {
        let face = file_face(&file("modified"), false);
        assert_eq!(face.name.as_ref(), "main.rs");
        assert_eq!(face.status_label.as_ref(), "");
        let face = file_face(&file("added"), false);
        assert_eq!(face.status_label.as_ref(), "Added");
    }

    #[test]
    fn a_file_card_has_its_stats_or_says_binary() {
        let face = file_face(&file("added"), false);
        assert_eq!(
            face.stats,
            Stats::Lines {
                plus: "+12".into(),
                minus: "−3".into()
            }
        );
        assert_eq!(file_face(&file("added"), true).stats, Stats::Binary);
        assert!(file_face(&file("deleted"), false).deleted);
    }

    #[test]
    fn a_test_says_what_it_tests_and_code_its_symbols() {
        let mut f = file("modified");
        f.tests = Some("src/app/parse.rs".into());
        assert_eq!(
            file_face(&f, false).below,
            Some(Below::Tests("parse.rs".into()))
        );
        let mut f = file("modified");
        assert_eq!(file_face(&f, false).below, None);
        for name in ["a", "b", "c"] {
            f.symbols.push(kopling_canvas::Symbol {
                name: name.into(),
                change: kopling_canvas::SymbolChange::Modified,
                start_line: 1,
                end_line: 2,
                used_elsewhere: Vec::new(),
            });
        }
        assert_eq!(
            file_face(&f, false).below,
            Some(Below::Symbols("a, b +1 more".into()))
        );
    }
}
