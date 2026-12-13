//! What the file panel shows above the diff, as rows of one height:
//! changed symbols with their fields and outside uses, then the files it
//! links to. They scroll with the diff, in its one list, so a big file
//! still draws only the rows on screen. No GPUI.
//!
//! Another package adds its own section by pushing its items in its
//! place: "The summary says" goes first.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::diff::links::{self, Broken};
use crate::graph::{Edge, FileNode};
use crate::summary::data::{Flag, Level};
use crate::text::{self, Block, Span, Style};

/// One row above the diff.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// Room after a section.
    Space,
    /// A section's title, like "Changed symbols".
    Title(&'static str),
    /// `file.symbols[i]`: its sign, name, kind and line.
    Symbol(usize),
    /// The head of a symbol's table of changed fields.
    FieldHead(usize),
    /// `file.symbols[symbol].fields[field]`.
    Field { symbol: usize, field: usize },
    /// "Also referenced in N files outside the diff", which opens.
    Elsewhere(usize),
    /// One of those files: `used_elsewhere[at]`.
    ElsewhereFile { symbol: usize, at: usize },
    /// A linked file in `lists[list]`, and the names on this row. The
    /// first row of a file has its name; the names that don't fit go on
    /// rows under it.
    Link {
        list: usize,
        edge: usize,
        names: Range<usize>,
        first: bool,
    },
    /// "Diff" or "Whole file", and the buttons that pick one.
    Heading,
    /// A line of what the summary says of the file: `Sections::says[i]`.
    Says(usize),
}

/// Which end of the edges is the other file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The other file uses names this one defines: Exports, Provides.
    From,
    /// This file uses names the other one defines: Imports, Consumes.
    To,
}

/// Files linked to this one, and the names that link them.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkList {
    pub title: &'static str,
    pub end: End,
    pub edges: Vec<Edge>,
    /// Per edge: just enough of the other file's folder to tell two files
    /// with one name apart.
    pub hints: Vec<String>,
}

impl LinkList {
    /// The other file of `edges[i]`.
    pub fn other(&self, i: usize) -> &str {
        let e = &self.edges[i];
        match self.end {
            End::From => &e.from,
            End::To => &e.to,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sections {
    pub items: Vec<Item>,
    pub lists: Vec<LinkList>,
    /// Per symbol: what follows its name, like "function, line 3,
    /// signature changed · 2 call sites, 1 updated".
    pub hints: Vec<String>,
    /// Why the summary flags the file, laid out in lines.
    pub says: Vec<text::Line>,
}

/// What the sections are made of: the file, its links, and who calls its
/// changed heads.
pub struct Input<'a> {
    pub file: &'a FileNode,
    /// Edges from this file.
    pub outgoing: Vec<&'a Edge>,
    /// Edges to this file.
    pub incoming: Vec<&'a Edge>,
    pub heads: &'a HashMap<String, Broken>,
    /// Symbols whose outside uses are open.
    pub open: &'a HashSet<usize>,
    /// How many characters fit on a row, to wrap long lists of names.
    pub columns: usize,
    /// What the summary flags in this file, "must check" first.
    pub flags: &'a [Flag],
    /// Links where none of the names used changed show. Without it, only
    /// changed names show.
    pub unchanged: bool,
}

/// The rows above the diff, in order.
pub fn sections(input: &Input) -> Sections {
    let file = input.file;
    let mut out = Sections {
        hints: file
            .symbols
            .iter()
            .map(|s| {
                let mut hint = format!("{}, line {}", s.kind, s.start_line);
                if s.signature_changed {
                    hint.push_str(", signature changed");
                    hint.push_str(&links::call_count(input.heads.get(&s.name)));
                }
                hint
            })
            .collect(),
        ..Default::default()
    };

    if !input.flags.is_empty() {
        out.items.push(Item::Title("The summary says"));
        out.says = text::wrap(&says(input.flags), input.columns as f32, &Columns);
        out.items.extend((0..out.says.len()).map(Item::Says));
        out.items.push(Item::Space);
    }

    if !file.symbols.is_empty() {
        out.items.push(Item::Title("Changed symbols"));
        for (i, s) in file.symbols.iter().enumerate() {
            out.items.push(Item::Symbol(i));
            if !s.fields.is_empty() {
                out.items.push(Item::FieldHead(i));
                out.items
                    .extend((0..s.fields.len()).map(|field| Item::Field { symbol: i, field }));
            }
            if !s.used_elsewhere.is_empty() {
                out.items.push(Item::Elsewhere(i));
                if input.open.contains(&i) {
                    out.items.extend(
                        (0..s.used_elsewhere.len()).map(|at| Item::ElsewhereFile { symbol: i, at }),
                    );
                }
            }
        }
        out.items.push(Item::Space);
    }

    let lists = [
        (
            "Consumes",
            End::To,
            links::only(input.outgoing.iter().copied(), true),
        ),
        (
            "Provides",
            End::From,
            links::only(input.incoming.iter().copied(), true),
        ),
        (
            "Imports",
            End::To,
            links::only(input.outgoing.iter().copied(), false),
        ),
        (
            "Exports",
            End::From,
            links::only(input.incoming.iter().copied(), false),
        ),
    ];
    for (title, end, mut edges) in lists {
        if !input.unchanged {
            edges = changed_only(edges);
        }
        push_list(&mut out, title, end, edges, input.columns);
    }
    out.items.push(Item::Heading);
    out
}

/// Only the changed names of `edges`, and only the edges with one.
fn changed_only(edges: Vec<Edge>) -> Vec<Edge> {
    edges
        .into_iter()
        .filter_map(|mut e| {
            e.uses.retain(|u| u.changed);
            (!e.uses.is_empty()).then_some(e)
        })
        .collect()
}

/// Adds a list of linked files under `title`, with the names that link
/// each, wrapped to `columns`, and room after it. Nothing when `edges`
/// is empty.
pub fn push_list(
    out: &mut Sections,
    title: &'static str,
    end: End,
    edges: Vec<Edge>,
    columns: usize,
) {
    if edges.is_empty() {
        return;
    }
    let mut list = LinkList {
        title,
        end,
        edges,
        hints: Vec::new(),
    };
    let others: Vec<&str> = (0..list.edges.len()).map(|i| list.other(i)).collect();
    let hints = links::folder_hints(&others);
    list.hints = others.iter().map(|o| hints[*o].clone()).collect();
    let at = out.lists.len();
    out.items.push(Item::Title(title));
    for edge in 0..list.edges.len() {
        let label =
            list.hints[edge].chars().count() + links::file_name(list.other(edge)).chars().count();
        let widths: Vec<usize> = list.edges[edge]
            .uses
            .iter()
            .map(|u| u.name.chars().count() + 2 + usize::from(!u.confirmed) * 2)
            .collect();
        for (n, names) in wrap(label + 2, &widths, columns).into_iter().enumerate() {
            out.items.push(Item::Link {
                list: at,
                edge,
                names,
                first: n == 0,
            });
        }
    }
    out.items.push(Item::Space);
    out.lists.push(list);
}

/// Each flag as a list item: "Must check line 3:" in bold, or "Line 3:",
/// then its reason.
fn says(flags: &[Flag]) -> Vec<Block> {
    let mut out = Vec::new();
    for f in flags {
        let lead = match (f.level, f.line) {
            (Level::Must, Some(n)) => Some((format!("Must check line {n}: "), Style::Strong)),
            (Level::Must, None) => Some(("Must check: ".to_string(), Style::Strong)),
            (Level::Look, Some(n)) => Some((format!("Line {n}: "), Style::Plain)),
            (Level::Look, None) => None,
        };
        let mut blocks = text::comment_text(&f.reason);
        if let Some(Block::Text { spans, marker, .. }) = blocks.first_mut() {
            *marker = Some("•".into());
            if let Some((text, style)) = lead {
                spans.insert(
                    0,
                    Span {
                        text,
                        style,
                        link: None,
                    },
                );
            }
        }
        out.extend(blocks);
    }
    out
}

/// Widths in characters, as `columns` counts them.
struct Columns;

impl text::Measure for Columns {
    fn width(&self, text: &str, _: Style, _: bool) -> f32 {
        text.chars().count() as f32
    }

    fn code_pad(&self) -> f32 {
        1.0
    }

    fn hang(&self) -> f32 {
        2.0
    }
}

/// Splits names of `widths` into rows of `columns`. The first row starts
/// after `first` columns, the others after an indent of 2. A row under
/// the first takes at least one name, even one too wide for it; the
/// first row may have none.
pub fn wrap(first: usize, widths: &[usize], columns: usize) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let (mut start, mut used) = (0, first);
    for (i, w) in widths.iter().enumerate() {
        // A name that doesn't fit starts a new row, unless it is the
        // only one on its row already.
        if used + w > columns && (i > start || i == 0) {
            rows.push(start..i);
            (start, used) = (i, 2);
        }
        used += w;
    }
    rows.push(start..widths.len());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{ChangedSymbol, FieldChange, OutsideUse, SymbolChange, Use};

    fn symbol(name: &str) -> ChangedSymbol {
        ChangedSymbol {
            name: name.into(),
            kind: "function".into(),
            change: SymbolChange::Modified,
            start_line: 3,
            end_line: 5,
            used_elsewhere: vec![],
            unused: false,
            signature_changed: false,
            fields: vec![],
        }
    }

    fn edge(from: &str, to: &str, names: &[&str]) -> Edge {
        Edge {
            from: from.into(),
            to: to.into(),
            uses: names
                .iter()
                .map(|n| Use {
                    name: n.to_string(),
                    changed: false,
                    confirmed: true,
                    lines: vec![1],
                    called: false,
                    defined_at: Some(1),
                    operation: None,
                })
                .collect(),
        }
    }

    fn file() -> FileNode {
        let mut run = symbol("run");
        run.signature_changed = true;
        run.used_elsewhere = vec![
            OutsideUse {
                path: "x.ts".into(),
                lines: vec![1],
            },
            OutsideUse {
                path: "y.ts".into(),
                lines: vec![2, 3],
            },
        ];
        let mut order = symbol("Order");
        order.kind = "interface".into();
        order.fields = vec![FieldChange {
            name: "total".into(),
            change: SymbolChange::Modified,
            old_type: Some("number".into()),
            new_type: Some("bigint".into()),
        }];
        FileNode {
            new_path: Some("src/lib.ts".into()),
            symbols: vec![run, order],
            ..FileNode::default()
        }
    }

    #[test]
    fn without_unchanged_links_only_changed_names_are_listed() {
        let file = FileNode {
            new_path: Some("src/lib.ts".into()),
            ..FileNode::default()
        };
        let mut imports = edge("src/lib.ts", "src/types.ts", &["Order", "Item"]);
        imports.uses[1].changed = true;
        let exports = edge("src/shop.ts", "src/lib.ts", &["run"]);
        let heads = HashMap::new();
        let open = HashSet::new();
        let input = |unchanged| Input {
            file: &file,
            outgoing: vec![&imports],
            incoming: vec![&exports],
            heads: &heads,
            open: &open,
            columns: 80,
            flags: &[],
            unchanged,
        };
        let titles = |s: &Sections| -> Vec<&str> { s.lists.iter().map(|l| l.title).collect() };

        let all = sections(&input(true));
        assert_eq!(titles(&all), ["Imports", "Exports"]);

        let changed = sections(&input(false));
        assert_eq!(titles(&changed), ["Imports"]);
        let names: Vec<&str> = changed.lists[0].edges[0]
            .uses
            .iter()
            .map(|u| u.name.as_str())
            .collect();
        assert_eq!(names, ["Item"]);
    }

    #[test]
    fn symbols_then_links_then_the_diffs_heading() {
        let file = file();
        let imports = edge("src/lib.ts", "src/types.ts", &["Order"]);
        let exports = edge("src/shop.ts", "src/lib.ts", &["run"]);
        let heads = HashMap::new();
        let open = HashSet::from([0]);
        let s = sections(&Input {
            file: &file,
            outgoing: vec![&imports],
            incoming: vec![&exports],
            heads: &heads,
            open: &open,
            columns: 80,
            flags: &[],
            unchanged: true,
        });
        use Item::*;
        let link = |list, edge| Link {
            list,
            edge,
            names: 0..1,
            first: true,
        };
        assert_eq!(
            s.items,
            [
                Title("Changed symbols"),
                Symbol(0),
                Elsewhere(0),
                ElsewhereFile { symbol: 0, at: 0 },
                ElsewhereFile { symbol: 0, at: 1 },
                Symbol(1),
                FieldHead(1),
                Field {
                    symbol: 1,
                    field: 0
                },
                Space,
                Title("Imports"),
                link(0, 0),
                Space,
                Title("Exports"),
                link(1, 0),
                Space,
                Heading,
            ]
        );
        assert_eq!(s.hints[0], "function, line 3, signature changed");
        assert_eq!(s.hints[1], "interface, line 3");
        assert_eq!(s.lists[1].other(0), "src/shop.ts");
    }

    #[test]
    fn a_closed_outside_list_shows_only_its_count_and_an_empty_file_only_the_heading() {
        let file = file();
        let (heads, open) = (HashMap::new(), HashSet::new());
        let input = Input {
            file: &file,
            outgoing: vec![],
            incoming: vec![],
            heads: &heads,
            open: &open,
            columns: 80,
            flags: &[],
            unchanged: true,
        };
        assert!(
            !sections(&input)
                .items
                .contains(&Item::ElsewhereFile { symbol: 0, at: 0 })
        );
        let empty = FileNode::default();
        let s = sections(&Input {
            file: &empty,
            ..input
        });
        assert_eq!(s.items, [Item::Heading]);
    }

    #[test]
    fn the_summary_says_comes_first() {
        let (heads, open) = (HashMap::new(), HashSet::new());
        let flag = |line, level, reason: &str| Flag {
            path: "a.rs".into(),
            line,
            reason: reason.into(),
            level,
        };
        let flags = [
            flag(Some(3), Level::Must, "Tokens are checked here"),
            flag(None, Level::Look, "Worth a look"),
        ];
        let file = FileNode {
            symbols: vec![symbol("a")],
            ..Default::default()
        };
        let s = sections(&Input {
            file: &file,
            outgoing: vec![],
            incoming: vec![],
            heads: &heads,
            open: &open,
            columns: 80,
            flags: &flags,
            unchanged: true,
        });
        use Item::*;
        assert_eq!(
            s.items[..5],
            [
                Title("The summary says"),
                Says(0),
                Says(1),
                Space,
                Title("Changed symbols")
            ]
        );
        assert_eq!(s.says[0].spans[0].text, "Must check line 3: ");
        assert_eq!(s.says[0].spans[0].style, Style::Strong);
        assert_eq!(s.says[1].spans[0].text, "Worth a look");
    }

    #[test]
    fn api_calls_go_in_consumes_and_provides_first() {
        let file = file();
        let mut call = edge("src/lib.ts", "api.yaml", &["getOrder"]);
        call.uses[0].operation = Some("GET /orders/{id}".into());
        let (heads, open) = (HashMap::new(), HashSet::new());
        let s = sections(&Input {
            file: &FileNode::default(),
            outgoing: vec![&call],
            incoming: vec![],
            heads: &heads,
            open: &open,
            columns: 80,
            flags: &[],
            unchanged: true,
        });
        let _ = file;
        assert_eq!(s.items[0], Item::Title("Consumes"));
        assert_eq!(s.lists.len(), 1);
    }

    #[test]
    // `[0..1]` is one row, as the function returns: not a range of rows.
    #[allow(clippy::single_range_in_vec_init)]
    fn long_lists_of_names_wrap_under_the_file() {
        // 10 columns: the file takes 6, then names of 3 each.
        assert_eq!(wrap(6, &[3, 3, 3, 3], 10), [0..1, 1..3, 3..4]);
        assert_eq!(wrap(6, &[3], 10), [0..1]);
        // A name too wide for any row still gets one.
        assert_eq!(wrap(2, &[30, 3], 10), [0..0, 0..1, 1..2]);
        // A name that doesn't fit after the file starts the next row.
        assert_eq!(wrap(8, &[5, 3], 10), [0..0, 0..2]);
        assert_eq!(wrap(4, &[], 10), [0..0]);
    }

    #[test]
    fn files_with_one_name_get_their_folder() {
        let a = edge("src/a/index.ts", "src/lib.ts", &["x"]);
        let b = edge("src/b/index.ts", "src/lib.ts", &["x"]);
        let (heads, open) = (HashMap::new(), HashSet::new());
        let empty = FileNode::default();
        let s = sections(&Input {
            file: &empty,
            outgoing: vec![],
            incoming: vec![&a, &b],
            heads: &heads,
            open: &open,
            columns: 80,
            flags: &[],
            unchanged: true,
        });
        assert_eq!(s.lists[0].hints, ["a/", "b/"]);
    }
}
