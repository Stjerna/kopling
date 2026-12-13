//! Links from Tree-sitter: a file links to another when it uses a name
//! the other defines.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use kopling_git::FileChange;
use kopling_syntax::{Language, UseKind};

use crate::parse::Parsed;
use crate::{CallSpan, CodeNames, Edge, FileNode, NameAt, Use, UseMap};

/// Names defined in more changed files than this are too ambiguous to link.
const MAX_DEFINERS: usize = 3;

/// Names so common that a match says nothing about a real link.
const COMMON_NAMES: &[&str] = &[
    "new",
    "default",
    "from",
    "into",
    "init",
    "__init__",
    "constructor",
    "main",
    "get",
    "set",
    "len",
    "clone",
    "fmt",
    "drop",
    "toString",
    "equals",
    "hashCode",
];

/// Tag kinds for things that are used by calling them.
const CALLABLE_KINDS: &[&str] = &["function", "method", "macro"];

/// Tag kinds for types: structs, classes, interfaces, enums, aliases.
const TYPE_KINDS: &[&str] = &[
    "class",
    "struct",
    "interface",
    "trait",
    "enum",
    "type",
    "object",
    "data",
];

pub(crate) fn syntax_links(files: &[FileNode], parsed: &[Parsed]) -> UseMap {
    // Name -> files that define it, and whether every definition of the
    // name in that file is callable. Deleted files count through their old
    // version, so a file that still uses something deleted gets an edge.
    let mut definers: HashMap<&str, BTreeMap<usize, bool>> = HashMap::new();
    for (idx, p) in parsed.iter().enumerate() {
        // Tests define helpers that nothing else imports, so their names
        // would only create false links.
        if files[idx].test {
            continue;
        }
        let defs = p.new.as_ref().or(p
            .old
            .as_ref()
            .filter(|_| files[idx].change.new_path.is_none()));
        for d in defs.iter().flat_map(|s| &s.definitions) {
            let callable = CALLABLE_KINDS.contains(&d.kind.as_str());
            let entry = definers
                .entry(&d.name)
                .or_default()
                .entry(idx)
                .or_insert(true);
            *entry &= callable;
        }
    }

    let mut uses = UseMap::new();
    for (from, p) in parsed.iter().enumerate() {
        let Some(symbols) = &p.new else { continue };
        let local: HashSet<&str> = symbols
            .definitions
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        for r in &symbols.references {
            let name = r.name.as_str();
            if name.len() < 2 || COMMON_NAMES.contains(&name) || local.contains(name) {
                continue;
            }
            let Some(targets) = definers.get(name) else {
                continue;
            };
            // A variable named `graph` is not a use of `fn graph`. Functions
            // only count when called or imported.
            let called = r.kind != UseKind::Other;
            let family = files[from].language.map(Language::family);
            let targets: Vec<usize> = targets
                .iter()
                .filter(|&(&to, &callable_only)| {
                    to != from
                        && (called || !callable_only)
                        && files[to].language.map(Language::family) == family
                })
                .map(|(&to, _)| to)
                .collect();
            if targets.len() > MAX_DEFINERS {
                continue;
            }
            for to in targets {
                uses.entry((from, to))
                    .or_default()
                    .entry(r.name.clone())
                    .or_default()
                    .lines
                    .insert(r.line);
            }
        }
    }
    uses
}

pub(crate) fn to_edges(files: &[FileNode], parsed: &[Parsed], uses: UseMap) -> Vec<Edge> {
    let defined_at = |to: usize, name: &str| {
        let defs = parsed[to].new.as_ref().or(parsed[to].old.as_ref())?;
        let def = defs.definitions.iter().find(|d| d.name == name)?;
        Some(def.name_line)
    };
    let called = |from: usize, name: &str, lines: &BTreeSet<u32>| {
        parsed[from]
            .new
            .iter()
            .flat_map(|s| &s.references)
            .any(|r| r.kind == UseKind::Call && r.name == name && lines.contains(&r.line))
    };
    uses.into_iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|((from, to), names)| Edge {
            from: files[from].change.path().to_path_buf(),
            to: files[to].change.path().to_path_buf(),
            uses: names
                .into_iter()
                .map(|(name, info)| Use {
                    defined_at: defined_at(to, &name),
                    changed: files[to].symbols.iter().any(|s| s.name == name),
                    confirmed: info.confirmed,
                    called: called(from, &name, &info.lines),
                    name,
                    lines: info.lines.into_iter().collect(),
                })
                .collect(),
        })
        .collect()
}

/// What a code file defines, calls and mentions, for contract links.
pub(crate) fn code_names(change: &FileChange, parsed: &Parsed) -> Option<CodeNames> {
    let symbols = if change.new_path.is_some() {
        parsed.new.as_ref()?
    } else {
        parsed.old.as_ref()?
    };
    let group = |pairs: Vec<(&str, u32)>| -> Vec<NameAt> {
        let mut by_name: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
        for (name, line) in pairs {
            by_name.entry(name).or_default().insert(line);
        }
        by_name
            .into_iter()
            .map(|(name, lines)| NameAt {
                name: name.to_string(),
                lines: lines.into_iter().collect(),
            })
            .collect()
    };
    let worth = |name: &str| name.len() >= 3 && !COMMON_NAMES.contains(&name);
    let defines = symbols
        .definitions
        .iter()
        .filter(|d| CALLABLE_KINDS.contains(&d.kind.as_str()) && worth(&d.name))
        .map(|d| (d.name.as_str(), d.name_line))
        .collect();
    let defines_types = symbols
        .definitions
        .iter()
        .filter(|d| TYPE_KINDS.contains(&d.kind.as_str()) && worth(&d.name))
        .map(|d| (d.name.as_str(), d.name_line))
        .collect();
    let calls = symbols
        .references
        .iter()
        .filter(|r| r.kind == UseKind::Call && worth(&r.name))
        .map(|r| (r.name.as_str(), r.line))
        .collect();
    let types = symbols
        .references
        .iter()
        .filter(|r| r.name.starts_with(|c: char| c.is_ascii_uppercase()) && worth(&r.name))
        .map(|r| (r.name.as_str(), r.line))
        .collect();
    let call_spans = symbols
        .references
        .iter()
        .filter(|r| r.kind == UseKind::Call && r.end_line > r.line && worth(&r.name))
        .map(|r| CallSpan {
            name: r.name.clone(),
            start: r.line,
            end: r.end_line,
        })
        .collect();
    Some(CodeNames {
        defines: group(defines),
        calls: group(calls),
        types: group(types),
        defines_types: group(defines_types),
        call_spans,
    })
}
