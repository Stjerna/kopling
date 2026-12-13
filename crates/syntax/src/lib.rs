//! Finds definitions and references in source files with Tree-sitter.
//!
//! Definitions come from each grammar's `tags.scm` query. References are
//! every identifier in the tree, which works the same for all grammars.
//! Both are name-based: a reference to `parse` is not resolved to a
//! specific definition.

mod fields;
mod highlight;
mod language;
mod refs;

pub use fields::Field;
pub use highlight::{HIGHLIGHT_NAMES, Span, highlight_lines};
pub(crate) use language::ALL;
pub use language::Language;

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use tree_sitter::Parser;
use tree_sitter_tags::TagsContext;

/// A named item defined in a file, such as a function or class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Definition {
    pub name: String,
    /// The tag kind from the query, like `function`, `method` or `class`.
    pub kind: String,
    /// First and last line of the whole item. Lines start at 1.
    pub start_line: u32,
    pub end_line: u32,
    /// Where the name itself is: its line (from 1) and byte column (from 0).
    pub name_line: u32,
    pub name_column: u32,
    /// The head of the item, from its start up to its body, with runs of
    /// whitespace made one space: `fn run(&self, n: u32) -> bool`. A
    /// function with no body, like a trait method, is its head whole.
    /// `None` for items with no body to split at, like a constant.
    #[serde(skip)]
    pub signature: Option<String>,
    /// The fields of a type, like a Rust struct or a TypeScript interface.
    /// `None` for other items, and in languages fields aren't read for.
    #[serde(skip)]
    pub fields: Option<Vec<Field>>,
}

/// A use of a name, such as a call, a type or an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reference {
    pub name: String,
    pub kind: UseKind,
    pub line: u32,
    /// The last line of the call, for a call that spans several lines.
    /// Otherwise the same as `line`.
    pub end_line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
/// How a name is used.
pub enum UseKind {
    /// The name is being called, like `foo()` or `mod::foo()`.
    Call,
    /// The name appears in an import, like `use x::Foo` or `import { foo }`.
    Import,
    /// Any other mention: a type annotation, a variable, an argument.
    Other,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct FileSymbols {
    pub definitions: Vec<Definition>,
    pub references: Vec<Reference>,
}

/// Extracts definitions and references. Returns `None` for unsupported
/// languages and for those that only get colors.
pub fn extract(path: &Path, source: &[u8]) -> Result<Option<FileSymbols>> {
    let Some(language) = Language::from_path(path).filter(|l| l.has_symbols()) else {
        return Ok(None);
    };
    extract_with(language, source).map(Some)
}

pub fn extract_with(language: Language, source: &[u8]) -> Result<FileSymbols> {
    let config = language.config()?;
    let mut ctx = TagsContext::new();
    let (tags, _) = ctx.generate_tags(config, source, None)?;
    let lines = LineIndex::new(source);

    let mut symbols = FileSymbols::default();
    let mut def_names = HashSet::new();
    let mut def_ranges = Vec::new();
    for tag in tags {
        let tag = tag?;
        if !tag.is_definition {
            continue;
        }
        let Ok(name) = std::str::from_utf8(&source[tag.name_range.clone()]) else {
            continue;
        };
        def_names.insert(tag.name_range.start);
        symbols.definitions.push(Definition {
            name: name.to_string(),
            kind: config.syntax_type_name(tag.syntax_type_id).to_string(),
            start_line: lines.line_of(tag.range.start),
            end_line: lines.line_of(tag.range.end.saturating_sub(1).max(tag.range.start)),
            name_line: tag.span.start.row as u32 + 1,
            name_column: tag.span.start.column as u32,
            signature: None,
            fields: None,
        });
        def_ranges.push(tag.range);
    }

    let mut parser = Parser::new();
    parser.set_language(&config.language)?;
    let tree = parser.parse(source, None).context("parse failed")?;
    for (def, range) in symbols.definitions.iter_mut().zip(def_ranges) {
        def.signature = signature(&tree, source, range.clone(), &def.kind);
        if matches!(
            language,
            Language::Rust | Language::TypeScript | Language::Tsx
        ) {
            def.fields = fields(&tree, source, range);
        }
    }
    let mut seen = HashSet::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if refs::is_reference(&node)
            && match language {
                Language::Hcl => !refs::is_hcl_key(&node),
                Language::Sql => refs::is_sql_object(&node),
                _ => true,
            }
            && !def_names.contains(&node.start_byte())
            && let Ok(name) = node.utf8_text(source)
        {
            let line = node.start_position().row as u32 + 1;
            if seen.insert((name, line)) {
                let end_line =
                    refs::call_of(node).map_or(line, |call| call.end_position().row as u32 + 1);
                symbols.references.push(Reference {
                    name: name.to_string(),
                    kind: refs::use_kind(node),
                    line,
                    end_line,
                });
            }
        }
        // Depth-first walk without recursion.
        if cursor.goto_first_child() || cursor.goto_next_sibling() {
            continue;
        }
        loop {
            if !cursor.goto_parent() {
                return Ok(symbols);
            }
            if cursor.goto_next_sibling() {
                break;
            }
        }
    }
}

/// The head of the item at `range`: its text up to where its body starts.
fn signature(
    tree: &tree_sitter::Tree,
    source: &[u8],
    range: std::ops::Range<usize>,
    kind: &str,
) -> Option<String> {
    let mut node = tree
        .root_node()
        .descendant_for_byte_range(range.start, range.end)?;
    // Wrappers can share the item's range; any of them may hold the body.
    let body = loop {
        if let Some(body) = body_of(node) {
            break Some(body);
        }
        match node.parent() {
            Some(p) if p.byte_range() == node.byte_range() => node = p,
            _ => break None,
        }
    };
    let end = match body {
        Some(body) => body.start_byte(),
        None if kind.contains("function") || kind.contains("method") => range.end,
        None => return None,
    };
    // Comments in the head, like a doc comment on each prop, aren't part
    // of the signature.
    let mut text = Vec::new();
    let mut at = range.start;
    for comment in comments_in(node, range.start..end) {
        text.extend_from_slice(source.get(at..comment.start)?);
        text.push(b' ');
        at = comment.end;
    }
    text.extend_from_slice(source.get(at..end)?);
    let head = std::str::from_utf8(&text).ok()?;
    Some(head.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The byte ranges of the comments under `node` that lie inside `within`,
/// in order.
fn comments_in(
    node: tree_sitter::Node,
    within: std::ops::Range<usize>,
) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut cursor = node.walk();
    loop {
        let n = cursor.node();
        let r = n.byte_range();
        let inside = r.start >= within.start && r.end <= within.end;
        if inside && n.kind().contains("comment") {
            out.push(r);
        } else if r.start < within.end && r.end > within.start && cursor.goto_first_child() {
            continue;
        }
        // Next sibling, or up until there is one.
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return out;
            }
        }
    }
}

/// The fields of the type at `range`. Wrappers can share its range, so
/// each of them is tried.
fn fields(
    tree: &tree_sitter::Tree,
    source: &[u8],
    range: std::ops::Range<usize>,
) -> Option<Vec<Field>> {
    let mut node = tree
        .root_node()
        .descendant_for_byte_range(range.start, range.end)?;
    loop {
        if let Some(found) = fields::fields_of(node, source) {
            return Some(found);
        }
        match node.parent() {
            Some(p) if p.byte_range() == node.byte_range() => node = p,
            _ => return None,
        }
    }
}

/// The body of a definition node. Most grammars name it `body`; others
/// have a child like `function_body` or `do_block`. Haskell calls it
/// `match`. For `const f = (x) => {…}`, it is the arrow function's body.
fn body_of(node: tree_sitter::Node) -> Option<tree_sitter::Node> {
    if let Some(body) = node
        .child_by_field_name("body")
        .or_else(|| node.child_by_field_name("match"))
    {
        return Some(body);
    }
    if let Some(value) = node.child_by_field_name("value")
        && let Some(body) = value.child_by_field_name("body")
    {
        return Some(body);
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|c| c.kind().contains("body") || c.kind().contains("block"))
}

/// Maps byte offsets to 1-based line numbers.
struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    fn new(source: &[u8]) -> Self {
        let mut starts = vec![0];
        starts.extend(
            source
                .iter()
                .enumerate()
                .filter(|(_, b)| **b == b'\n')
                .map(|(i, _)| i + 1),
        );
        Self { starts }
    }

    fn line_of(&self, offset: usize) -> u32 {
        let idx = self.starts.partition_point(|start| *start <= offset);
        idx as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_definitions_and_references() {
        let src = b"fn helper() {}\n\nstruct Thing;\n\nfn main() {\n    helper();\n}\n";
        let s = extract(Path::new("x.rs"), src).unwrap().unwrap();

        let defs: Vec<_> = s
            .definitions
            .iter()
            .map(|d| (d.name.as_str(), d.start_line, d.end_line))
            .collect();
        assert!(defs.contains(&("helper", 1, 1)));
        assert!(defs.contains(&("Thing", 3, 3)));
        assert!(defs.contains(&("main", 5, 7)));
        let main = s.definitions.iter().find(|d| d.name == "main").unwrap();
        assert_eq!((main.name_line, main.name_column), (5, 3));

        assert!(
            s.references
                .iter()
                .any(|r| r.name == "helper" && r.line == 6)
        );
    }

    fn signature_of(path: &str, src: &str, name: &str) -> Option<String> {
        let s = extract(Path::new(path), src.as_bytes()).unwrap().unwrap();
        s.definitions
            .into_iter()
            .find(|d| d.name == name)
            .unwrap()
            .signature
    }

    #[test]
    fn signatures_stop_at_the_body() {
        let sig = |path, src| signature_of(path, src, "run");
        assert_eq!(
            sig(
                "a.rs",
                "pub fn run(\n    n: u32,\n) -> bool {\n    true\n}\n"
            )
            .as_deref(),
            Some("pub fn run( n: u32, ) -> bool")
        );
        assert_eq!(
            sig("a.py", "def run(self, n):\n    return n\n").as_deref(),
            Some("def run(self, n):")
        );
        assert_eq!(
            sig("a.go", "func run(n int) bool {\n\treturn true\n}\n").as_deref(),
            Some("func run(n int) bool")
        );
        assert_eq!(
            sig("a.kt", "fun run(n: Int): Boolean {\n    return true\n}\n").as_deref(),
            Some("fun run(n: Int): Boolean")
        );
        assert_eq!(
            sig("a.ts", "const run = (x: number) => {\n  return x;\n};\n").as_deref(),
            Some("run = (x: number) =>")
        );
    }

    #[test]
    fn signatures_leave_out_comments() {
        let sig = |path, src| signature_of(path, src, "run");
        assert_eq!(
            sig(
                "a.ts",
                "function run({ a, b }: {\n  /** The first. */\n  a: number;\n  // The second.\n  b: string;\n}) {\n  return a;\n}\n"
            )
            .as_deref(),
            Some("function run({ a, b }: { a: number; b: string; })")
        );
        assert_eq!(
            sig(
                "a.rs",
                "pub fn run(\n    /* n */ n: u32, // count\n) -> bool {\n    true\n}\n"
            )
            .as_deref(),
            Some("pub fn run( n: u32, ) -> bool")
        );
    }

    fn fields_of(path: &str, src: &str, name: &str) -> Option<Vec<(String, String)>> {
        let s = extract(Path::new(path), src.as_bytes()).unwrap().unwrap();
        let def = s.definitions.into_iter().find(|d| d.name == name).unwrap();
        def.fields
            .map(|f| f.into_iter().map(|f| (f.name, f.ty)).collect())
    }

    fn pairs(list: &[(&str, &str)]) -> Option<Vec<(String, String)>> {
        Some(
            list.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
        )
    }

    #[test]
    fn rust_struct_and_enum_fields() {
        let src = "pub struct Order {\n    pub id: u64,\n    items: Vec<\n        Item,\n    >,\n}\n\n\
                   enum State { Open, Paid(u32), Sent { at: u64 } }\n\nfn run() {}\n";
        assert_eq!(
            fields_of("a.rs", src, "Order"),
            pairs(&[("id", "u64"), ("items", "Vec< Item, >")])
        );
        assert_eq!(
            fields_of("a.rs", src, "State"),
            pairs(&[("Open", ""), ("Paid", "(u32)"), ("Sent", "{ at: u64 }")])
        );
        assert_eq!(fields_of("a.rs", src, "run"), None);
    }

    #[test]
    fn typescript_interface_and_class_fields() {
        let src = "export interface Order {\n  id: number;\n  note?: string;\n  run(): void;\n}\n\
                   class Cart {\n  total: number = 0;\n  add() {}\n}\n";
        assert_eq!(
            fields_of("a.ts", src, "Order"),
            pairs(&[("id", "number"), ("note", "optional string")])
        );
        assert_eq!(
            fields_of("a.ts", src, "Cart"),
            pairs(&[("total", "number")])
        );
        assert_eq!(fields_of("a.tsx", src, "Order").map(|f| f.len()), Some(2));
    }

    #[test]
    fn other_languages_have_no_fields() {
        assert_eq!(fields_of("a.go", "type S struct { A int }\n", "S"), None);
    }

    #[test]
    fn items_without_a_body_have_no_signature() {
        assert_eq!(signature_of("a.go", "type S struct { A int }\n", "S"), None);
    }

    #[test]
    fn python_and_typescript_work() {
        let py = extract(
            Path::new("a.py"),
            b"class A:\n    def run(self):\n        go()\n",
        )
        .unwrap()
        .unwrap();
        assert!(
            py.definitions
                .iter()
                .any(|d| d.name == "A" && d.end_line == 3)
        );
        assert!(py.references.iter().any(|r| r.name == "go"));

        let ts = extract(
            Path::new("a.ts"),
            b"export function load(): Item { return make(); }\ninterface Item {}\n",
        )
        .unwrap()
        .unwrap();
        assert!(ts.definitions.iter().any(|d| d.name == "load"));
        assert!(ts.definitions.iter().any(|d| d.name == "Item"));
        assert!(ts.references.iter().any(|r| r.name == "make"));
    }

    #[test]
    fn rust_qualified_calls_and_types_but_not_members() {
        let src =
            b"use other::nested::Config;\nfn run(c: Config) {\n    other::start();\n    c.stop();\n}\n";
        let s = extract(Path::new("x.rs"), src).unwrap().unwrap();
        let refs: Vec<_> = s
            .references
            .iter()
            .map(|r| (r.name.as_str(), r.line))
            .collect();
        let role = |name, line| {
            s.references
                .iter()
                .find(|r| r.name == name && r.line == line)
                .map(|r| r.kind)
        };
        assert_eq!(role("Config", 1), Some(UseKind::Import));
        assert_eq!(role("Config", 2), Some(UseKind::Other));
        assert_eq!(role("start", 3), Some(UseKind::Call));
        assert_eq!(role("other", 3), Some(UseKind::Other));
        assert_eq!(role("nested", 1), Some(UseKind::Other));
        assert!(!refs.iter().any(|(n, _)| *n == "stop"));
        // The definition's own name is not a reference.
        assert!(!refs.contains(&("run", 2)));
    }

    #[test]
    fn calls_know_their_last_line() {
        let src = b"const a = run(\n  1,\n  2,\n);\nconst b = (\n  <Panel\n    x={1}\n  />\n);\nconst c = <Box>\n  hi\n</Box>;\n";
        let s = extract(Path::new("a.tsx"), src).unwrap().unwrap();
        let call = |name| {
            s.references
                .iter()
                .find(|r| r.name == name && r.kind == UseKind::Call)
                .map(|r| (r.line, r.end_line))
        };
        assert_eq!(call("run"), Some((1, 4)));
        // A JSX tag calls its component; its props are the arguments.
        assert_eq!(call("Panel"), Some((6, 8)));
        assert_eq!(call("Box"), Some((10, 10)));
    }

    #[test]
    fn call_roles_across_languages() {
        let cases: [(&str, &[u8], &str); 5] = [
            ("a.py", b"import os\nos.path.join(x)\nrun(y)\n", "run"),
            ("a.ts", b"import { load } from './x';\nload(v);\n", "load"),
            ("a.go", b"package a\nfunc f() { helper(1) }\n", "helper"),
            ("A.java", b"class A { void f() { helper(x); } }\n", "helper"),
            ("a.c", b"void f() { helper(x); }\n", "helper"),
        ];
        for (path, src, callee) in cases {
            let s = extract(Path::new(path), src).unwrap().unwrap();
            let callee_roles: Vec<_> = s
                .references
                .iter()
                .filter(|r| r.name == callee)
                .map(|r| r.kind)
                .collect();
            assert!(
                callee_roles.contains(&UseKind::Call),
                "{path}: {callee_roles:?}"
            );
            // Arguments are not callees.
            assert!(
                s.references
                    .iter()
                    .filter(|r| r.name == "x" || r.name == "y" || r.name == "v")
                    .all(|r| r.kind != UseKind::Call),
                "{path}"
            );
        }
    }

    /// Per language: source, definitions it must find, a name that must be
    /// a call, and a name that must not be (a qualifier or an argument).
    #[test]
    fn newer_languages_find_definitions_and_calls() {
        let cases: [(&str, &str, &[&str], &str, &str); 8] = [
            (
                "a.kt",
                "import a.b.Thing\nclass Foo : Bar() {\n  fun run(y: Int) { helper(y); obj.method() }\n}\nobject O\nfun top() = 1\n",
                &["Foo", "run", "O", "top"],
                "method",
                "obj",
            ),
            (
                "a.swift",
                "class A: B {\n  func run(y: Int) { helper(y); obj.method() }\n}\nprotocol P {}\n",
                &["A", "run", "P"],
                "method",
                "obj",
            ),
            (
                "a.scala",
                "class Foo extends Bar {\n  def run(y: Int): Int = { helper(y); obj.method(); 1 }\n}\nobject O\ntrait T\n",
                &["Foo", "run", "O", "T"],
                "method",
                "obj",
            ),
            (
                "a.lua",
                "local M = {}\nfunction M.run(y) helper(y); M.other() end\nlocal function helper(x) return x end\n",
                &["run", "helper"],
                "other",
                "M",
            ),
            (
                "a.sh",
                "helper() { echo hi; }\nfunction other { helper \"$x\"; }\nother\n",
                &["helper", "other"],
                "helper",
                "x",
            ),
            (
                "a.ex",
                "defmodule MyApp.Accounts do\n  def get(id), do: helper(id)\n  defp helper(x), do: mod.fun(x)\nend\n",
                &["get", "helper"],
                "fun",
                "mod",
            ),
            (
                "a.zig",
                "const Foo = struct {\n  pub fn run(self: Foo) void { helper(1); self.method(); }\n};\nfn top() void {}\n",
                &["Foo", "run", "top"],
                "method",
                "self",
            ),
            (
                "a.hs",
                "module A where\ndata Foo = Foo Int\nclass C a where m :: a -> Int\nhelper y = go y + 1\ntop = Map.lookup 1 x\n",
                &["Foo", "C", "helper", "top"],
                "lookup",
                "y",
            ),
        ];
        for (path, src, defs, call, not_call) in cases {
            let s = extract(Path::new(path), src.as_bytes()).unwrap().unwrap();
            let names: Vec<_> = s.definitions.iter().map(|d| d.name.as_str()).collect();
            for def in defs {
                assert!(names.contains(def), "{path}: no {def} in {names:?}");
            }
            let kinds = |name: &str| -> Vec<UseKind> {
                s.references
                    .iter()
                    .filter(|r| r.name == name)
                    .map(|r| r.kind)
                    .collect()
            };
            assert!(
                kinds(call).contains(&UseKind::Call),
                "{path}: {call} is {:?}; all: {:?}",
                kinds(call),
                s.references
            );
            assert!(
                !kinds(not_call).contains(&UseKind::Call),
                "{path}: {not_call} is {:?}",
                kinds(not_call)
            );
        }
    }

    #[test]
    fn hcl_blocks_are_definitions_and_dotted_names_are_uses() {
        let src = br#"variable "region" {
  default = "eu-west-1"
}

locals {
  name = "web-${var.region}"
}

resource "aws_instance" "web" {
  ami  = lookup(var.amis, var.region)
  tags = { Name = local.name }
}

output "ip" {
  value = aws_instance.web.public_ip
}

provider "aws" {}
"#;
        let s = extract(Path::new("main.tf"), src).unwrap().unwrap();
        let defs: Vec<_> = s
            .definitions
            .iter()
            .map(|d| (d.name.as_str(), d.kind.as_str(), d.start_line, d.end_line))
            .collect();
        assert!(defs.contains(&("region", "variable", 1, 3)), "{defs:?}");
        assert!(defs.contains(&("name", "local", 6, 6)), "{defs:?}");
        assert!(defs.contains(&("web", "resource", 9, 12)), "{defs:?}");
        assert!(defs.contains(&("ip", "output", 14, 16)), "{defs:?}");
        assert!(defs.contains(&("aws", "block", 18, 18)), "{defs:?}");
        assert_eq!(defs.len(), 5, "{defs:?}");
        let region = s.definitions.iter().find(|d| d.name == "region").unwrap();
        assert_eq!((region.name_line, region.name_column), (1, 10));

        let refs: Vec<_> = s
            .references
            .iter()
            .map(|r| (r.name.as_str(), r.line, r.kind))
            .collect();
        assert!(refs.contains(&("region", 6, UseKind::Other)), "{refs:?}");
        assert!(refs.contains(&("region", 10, UseKind::Other)), "{refs:?}");
        assert!(refs.contains(&("lookup", 10, UseKind::Call)), "{refs:?}");
        assert!(refs.contains(&("name", 11, UseKind::Other)), "{refs:?}");
        assert!(refs.contains(&("web", 15, UseKind::Other)), "{refs:?}");
        // Block types and keys are not uses.
        for key in [
            "variable", "resource", "default", "ami", "tags", "Name", "value",
        ] {
            assert!(!refs.iter().any(|r| r.0 == key), "{key}: {refs:?}");
        }
    }

    #[test]
    fn sql_objects_are_definitions_and_columns_are_not_uses() {
        let src = br#"CREATE TABLE users (
  id INT PRIMARY KEY,
  name TEXT
);

CREATE VIEW active AS
  SELECT u.id, name FROM public.users u WHERE u.id > 1;

CREATE FUNCTION add_one(x integer) RETURNS integer
  AS $$ SELECT x + 1 $$ LANGUAGE sql;

SELECT add_one(id) FROM active;
CREATE INDEX idx_name ON users (name);
"#;
        let s = extract(Path::new("schema.sql"), src).unwrap().unwrap();
        let defs: Vec<_> = s
            .definitions
            .iter()
            .map(|d| (d.name.as_str(), d.kind.as_str(), d.start_line, d.end_line))
            .collect();
        assert!(defs.contains(&("users", "table", 1, 4)), "{defs:?}");
        assert!(defs.contains(&("active", "view", 6, 7)), "{defs:?}");
        assert!(defs.contains(&("add_one", "function", 9, 10)), "{defs:?}");
        assert_eq!(defs.len(), 3, "{defs:?}");
        let add_one = s.definitions.iter().find(|d| d.name == "add_one").unwrap();
        assert_eq!(
            add_one.signature.as_deref(),
            Some("CREATE FUNCTION add_one(x integer) RETURNS integer")
        );

        let refs: Vec<_> = s
            .references
            .iter()
            .map(|r| (r.name.as_str(), r.line, r.kind))
            .collect();
        assert!(refs.contains(&("users", 7, UseKind::Other)), "{refs:?}");
        assert!(refs.contains(&("add_one", 12, UseKind::Call)), "{refs:?}");
        assert!(refs.contains(&("active", 12, UseKind::Other)), "{refs:?}");
        assert!(refs.contains(&("users", 13, UseKind::Other)), "{refs:?}");
        // Columns, schemas and arguments are not uses.
        for name in ["id", "name", "public", "x", "idx_name"] {
            assert!(!refs.iter().any(|r| r.0 == name), "{name}: {refs:?}");
        }
    }

    #[test]
    fn color_only_languages_have_no_symbols() {
        assert!(
            extract(Path::new("a.css"), b"a { color: red; }")
                .unwrap()
                .is_none()
        );
        assert!(extract(Path::new("a.json"), b"{}").unwrap().is_none());
        assert_eq!(
            Language::from_path(Path::new("a.json")),
            Some(Language::Json)
        );
    }

    #[test]
    fn unknown_extension_is_none() {
        assert!(extract(Path::new("notes.txt"), b"hello").unwrap().is_none());
    }
}
